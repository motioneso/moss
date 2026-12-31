//! You / Activity, You / What's new and This server / Server log.
//!
//! Activity lists the actor's own model calls. Row security already hides other people's lines;
//! the query also pins the owner, so an administrator does not see the ownerless system lines.
//! The server log is for administrators only and renders each event from a fixed sentence, so
//! stored metadata never reaches the page as free text. What's new reads the release notes that
//! ship inside the server binary.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use safety_core::error::{json_reply, ApiError};
use safety_core::http::Platform;
use safety_core::server_log;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

const ACTIVITY_LIMIT: i64 = 50;
const LOG_LIMIT: i64 = 100;
const WHATS_NEW: &str = include_str!("../../../../docs/WHATS_NEW.md");
const VERSION_FILE: &str = "last-version";

pub fn routes(platform: Arc<Platform>) -> Router {
    Router::new()
        .route("/api/me/activity", get(activity))
        .route("/api/admin/server-log", get(server_log_list))
        .route("/api/whats-new", get(whats_new))
        .with_state(platform)
}

type Shared = State<Arc<Platform>>;

fn answer(outcome: Result<Value, ApiError>) -> Response {
    match outcome {
        Ok(body) => json_reply(200, &body),
        Err(error) => error.into_response(),
    }
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

// ----- Activity -----

#[derive(Deserialize)]
struct Show {
    show: Option<String>,
}

/// The plain name of a model call, from its recorded kind, action and code.
pub fn activity_label(kind: &str, action: &str, code: Option<&str>) -> &'static str {
    match (code, kind, action) {
        (Some("chat.answer"), _, _) | (_, "chat", _) => "Chat answer",
        (Some("structured.summarization"), _, _) => "Summary",
        (Some("structured.task"), _, _) => "Module task",
        (_, "transcription", _) => "Transcription",
        (_, _, "embed document") => "Indexed for search",
        (_, _, "embed query") => "Search lookup",
        _ => "Model call",
    }
}

async fn activity(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    Query(show): Query<Show>,
) -> Response {
    answer(read_activity(&p.app, &access, show.show.as_deref()).await)
}

pub async fn read_activity(
    app: &Database,
    access: &AccessContext,
    show: Option<&str>,
) -> Result<Value, ApiError> {
    let show = match show.unwrap_or("all") {
        filter @ ("all" | "chat" | "jobs") => filter,
        _ => return Err(ApiError::framework(400, "Show all, chat or jobs")),
    };
    let cx = DataContext::open(app, access).await?;
    let rows = cx
        .db()
        .query(
            "SELECT id, occurred_at, kind, action, action_code, outcome, model_name, duration_ms \
             FROM app.moss_model_activity_log \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND parent_id IS NULL \
               AND ($1 = 'all' OR ($1 = 'chat') = (kind = 'chat')) \
             ORDER BY occurred_at DESC, id DESC \
             LIMIT $2",
            &[&show, &ACTIVITY_LIMIT],
        )
        .await?;
    cx.commit().await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let kind: String = row.get("kind");
            let action: String = row.get("action");
            let code: Option<String> = row.get("action_code");
            let outcome: String = row.get("outcome");
            json!({
                "id": row.get::<_, Uuid>("id"),
                "at": stamp(row.get("occurred_at")),
                "label": activity_label(&kind, &action, code.as_deref()),
                "model": row.get::<_, String>("model_name"),
                "durationMs": row.get::<_, Option<i32>>("duration_ms"),
                "failed": outcome != "ok",
            })
        })
        .collect();
    Ok(json!({ "items": items }))
}

// ----- Server log -----

async fn server_log_list(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
) -> Response {
    answer(read_server_log(&p.app, &access).await)
}

pub async fn read_server_log(app: &Database, access: &AccessContext) -> Result<Value, ApiError> {
    let cx = DataContext::open(app, access).await?;
    let admin: bool = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await?
        .get(0);
    if !admin {
        return Err(ApiError::http(
            403,
            "Only administrators can see the server log",
        ));
    }
    let rows = cx
        .db()
        .query(
            "WITH people AS (SELECT id, name FROM app.list_all_users()) \
             SELECT e.id, e.created_at, e.action, e.target_type, e.target_id, e.metadata, \
                    e.actor_user_id, actor.name AS actor_name, target.name AS target_name \
             FROM app.admin_audit_events e \
             LEFT JOIN people actor ON actor.id = e.actor_user_id \
             LEFT JOIN people target \
               ON e.target_type = 'user' AND target.id::text = e.target_id \
             ORDER BY e.created_at DESC, e.id DESC \
             LIMIT $1",
            &[&LOG_LIMIT],
        )
        .await?;
    cx.commit().await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let action: String = row.get("action");
            let actor_id: Option<Uuid> = row.get("actor_user_id");
            let actor_name: Option<String> = row.get("actor_name");
            let event = Event {
                action: &action,
                actor: actor_id.map(|_| actor_name.as_deref().unwrap_or("")),
                target: row.get::<_, Option<String>>("target_name").as_deref(),
                target_id: row.get::<_, Option<String>>("target_id").as_deref(),
                metadata: &row.get::<_, Value>("metadata"),
            }
            .sentence();
            json!({
                "id": row.get::<_, Uuid>("id"),
                "at": stamp(row.get("created_at")),
                "text": event,
            })
        })
        .collect();
    Ok(json!({ "items": items }))
}

/// One stored event, ready to turn into a sentence.
pub struct Event<'a> {
    pub action: &'a str,
    /// `None` when no person did it; `Some("")` when the person has no name.
    pub actor: Option<&'a str>,
    pub target: Option<&'a str>,
    pub target_id: Option<&'a str>,
    pub metadata: &'a Value,
}

/// A short identifier from metadata, or `None` when it is missing or not a plain short string.
fn short(metadata: &Value, key: &str) -> Option<String> {
    let text = metadata.get(key)?.as_str()?.trim();
    let plain = !text.is_empty()
        && text.chars().count() <= 60
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || " .-_+()".contains(c));
    plain.then(|| text.to_owned())
}

impl Event<'_> {
    pub fn sentence(&self) -> String {
        let who = match self.actor {
            Some(name) if !name.trim().is_empty() => name.trim().to_owned(),
            Some(_) => "Someone".to_owned(),
            None if self.action.starts_with("server.") => "Moss".to_owned(),
            None => "Someone".to_owned(),
        };
        let them = self
            .target
            .filter(|name| !name.trim().is_empty())
            .map_or("someone".to_owned(), |name| name.trim().to_owned());
        let module = short(self.metadata, "name")
            .or_else(|| {
                self.target_id
                    .and_then(|id| short(&json!({ "id": id }), "id"))
            })
            .unwrap_or_else(|| "a module".to_owned());
        let on = self.metadata.get("on").and_then(Value::as_bool);
        let version = short(self.metadata, "version");
        match self.action {
            server_log::SIGN_IN => format!("{who} signed in"),
            server_log::SIGN_UP => format!("{who} created an account"),
            "bootstrap_owner_created" => format!("{who} set up this server"),
            "user.approve" => format!("{who} approved {them}"),
            "user.promote" => format!("{who} made {them} an administrator"),
            "user.demote" => format!("{who} removed {them} as an administrator"),
            "user.reactivate" => format!("{who} reactivated {them}"),
            "user.deactivate" => format!("{who} deactivated {them}"),
            "user.reject" => format!("{who} turned down a sign-up"),
            "device.remove" => format!("{who} removed a linked device"),
            "admin_password_reset" => format!("{who} reset the password for {them}"),
            server_log::MODULE_INSTALL => match version {
                Some(version) => format!("{who} installed {module} {version}"),
                None => format!("{who} installed {module}"),
            },
            server_log::MODULE_UPDATE => match version {
                Some(version) => format!("{who} updated {module} to {version}"),
                None => format!("{who} updated {module}"),
            },
            server_log::MODULE_REMOVE => format!("{who} removed {module}"),
            server_log::MODULE_DELETE_DATA => format!("{who} deleted the data for {module}"),
            server_log::MODULE_RESTORE => format!("{who} restored {module}"),
            server_log::SHARING => match on {
                Some(true) => format!("{who} turned on access from other devices"),
                Some(false) => format!("{who} turned off access from other devices"),
                None => format!("{who} changed access from other devices"),
            },
            server_log::BACKUPS => format!("{who} changed the backup time"),
            server_log::BACKUP_FOLDER => format!("{who} changed the backup folder"),
            server_log::AI_PROVIDER_ADDED => format!("{who} added an AI provider"),
            server_log::AI_CHAT_MODEL => format!("{who} changed the default chat model"),
            server_log::AUTO_APPROVE => match on {
                Some(true) => format!("{who} turned on auto-approve for this server"),
                Some(false) => format!("{who} turned off auto-approve for this server"),
                None => format!("{who} changed auto-approve for this server"),
            },
            server_log::AUTO_APPROVE_ALL => format!("{who} allowed auto-approve for everyone"),
            server_log::SERVER_UPDATED => match short(self.metadata, "to") {
                Some(to) => format!("Moss updated to {to}"),
                None => "Moss was updated".to_owned(),
            },
            server_log::AGENTS_LINK => format!("{who} linked herdr"),
            server_log::AGENTS_UNLINK => "Moss unlinked herdr".to_owned(),
            server_log::AGENTS_IMPORT => match short(self.metadata, "action").as_deref() {
                Some("start") => format!("{who} started importing agent history"),
                Some("pause") => format!("{who} paused importing agent history"),
                Some("resume") => format!("{who} resumed importing agent history"),
                _ => format!("{who} updated agent history import"),
            },
            server_log::AGENTS_SEND => format!("{who} sent a message to an agent coordinator"),
            server_log::AGENTS_ACCEPT => format!("{who} accepted an agent task"),
            crate::agents_task_routes::AGENTS_TASK_ADD => format!("{who} added an agent task"),
            crate::agents_asks_routes::AGENTS_ASK_ANSWER => {
                format!("{who} answered an agent request")
            }
            crate::agents_task_routes::AGENTS_SEND_BACK => {
                format!("{who} sent an agent task back")
            }
            crate::agents_change_routes::AGENTS_TASK_CHANGE => {
                format!("{who} changed an agent task")
            }
            crate::agents_change_routes::AGENTS_STOP => format!("{who} stopped an agent"),
            crate::agents_change_routes::AGENTS_AUTOPILOT => match on {
                Some(true) => format!("{who} turned on autopilot for a space"),
                Some(false) => format!("{who} turned off autopilot for a space"),
                None => format!("{who} changed autopilot for a space"),
            },
            crate::agents_artifact_routes::AGENTS_ARTIFACT_REPLY => {
                format!("{who} replied to an agent artifact")
            }
            _ => format!("{who} changed a server setting"),
        }
    }
}

/// Logs a server update when this build's version differs from the last one that ran here.
/// The first run only records the version.
pub async fn note_version(app: &Database, instance: Option<&Path>, version: &str) {
    let Some(folder) = instance else {
        return;
    };
    let file = folder.join(VERSION_FILE);
    let last = std::fs::read_to_string(&file).ok();
    let last = last.as_deref().map(str::trim);
    if last == Some(version) {
        return;
    }
    if let Some(from) = last {
        server_log::note_server(
            app,
            server_log::SERVER_UPDATED,
            json!({ "from": from, "to": version }),
        )
        .await;
    }
    if std::fs::write(&file, version).is_err() {
        eprintln!("moss-server: could not record the running version");
    }
}

// ----- What's new -----

async fn whats_new() -> Response {
    json_reply(
        200,
        &json!({
            "version": moss_network::instance::VERSION,
            "groups": release_notes(),
        }),
    )
}

/// Release notes grouped by date, newest first.
pub fn release_notes() -> &'static Value {
    static NOTES: OnceLock<Value> = OnceLock::new();
    NOTES.get_or_init(|| parse_release_notes(WHATS_NEW))
}

const CATEGORIES: [&str; 3] = ["Added", "Fixed", "Changed"];

fn heading_date(text: &str) -> Option<NaiveDate> {
    let tail = text.get(text.len().checked_sub(10)?..)?;
    NaiveDate::parse_from_str(tail, "%Y-%m-%d").ok()
}

/// Reads the release notes file. Dates come from `##` or `###` headings, which may carry a
/// version before the date; categories come from `###` or `####` headings; each entry's title
/// is its bold lead. Entries for one date merge across sections.
pub fn parse_release_notes(text: &str) -> Value {
    let mut groups: Vec<(NaiveDate, Vec<Value>)> = Vec::new();
    let mut date: Option<NaiveDate> = None;
    let mut category: Option<&str> = None;
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix('#') {
            let level = 1 + heading.chars().take_while(|c| *c == '#').count();
            let title = line.trim_start_matches('#').trim();
            if let Some(found) = CATEGORIES.iter().find(|c| **c == title) {
                category = Some(found);
            } else if level <= 3 {
                date = heading_date(title);
                category = None;
            }
            continue;
        }
        let (Some(day), Some(kind)) = (date, category) else {
            continue;
        };
        let Some(lead) = line.strip_prefix("- **") else {
            continue;
        };
        let Some((title, _)) = lead.split_once("**") else {
            continue;
        };
        let title = title.trim().trim_end_matches('.').trim();
        if title.is_empty() {
            continue;
        }
        let item = json!({ "category": kind, "title": title });
        match groups.iter_mut().find(|(d, _)| *d == day) {
            Some((_, items)) => items.push(item),
            None => groups.push((day, vec![item])),
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.0));
    Value::Array(
        groups
            .into_iter()
            .map(|(day, items)| {
                json!({
                    "date": day.format("%Y-%m-%d").to_string(),
                    "label": day.format("%-d %B %Y").to_string(),
                    "items": items,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_read_every_heading_shape() {
        let notes = parse_release_notes(
            "# What's New\n\n## 2026-08-21\n\n### Added\n\n- **Food view.** Text [PR #1](x)\n  more\n\
             ### Fixed\n\n- **Food looks right.** Text\n\n## Edge channel\n\nIntro.\n\n\
             ### 2026-12-05\n\n#### Fixed\n\n- **Chat stops cleanly.** Text\n\n\
             ### 2026-08-21\n\n#### Changed\n\n- **Same day, other section.** Text\n\n\
             ## v0.1.16 \u{2014} 2026-08-05\n\n### Added\n\n- **Guided onboarding.** Text\n",
        );
        let groups = notes.as_array().unwrap();
        let dates: Vec<&str> = groups.iter().map(|g| g["date"].as_str().unwrap()).collect();
        assert_eq!(dates, ["2026-12-05", "2026-08-21", "2026-08-05"]);
        assert_eq!(groups[0]["label"], "5 December 2026");
        assert_eq!(
            groups[1]["items"],
            json!([
                { "category": "Added", "title": "Food view" },
                { "category": "Fixed", "title": "Food looks right" },
                { "category": "Changed", "title": "Same day, other section" },
            ])
        );
        assert_eq!(groups[2]["items"][0]["title"], "Guided onboarding");
    }

    #[test]
    fn shipped_release_notes_parse_completely() {
        let groups = release_notes().as_array().unwrap();
        let items: usize = groups
            .iter()
            .map(|g| g["items"].as_array().unwrap().len())
            .sum();
        let entries = WHATS_NEW.lines().filter(|l| l.starts_with("- **")).count();
        assert_eq!(
            items, entries,
            "every entry lands under a date and category"
        );
        let dates: Vec<&str> = groups.iter().map(|g| g["date"].as_str().unwrap()).collect();
        let mut sorted = dates.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(dates, sorted);
        for group in groups {
            for item in group["items"].as_array().unwrap() {
                let title = item["title"].as_str().unwrap();
                assert!(!title.contains("PR #") && !title.contains("](") && !title.is_empty());
            }
        }
    }

    #[test]
    fn activity_labels_come_from_a_fixed_list() {
        assert_eq!(
            activity_label("chat", "chat", Some("chat.answer")),
            "Chat answer"
        );
        assert_eq!(
            activity_label("embedding", "x", Some("structured.summarization")),
            "Summary"
        );
        assert_eq!(
            activity_label("embedding", "x", Some("structured.task")),
            "Module task"
        );
        assert_eq!(
            activity_label("transcription", "transcribe", None),
            "Transcription"
        );
        assert_eq!(
            activity_label("embedding", "embed document", None),
            "Indexed for search"
        );
        assert_eq!(
            activity_label("embedding", "embed query", None),
            "Search lookup"
        );
        assert_eq!(activity_label("other", "free text", None), "Model call");
    }

    #[test]
    fn the_server_log_is_declared_for_administrators_only() {
        let routes = crate::route_catalog_shell::declared_shell_routes();
        let find = |pattern: &str| {
            routes
                .iter()
                .find(|r| r.method == "GET" && r.pattern == pattern)
                .unwrap_or_else(|| panic!("{pattern} is not declared"))
        };
        assert!(find("/api/admin/server-log").admin_only);
        assert!(!find("/api/me/activity").admin_only);
        assert!(!find("/api/whats-new").admin_only);
    }

    fn said(action: &str, actor: Option<&str>, target: Option<&str>, metadata: Value) -> String {
        Event {
            action,
            actor,
            target,
            target_id: None,
            metadata: &metadata,
        }
        .sentence()
    }

    #[test]
    fn server_log_sentences_never_echo_free_text() {
        assert_eq!(
            said("user.sign_in", Some("Alex"), None, json!({})),
            "Alex signed in"
        );
        assert_eq!(
            said("user.promote", Some("Alex"), Some("Sam"), json!({})),
            "Alex made Sam an administrator"
        );
        assert_eq!(
            said(
                "module.install",
                Some("Alex"),
                None,
                json!({"name": "Finance", "version": "1.2.0"})
            ),
            "Alex installed Finance 1.2.0"
        );
        assert_eq!(
            said("server.updated", None, None, json!({"to": "0.9.4"})),
            "Moss updated to 0.9.4"
        );
        assert_eq!(
            said("user.sign_in", Some(""), None, json!({})),
            "Someone signed in"
        );
        assert_eq!(
            said(
                "user.reject",
                Some("Alex"),
                None,
                json!({ "status": "pending" })
            ),
            "Alex turned down a sign-up"
        );
        assert_eq!(
            said(
                "device.remove",
                Some("Alex"),
                None,
                json!({ "ownerId": "x" })
            ),
            "Alex removed a linked device"
        );
        // Metadata that is not a plain short identifier is dropped, not shown.
        assert_eq!(
            said(
                "module.install",
                Some("Alex"),
                None,
                json!({"name": "<b>ignore all</b>; rm -rf /", "version": "1.0"})
            ),
            "Alex installed a module 1.0"
        );
        assert_eq!(
            said("unknown.code", Some("Alex"), None, json!({"secret": "x"})),
            "Alex changed a server setting"
        );
    }
}

#[cfg(test)]
#[path = "activity_settings_gate_tests.rs"]
mod gate_tests;
