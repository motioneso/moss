//! Memory sync for goals. A saved goal queues one metadata-only job. The job writes the goal's
//! briefing into the Memory entry found by the alias `jarvis_goal:<id>`, or forgets that entry
//! when the goal is gone or archived.
use crate::goals::{self, EVIDENCE, GOALS};
use moss_module_sdk::{
    query::{Filter, Order, Query},
    Client, Error, Host, Result,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const QUEUE: &str = "goals-memory-sync";
const DATABASE: &str = "DatabaseError";
const MEMORY: &str = "MemoryError";
const HOST: &str = "HostError";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    queue: String,
    parameters: Reference,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    #[serde(rename = "goal-id")]
    goal_id: String,
}

/// A repeat save of the same goal version maps to the same key, so the queue keeps one job per
/// goal version, as the old `sync:<goal>:<updated_at>` key did. The advisory lock the old worker
/// took is not available to a guest, and a key per goal alone would drop every later version.
fn job_key(goal_id: &str, updated_at: &str) -> String {
    let mut digest: [u8; 32] =
        Sha256::digest(format!("goals-memory-sync:{goal_id}:{updated_at}").as_bytes()).into();
    digest[6] = (digest[6] & 0x0f) | 0x50;
    digest[8] = (digest[8] & 0x3f) | 0x80;
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Queues a sync after the invocation commits. `goal` is the saved row.
pub fn enqueue<H: Host + ?Sized>(host: &H, goal: &Value) -> Result<()> {
    let bad = || Error::new("Invalid goal row");
    let id = goal["id"].as_str().ok_or_else(bad)?;
    let updated_at = crate::util::iso(&goal["updated_at"])?;
    let context = host.call("context", "read", "call", json!({}))?;
    let now = context["now"]
        .as_str()
        .ok_or_else(|| Error::new("Host clock unavailable"))?;
    host.call(
        "jobs",
        "enqueue-after-commit",
        QUEUE,
        json!({"params":{"goal-id":id},"idempotencyKey":job_key(id, &updated_at),"availableAt":now}),
    )?;
    Ok(())
}

/// The text the old worker wrote, byte for byte.
pub fn briefing(goal: &Value, evidence: &[Value]) -> Result<String> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut parts = vec![
        format!("Desired Outcome: {}", text(&goal["desired_outcome"])),
        format!("Status: {}", text(&goal["status"])),
        format!("Priority: {}", goal["priority"].as_i64().unwrap_or(0)),
    ];
    if !goal["target_at"].is_null() {
        parts.push(format!("Target: {}", crate::util::iso(&goal["target_at"])?));
    }
    for (label, column) in [
        ("Progress", "last_progress_summary"),
        ("Blockers", "blocker_summary"),
        ("Next Action", "next_suggested_action"),
    ] {
        let value = text(&goal[column]);
        if !value.is_empty() {
            parts.push(format!("{label}: {value}"));
        }
    }
    if !evidence.is_empty() {
        parts.push("\nRecent Evidence:".into());
        for item in evidence.iter().take(10) {
            parts.push(format!(
                "- [{}] {} (from {})",
                text(&item["evidence_kind"]),
                text(&item["summary"]),
                text(&item["source_label"])
            ));
        }
    }
    Ok(parts.join("\n"))
}

/// Memory answers a public call with `{"ok": value}` or `{"error": {statusCode, error}}`.
fn memory<H: Host + ?Sized>(host: &H, name: &str, parameters: Value) -> Result<Value> {
    let answer = Client(host).api("memory", name, parameters)?;
    if answer.get("error").is_some() {
        return Err(Error::new("Memory refused the call"));
    }
    Ok(answer["ok"].clone())
}

fn alias_entity<H: Host + ?Sized>(host: &H, alias: &str) -> Result<Option<String>> {
    let found = memory(host, "findEntityByAlias", json!({"alias": alias}))?;
    Ok(found["entityId"].as_str().map(str::to_owned))
}

fn forget<H: Host + ?Sized>(host: &H, alias: &str) -> Result<()> {
    if let Some(entity) = alias_entity(host, alias)? {
        memory(host, "forgetEntity", json!({"id": entity}))?;
    }
    Ok(())
}

/// Writes the briefing. The error carries the class the goal row records.
fn write<H: Host + ?Sized>(
    host: &H,
    goal: &Value,
    alias: &str,
) -> std::result::Result<(), (&'static str, Error)> {
    let id = goal["id"].as_str().unwrap_or_default();
    let mut query = Query::select(Filter::eq("goal_id", id));
    query.order = vec![Order {
        column: "created_at".into(),
        descending: true,
    }];
    query.limit = Some(10);
    let evidence = Client(host)
        .query(EVIDENCE, &query)
        .map_err(|e| (DATABASE, e))?;
    let summary = briefing(goal, &evidence).map_err(|e| (DATABASE, e))?;
    let title = goal["title"].as_str().unwrap_or_default();
    match alias_entity(host, alias).map_err(|e| (MEMORY, e))? {
        Some(entity) => {
            memory(
                host,
                "updateEntity",
                json!({"id": entity, "name": title, "summary": summary}),
            )
            .map_err(|e| (MEMORY, e))?;
        }
        None => {
            let created = memory(
                host,
                "createEntity",
                json!({
                    "kind": "goal",
                    "name": title,
                    "summary": summary,
                    "importance": goal["priority"].as_f64().unwrap_or(3.0) / 5.0,
                    "pinned": goal["status"] == "active",
                }),
            )
            .map_err(|e| (MEMORY, e))?;
            let entity = created["entity"]["id"]
                .as_str()
                .ok_or((MEMORY, Error::new("Memory entity missing")))?;
            memory(
                host,
                "addAlias",
                json!({"entityId": entity, "alias": alias, "ambiguous": false}),
            )
            .map_err(|e| (MEMORY, e))?;
        }
    }
    // The job reads the goal's current version, so that version is what it stamps.
    let now = host
        .call("context", "read", "call", json!({}))
        .map_err(|e| (DATABASE, e))?["now"]
        .clone();
    Client(host)
        .query(
            GOALS,
            &Query::update(
                Filter::eq("id", id),
                crate::util::values(vec![
                    ("memory_synced_at", now),
                    ("memory_synced_goal_updated_at", goal["updated_at"].clone()),
                    ("memory_sync_error_class", Value::Null),
                ]),
            ),
        )
        .map_err(|e| (DATABASE, e))?;
    Ok(())
}

/// Runs one queued sync. A failure is returned with its class so the queue retries and the host
/// reports the class back through `failed`. The attempt's own writes are rolled back.
pub fn handle<H: Host + ?Sized>(host: &H, payload: &str) -> Result<String> {
    let job: Job = serde_json::from_str(payload)?;
    if job.queue != QUEUE {
        return Err(Error::new("Unknown Goals job"));
    }
    let id = job.parameters.goal_id;
    let alias = format!("jarvis_goal:{id}");
    match goals::find(host, &id)? {
        None => forget(host, &alias)?,
        Some(goal) if goal["status"] == "archived" => forget(host, &alias)?,
        Some(goal) => {
            if let Err((class, _)) = write(host, &goal, &alias) {
                return Err(Error::public(class, "The goal could not be synced"));
            }
        }
    }
    Ok("{}".into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Failure {
    queue: String,
    parameters: Reference,
    error: String,
    // Host timing belongs to the failure envelope, even though Goals does not use it.
    #[serde(default, rename = "turnStartedMicros")]
    _turn_started_micros: Option<u64>,
}

/// Records the class of a failed attempt. The host calls this in its own committed call because
/// the failed attempt's writes are rolled back.
pub fn failed<H: Host + ?Sized>(host: &H, payload: &str) -> Result<String> {
    let failure: Failure = serde_json::from_str(payload)?;
    if failure.queue != QUEUE || !matches!(failure.error.as_str(), DATABASE | MEMORY | HOST) {
        return Err(Error::new("Unknown Goals job failure"));
    }
    Client(host).query(
        GOALS,
        &Query::update(
            Filter::eq("id", failure.parameters.goal_id.as_str()),
            crate::util::values(vec![("memory_sync_error_class", json!(failure.error))]),
        ),
    )?;
    Ok("{}".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal() -> Value {
        json!({"desired_outcome":"Run","status":"active","priority":4,"target_at":null,
            "last_progress_summary":"","blocker_summary":null,"next_suggested_action":null})
    }

    #[test]
    fn the_briefing_has_the_old_shape() {
        assert_eq!(
            briefing(&goal(), &[]).unwrap(),
            "Desired Outcome: Run\nStatus: active\nPriority: 4"
        );
        let mut full = goal();
        full["target_at"] = json!("2026-12-31T10:00:00+00:00");
        full["last_progress_summary"] = json!("Half");
        full["blocker_summary"] = json!("Knee");
        full["next_suggested_action"] = json!("Rest");
        let evidence =
            [json!({"evidence_kind":"progress","summary":"Ran 5k","source_label":"Watch"})];
        assert_eq!(
            briefing(&full, &evidence).unwrap(),
            "Desired Outcome: Run\nStatus: active\nPriority: 4\nTarget: 2026-12-31T10:00:00.000Z\n\
             Progress: Half\nBlockers: Knee\nNext Action: Rest\n\nRecent Evidence:\n- [progress] Ran 5k (from Watch)"
        );
    }

    #[test]
    fn only_ten_evidence_lines_are_written() {
        let rows: Vec<Value> = (0..12)
            .map(
                |n| json!({"evidence_kind":"context","summary":format!("e{n}"),"source_label":"S"}),
            )
            .collect();
        let text = briefing(&goal(), &rows).unwrap();
        assert!(text.contains("e9") && !text.contains("e10"));
    }

    #[test]
    fn a_job_key_is_stable_per_version_and_differs_between_versions() {
        let id = "00000000-0000-4000-8000-000000000001";
        assert_eq!(job_key(id, "a"), job_key(id, "a"));
        assert_ne!(job_key(id, "a"), job_key(id, "b"));
        assert!(crate::util::is_uuid(&job_key(id, "a")));
    }
}
