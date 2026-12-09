//! Public calls for Briefings: read task facts, change a suggested task's status, add a follow-up.
//! Every read and write is limited to tasks the caller owns.
use crate::{
    list,
    repository::{and, order, values, Repository, TASKS},
    rows::Task,
};
use moss_module_sdk::{
    query::{Filter, Query},
    Error, Host, Result,
};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_IDS: usize = 200;
const MAX_TITLE: usize = 500;
const MAX_DESCRIPTION: usize = 10_000;

/// A task id is a UUID. Anything else cannot name a task, so it is treated as absent
/// instead of reaching the database, where the cast would fail the whole call.
fn is_task_id(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BriefingTasks {
    status: Option<BriefingStatus>,
    completed_after: Option<String>,
    ids: Option<Vec<String>>,
}

/// The proactive scan asks for the owner's overdue and at-risk tasks. It takes no options.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriftTasks {}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum BriefingStatus {
    Todo,
    Done,
    Suggested,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetStatus {
    task_id: String,
    status: TargetStatus,
}

#[derive(Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum TargetStatus {
    Todo,
    Archived,
}

impl TargetStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Archived => "archived",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FollowUp {
    title: String,
    description: Option<String>,
}

fn fail(message: &'static str) -> Error {
    Error::new(message)
}

fn caller<H: Host + ?Sized>(host: &H) -> Result<Value> {
    host.call("context", "read", "call", json!({}))
}

/// Only these fields leave. Notes, tags and ownership stay behind, except for action rows.
fn item(t: &Value, rich: bool) -> Value {
    if rich {
        json!({
            "id":t["id"],"title":t["title"],"status":t["status"],
            "dueAt":t["dueAt"],"priority":t["priority"],
            "description":t["description"],"source":t["source"],
            "sourceRef":t["sourceRef"],"updatedAt":t["updatedAt"],
            "suggestionMetadata":t["suggestionMetadata"]})
    } else {
        json!({
            "id":t["id"],"title":t["title"],"status":t["status"],
            "dueAt":t["dueAt"],"priority":t["priority"]})
    }
}

/// Overdue and at-risk tasks, after rolling recurring series forward. Only the fields the scan
/// scores and shows are returned.
pub fn drift_tasks<H: Host + ?Sized>(host: &H, _: DriftTasks) -> Result<Value> {
    let repo = Repository::new(host);
    let unavailable = |_| fail("Drift tasks unavailable");
    let now = repo
        .now()
        .map_err(unavailable)?
        .parse::<chrono::DateTime<chrono::Utc>>()
        .map_err(|_| fail("Drift tasks unavailable"))?;
    crate::roll_forward::roll_forward_owned(&repo).map_err(unavailable)?;
    let pick = |tasks: Vec<Task>| -> Vec<Value> {
        tasks
            .iter()
            .map(|t| {
                let d = t.dto(&[]);
                json!({"id":d["id"],"title":d["title"],"priority":d["priority"],
                    "dueAt":d["dueAt"],"doAt":d["doAt"],"effort":d["effort"]})
            })
            .collect()
    };
    Ok(json!({
        "overdue": pick(crate::drift::overdue(&repo, now).map_err(unavailable)?),
        "atRisk": pick(crate::drift::at_risk(&repo, now).map_err(unavailable)?),
    }))
}

pub fn list_tasks<H: Host + ?Sized>(host: &H, b: BriefingTasks) -> Result<Value> {
    let repo = Repository::new(host);
    let unavailable = |_| fail("Briefing tasks unavailable");
    let (listed, rich) = if let Some(ids) = b.ids {
        // Named tasks come back in any status, archived included, so a dismissed row can say so.
        if b.status.is_some() || b.completed_after.is_some() || ids.len() > MAX_IDS {
            return Err(fail("Briefing tasks unavailable"));
        }
        let ids: Vec<String> = ids.into_iter().filter(|i| is_task_id(i)).collect();
        let tasks: Vec<Task> = if ids.is_empty() {
            Vec::new()
        } else {
            repo.all(
                TASKS,
                and(vec![
                    Filter::In {
                        column: "id".into(),
                        values: ids.iter().map(|i| json!(i)).collect(),
                    },
                    Filter::Owned,
                ]),
                vec![order("updated_at", true), order("id", false)],
            )
            .map_err(unavailable)?
        };
        let items: Vec<Value> = tasks.iter().map(|t| t.dto(&[])).collect();
        (json!({"data":{"items":items}}), true)
    } else {
        let status = b.status.ok_or_else(|| fail("Briefing tasks unavailable"))?;
        let mut input = json!({"status": match status {
            BriefingStatus::Todo => "todo",
            BriefingStatus::Done => "done",
            BriefingStatus::Suggested => "suggested",
        }});
        if let Some(after) = b.completed_after {
            input["completedAfter"] = after.into();
        }
        (
            list::execute(&repo, &input).map_err(unavailable)?,
            matches!(status, BriefingStatus::Suggested),
        )
    };
    // A task someone shared with the caller is readable but is not the caller's own,
    // so it must not enter their briefing.
    let me = caller(host)?;
    let items: Vec<_> = listed["data"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| !me["actorUserId"].is_null() && t["ownerUserId"] == me["actorUserId"])
        .map(|t| item(t, rich))
        .collect();
    Ok(json!({"items":items}))
}

/// suggested to todo, suggested to archived, todo to archived. A repeat is a no-op.
fn allowed(from: &str, to: TargetStatus) -> bool {
    from == to.as_str()
        || matches!(
            (from, to),
            ("suggested", _) | ("todo", TargetStatus::Archived)
        )
}

pub fn set_status<H: Host + ?Sized>(host: &H, r: SetStatus) -> Result<Value> {
    if !is_task_id(&r.task_id) {
        return Ok(json!({"task":null}));
    }
    let repo = Repository::new(host);
    let failed = |_| fail("Briefing task status unavailable");
    let mine = and(vec![Filter::Owned, Filter::eq("id", r.task_id.as_str())]);
    let Some(task) = repo.first::<Task>(TASKS, mine.clone()).map_err(failed)? else {
        return Ok(json!({"task":null}));
    };
    if !allowed(&task.status, r.status) {
        return Err(fail("Task status change not allowed"));
    }
    if task.status == r.status.as_str() {
        return Ok(json!({"task":{"id":task.id,"status":task.status}}));
    }
    let now = repo.now().map_err(failed)?;
    // The write names the status it checked, so a task finished in between is not archived.
    let unchanged = and(vec![mine, Filter::eq("status", task.status.as_str())]);
    let updated: Vec<Task> = repo
        .query(
            TASKS,
            &Query::update(
                unchanged,
                values(json!({"status":r.status.as_str(),"completed_at":null,"updated_at":now})),
            ),
        )
        .map_err(failed)?;
    let Some(task) = updated.into_iter().next() else {
        return Err(fail("Task status change not allowed"));
    };
    if r.status == TargetStatus::Archived && task.parent_task_id.is_none() {
        archive_open_subtasks(&repo, &task.id, &now).map_err(failed)?;
    }
    Ok(json!({"task":{"id":task.id,"status":task.status}}))
}

/// Archiving a parent archives its open subtasks, as closing a task does everywhere else.
fn archive_open_subtasks<H: Host + ?Sized>(
    repo: &Repository<'_, H>,
    parent: &str,
    now: &str,
) -> crate::repository::Result<()> {
    for child in repo.subtasks(parent)? {
        if child.status == "archived" || child.status == "suggested" {
            continue;
        }
        let _: Vec<Value> = repo.query(
            TASKS,
            &Query::update(
                Filter::eq("id", child.id.as_str()),
                values(json!({"status":"archived","completed_at":null,"updated_at":now})),
            ),
        )?;
        repo.add_activity(
            &child.id,
            "status_changed",
            Some("Cascaded to archived when parent was closed"),
        )?;
    }
    Ok(())
}

pub fn follow_up<H: Host + ?Sized>(host: &H, r: FollowUp) -> Result<Value> {
    let title = r.title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        return Err(fail("Follow-up title is invalid"));
    }
    let description = r
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    if description.is_some_and(|d| d.chars().count() > MAX_DESCRIPTION) {
        return Err(fail("Follow-up description is too long"));
    }
    let failed = |_| fail("Follow-up task unavailable");
    let repo = Repository::new(host);
    let list = repo.get_or_create_list("Personal").map_err(failed)?.id;
    let now = repo.now().map_err(failed)?;
    let task: Task = repo
        .one(
            TASKS,
            Query::insert(values(json!({
                "title":title,"description":description,"list_id":list,"status":"todo",
                "source":"manual","position":0,"created_at":now,"updated_at":now,
            }))),
        )
        .map_err(failed)?;
    Ok(json!({"task":{"id":task.id,"status":task.status}}))
}
