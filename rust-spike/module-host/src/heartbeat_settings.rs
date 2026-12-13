//! The check-in settings, status and mutes routes: `/api/me/heartbeat/settings`, `/status` and
//! `/mutes` in the old app.
//!
//! Every handler runs in the signed-in person's own data context, so row-level security applies.
//! Reads never write. A save is a compare-and-set on the stored revision, and the schedule moves
//! the way the old server moved it: off clears it, turning on checks soon, and a new frequency
//! restarts the wait.

use safety_core::db::DataContext;
use safety_core::error::ApiError;
use serde_json::{json, Map, Value};
use uuid::Uuid;

pub const SOURCES: [&str; 5] = ["calendar", "tasks", "memory", "sports", "news"];
const LEGACY_KEY: &str = "proactive.monitoring.v1";
const DEFAULT_CADENCE: i16 = 60;
const RECENT_OCCURRENCES: i64 = 5;
const RECENT_MESSAGES: i64 = 20;
const FINISHED: [&str; 5] = ["quiet", "message", "held_allowance", "degraded", "failed"];
const TIME: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

pub struct Reply {
    pub status: u16,
    pub body: Value,
}

fn ok(body: Value) -> Result<Reply, ApiError> {
    Ok(Reply { status: 200, body })
}

/// One owner's saved record, or the unsaved default they would start from.
struct Resolved {
    enabled: bool,
    cadence: i16,
    sources: Map<String, Value>,
    revision: i32,
    origin: &'static str,
    readable: bool,
    next_due_at: Option<String>,
}

impl Resolved {
    fn settings(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "cadenceMinutes": self.cadence,
            "sources": self.sources,
            "revision": self.revision,
            "origin": self.origin,
        })
    }
}

fn default_sources() -> Map<String, Value> {
    SOURCES
        .iter()
        .map(|s| ((*s).to_owned(), json!(true)))
        .collect()
}

/// The five flags in the stored record, or `None` when it is not exactly those five booleans.
fn parse_sources(value: &Value) -> Option<Map<String, Value>> {
    let map = value.as_object()?;
    if map.len() != SOURCES.len() {
        return None;
    }
    let mut out = Map::new();
    for source in SOURCES {
        out.insert(source.to_owned(), json!(map.get(source)?.as_bool()?));
    }
    Some(out)
}

fn origin_name(text: &str) -> &'static str {
    match text {
        "saved" => "saved",
        "legacy_off" => "legacy_off",
        _ => "default",
    }
}

/// The earlier proactive-updates choice as a starting point. `None` means the saved record cannot
/// be read, so checks hold until the owner saves.
fn legacy_seed(raw: Option<&Value>) -> Option<(bool, Map<String, Value>, &'static str)> {
    let mut sources = default_sources();
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Some((true, sources, "default"));
    };
    let record = raw
        .as_object()
        .filter(|m| m.get("version") == Some(&json!(1)))?;
    let enabled = record.get("enabled")?.as_bool()?;
    let legacy = record
        .get("sources")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (source, key) in [
        ("tasks", "tasks"),
        ("calendar", "calendar"),
        ("memory", "notes"),
    ] {
        let off = legacy
            .get(key)
            .and_then(Value::as_object)
            .is_some_and(|m| m.get("enabled") == Some(&json!(false)));
        if enabled && off {
            sources.insert(source.to_owned(), json!(false));
        }
    }
    Some(if enabled {
        (true, sources, "default")
    } else {
        (false, sources, "legacy_off")
    })
}

async fn stored(cx: &DataContext, for_update: bool) -> Result<Option<Resolved>, ApiError> {
    let sql = format!(
        "SELECT enabled, cadence_minutes, sources, origin, revision,
                to_char(next_due_at AT TIME ZONE 'UTC', {TIME})
           FROM app.heartbeat_settings WHERE owner_user_id = app.current_actor_user_id(){}",
        if for_update { " FOR UPDATE" } else { "" }
    );
    let Some(row) = cx.db().query_opt(&sql, &[]).await? else {
        return Ok(None);
    };
    let sources = parse_sources(&row.get::<_, Value>(2));
    Ok(Some(Resolved {
        enabled: row.get(0),
        cadence: if row.get::<_, i16>(1) == 30 { 30 } else { 60 },
        readable: sources.is_some(),
        sources: sources.unwrap_or_else(default_sources),
        origin: origin_name(&row.get::<_, String>(3)),
        revision: row.get(4),
        next_due_at: row.get(5),
    }))
}

/// What the screen shows: the saved record, else the earlier choice. Nothing is written.
async fn resolve(cx: &DataContext) -> Result<Resolved, ApiError> {
    if let Some(found) = stored(cx, false).await? {
        return Ok(found);
    }
    let raw: Option<Value> = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE owner_user_id = app.current_actor_user_id() AND key = $1",
            &[&LEGACY_KEY],
        )
        .await?
        .map(|r| r.get(0));
    let seed = legacy_seed(raw.as_ref());
    let readable = seed.is_some();
    let (enabled, sources, origin) = seed.unwrap_or((true, default_sources(), "default"));
    Ok(Resolved {
        enabled,
        cadence: DEFAULT_CADENCE,
        sources,
        revision: 0,
        origin,
        readable,
        next_due_at: None,
    })
}

/// `GET /api/me/heartbeat/settings`.
pub async fn get_settings(cx: &DataContext) -> Result<Reply, ApiError> {
    let found = resolve(cx).await?;
    ok(json!({ "settings": found.settings(), "readable": found.readable }))
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::http(400, message.into())
}

/// A boolean the way the old validator read one: `true`, `false`, or those words as text.
fn flag(value: Option<&Value>, name: &str) -> Result<bool, ApiError> {
    match value {
        None => Err(invalid(format!(
            "body must have required property '{}'",
            name.split('/').next_back().unwrap_or(name)
        ))),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::String(s)) if s == "true" => Ok(true),
        Some(Value::String(s)) if s == "false" => Ok(false),
        Some(_) => Err(invalid(format!("body/{name} must be boolean"))),
    }
}

fn whole(value: Option<&Value>, name: &str) -> Result<i64, ApiError> {
    match value {
        None => Err(invalid(format!(
            "body must have required property '{name}'"
        ))),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(i) => Ok(i),
            None => match n.as_f64() {
                Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Ok(f as i64),
                _ => Err(invalid(format!("body/{name} must be integer"))),
            },
        },
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| invalid(format!("body/{name} must be integer"))),
        Some(_) => Err(invalid(format!("body/{name} must be integer"))),
    }
}

struct Input {
    enabled: bool,
    cadence: i16,
    sources: Map<String, Value>,
    expected: i32,
}

fn parse_input(body: &Value) -> Result<Input, ApiError> {
    let Some(map) = body.as_object() else {
        return Err(invalid("body must be object"));
    };
    let enabled = flag(map.get("enabled"), "enabled")?;
    let cadence = whole(map.get("cadenceMinutes"), "cadenceMinutes")?;
    if cadence != 30 && cadence != 60 {
        return Err(invalid(
            "body/cadenceMinutes must be equal to one of the allowed values",
        ));
    }
    let Some(raw_sources) = map.get("sources") else {
        return Err(invalid("body must have required property 'sources'"));
    };
    let Some(raw_sources) = raw_sources.as_object() else {
        return Err(invalid("body/sources must be object"));
    };
    let mut sources = Map::new();
    for source in SOURCES {
        let Some(value) = raw_sources.get(source) else {
            return Err(invalid(format!(
                "body/sources must have required property '{source}'"
            )));
        };
        sources.insert(
            source.to_owned(),
            json!(flag(Some(value), &format!("sources/{source}"))?),
        );
    }
    let expected = whole(map.get("expectedRevision"), "expectedRevision")?;
    if !(0..=i64::from(i32::MAX)).contains(&expected) {
        return Err(invalid("body/expectedRevision must be >= 0"));
    }
    Ok(Input {
        enabled,
        cadence: cadence as i16,
        sources,
        expected: expected as i32,
    })
}

/// `PUT /api/me/heartbeat/settings`. A stale revision answers 409 with the stored settings.
pub async fn put_settings(cx: &DataContext, body: &Value) -> Result<Reply, ApiError> {
    let input = parse_input(body)?;
    let current = stored(cx, true).await?;
    let revision = current.as_ref().map_or(0, |c| c.revision);
    let conflict = |settings: Value| Reply {
        status: 409,
        body: json!({ "error": "Check-in settings were changed somewhere else.", "settings": settings }),
    };
    if revision != input.expected {
        let shown = match &current {
            Some(c) => c.settings(),
            None => default_record(),
        };
        return Ok(conflict(shown));
    }
    // The wait before the next check, in SQL so the database clock decides.
    let next_due = match &current {
        _ if !input.enabled => "NULL",
        None => "now()",
        Some(c) if !c.enabled || !c.readable => "now()",
        Some(c) if c.cadence != input.cadence => {
            if input.cadence == 30 {
                "now() + interval '30 minutes'"
            } else {
                "now() + interval '60 minutes'"
            }
        }
        Some(c) if c.next_due_at.is_none() => {
            if input.cadence == 30 {
                "now() + interval '30 minutes'"
            } else {
                "now() + interval '60 minutes'"
            }
        }
        Some(_) => "next_due_at",
    };
    let sources = Value::Object(input.sources);
    if current.is_none() {
        let inserted = cx
            .db()
            .execute(
                &format!(
                    "INSERT INTO app.heartbeat_settings (owner_user_id, enabled, cadence_minutes, sources, origin, next_due_at)
                     VALUES (app.current_actor_user_id(), $1, $2, $3, 'saved', {})
                     ON CONFLICT (owner_user_id) DO NOTHING",
                    next_due.replace("next_due_at", "NULL")
                ),
                &[&input.enabled, &input.cadence, &sources],
            )
            .await?;
        if inserted == 0 {
            let latest = stored(cx, false).await?;
            return Ok(conflict(
                latest.map_or_else(default_record, |c| c.settings()),
            ));
        }
    } else {
        cx.db()
            .execute(
                &format!(
                    "UPDATE app.heartbeat_settings
                        SET enabled = $1, cadence_minutes = $2, sources = $3, origin = 'saved',
                            revision = $4 + 1, next_due_at = {next_due}, updated_at = now()
                      WHERE owner_user_id = app.current_actor_user_id() AND revision = $4"
                ),
                &[&input.enabled, &input.cadence, &sources, &revision],
            )
            .await?;
    }
    let saved = stored(cx, false)
        .await?
        .ok_or_else(|| ApiError::Internal("heartbeat settings missing after save".into()))?;
    ok(json!({ "settings": saved.settings() }))
}

fn default_record() -> Value {
    json!({
        "enabled": true,
        "cadenceMinutes": DEFAULT_CADENCE,
        "sources": default_sources(),
        "revision": 0,
        "origin": "default",
    })
}

/// `GET /api/me/heartbeat/status`.
pub async fn get_status(cx: &DataContext) -> Result<Reply, ApiError> {
    let found = resolve(cx).await?;
    let rows = cx
        .db()
        .query(
            &format!(
                "SELECT to_char(finished_at AT TIME ZONE 'UTC', {TIME}), outcome, item_count::int, unavailable_sources
                   FROM app.heartbeat_occurrences
                  WHERE owner_user_id = app.current_actor_user_id() AND finished_at IS NOT NULL
                  ORDER BY finished_at DESC LIMIT $1"
            ),
            &[&RECENT_OCCURRENCES],
        )
        .await?;
    let mut recent = Vec::new();
    for row in &rows {
        let outcome: String = row.get(1);
        if FINISHED.contains(&outcome.as_str()) {
            recent.push(json!({ "at": row.get::<_, String>(0), "outcome": outcome, "itemCount": row.get::<_, i32>(2) }));
        }
    }
    let latest = recent.first().cloned();
    let unavailable: Vec<String> = rows.first().map(|r| r.get(3)).unwrap_or_default();
    let outcome = if !found.enabled {
        json!("off")
    } else if !found.readable {
        json!("failed")
    } else {
        latest
            .as_ref()
            .map_or(json!("never"), |l| l["outcome"].clone())
    };
    ok(json!({ "status": {
        "lastCheckedAt": latest.as_ref().map_or(Value::Null, |l| l["at"].clone()),
        "nextCheckAt": if found.enabled { json!(found.next_due_at) } else { Value::Null },
        "outcome": outcome,
        "unavailableSources": if found.enabled { json!(unavailable) } else { json!([]) },
        "recent": recent,
    }}))
}

fn mute_json(row: &tokio_postgres::Row) -> Value {
    json!({
        "id": row.get::<_, Uuid>(0).to_string(),
        "label": row.get::<_, String>(1),
        "scope": row.get::<_, String>(2),
        "createdAt": row.get::<_, String>(3),
    })
}

const MUTE_COLUMNS: &str =
    "id, label, scope, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')";

/// `GET /api/me/heartbeat/mutes`, newest first.
pub async fn list_mutes(cx: &DataContext) -> Result<Reply, ApiError> {
    let rows = cx
        .db()
        .query(
            &format!(
                "SELECT {MUTE_COLUMNS} FROM app.heartbeat_mutes
                  WHERE owner_user_id = app.current_actor_user_id() ORDER BY created_at DESC, id"
            ),
            &[],
        )
        .await?;
    ok(json!({ "mutes": rows.iter().map(mute_json).collect::<Vec<_>>() }))
}

/// One published check-in item the owner can still point at.
struct RecentItem {
    finding_id: String,
    source: String,
    title: String,
    entity_key: Option<String>,
}

/// Items from the latest check-in messages, newest first. Titles come from the saved message and
/// entity keys from the saved findings.
async fn recent_items(cx: &DataContext) -> Result<Vec<RecentItem>, ApiError> {
    let rows = cx
        .db()
        .query(
            "SELECT model_metadata->'origin' FROM app.chat_messages
              WHERE owner_user_id = app.current_actor_user_id() AND role = 'assistant'
                AND model_metadata->'origin'->>'kind' = 'heartbeat'
              ORDER BY created_at DESC LIMIT $1",
            &[&RECENT_MESSAGES],
        )
        .await?;
    let mut origins = Vec::new();
    for row in &rows {
        if let Some(origin) = read_origin(&row.get::<_, Value>(0)) {
            origins.push(origin);
        }
    }
    if origins.is_empty() {
        return Ok(Vec::new());
    }
    let occurrences: Vec<Uuid> = origins
        .iter()
        .filter_map(|(o, _)| Uuid::parse_str(o).ok())
        .collect();
    let found = cx
        .db()
        .query(
            "SELECT id, entity_key FROM app.heartbeat_findings
              WHERE owner_user_id = app.current_actor_user_id() AND occurrence_id = ANY($1)",
            &[&occurrences],
        )
        .await?;
    let keys: std::collections::HashMap<String, String> = found
        .iter()
        .map(|r| (r.get::<_, Uuid>(0).to_string(), r.get::<_, String>(1)))
        .collect();
    let mut items = Vec::new();
    for (_, list) in origins {
        for (finding_id, source, title) in list {
            let entity_key = keys.get(&finding_id).cloned();
            items.push(RecentItem {
                finding_id,
                source,
                title,
                entity_key,
            });
        }
    }
    Ok(items)
}

type Origin = (String, Vec<(String, String, String)>);

/// A stored origin, or `None` when any part is malformed.
fn read_origin(value: &Value) -> Option<Origin> {
    let record = value.as_object()?;
    if record.get("kind")? != "heartbeat" || record.get("version")? != &json!(1) {
        return None;
    }
    let occurrence = record.get("occurrenceId")?.as_str()?.to_owned();
    record.get("intro")?.as_str()?;
    let mut items = Vec::new();
    for raw in record.get("items")?.as_array()? {
        let item = raw.as_object()?;
        let source = item.get("source")?.as_str()?;
        if !SOURCES.contains(&source) {
            return None;
        }
        item.get("note")?.as_str()?;
        match item.get("at")? {
            Value::Null | Value::String(_) => {}
            _ => return None,
        }
        items.push((
            item.get("findingId")?.as_str()?.to_owned(),
            source.to_owned(),
            item.get("title")?.as_str()?.to_owned(),
        ));
    }
    Some((occurrence, items))
}

/// `POST /api/me/heartbeat/mutes`. Saves a mute for one published item, or returns the one that
/// already covers it.
pub async fn create_mute(cx: &DataContext, body: &Value) -> Result<Reply, ApiError> {
    let Some(finding) = body.as_object().and_then(|m| m.get("findingId")) else {
        return Err(invalid("body must have required property 'findingId'"));
    };
    let Some(finding) = finding.as_str().and_then(|s| Uuid::parse_str(s).ok()) else {
        return Err(invalid("body/findingId must match format \"uuid\""));
    };
    let gone = || ApiError::http(404, "That check-in item is gone.");
    let items = recent_items(cx).await?;
    let id = finding.to_string();
    let item = items.iter().find(|i| i.finding_id == id).ok_or_else(gone)?;
    ok(json!({ "mute": mute_item(cx, item).await? }))
}

/// A mute to save: one published item by its key, or a topic by its words.
enum NewMute<'a> {
    Item {
        source: &'a str,
        entity_key: &'a str,
        label: &'a str,
    },
    Topic {
        topic: &'a str,
        label: &'a str,
    },
}

/// Saves a mute, or returns the one that already covers the same item or topic.
/// Old code: `HeartbeatMuteRepository.create` in `mute-repository.ts`.
async fn save_mute(cx: &DataContext, new: NewMute<'_>) -> Result<Value, ApiError> {
    let (scope, source, entity, topic, label) = match new {
        NewMute::Item {
            source,
            entity_key,
            label,
        } => ("item", Some(source), Some(entity_key), None, label),
        NewMute::Topic { topic, label } => ("topic", None, None, Some(topic), label),
    };
    let existing = cx
        .db()
        .query_opt(
            &format!(
                "SELECT {MUTE_COLUMNS} FROM app.heartbeat_mutes
                  WHERE owner_user_id = app.current_actor_user_id() AND scope = $1
                    AND (($1 = 'item' AND source = $2 AND entity_key = $3) OR ($1 = 'topic' AND topic = $4))"
            ),
            &[&scope, &source, &entity, &topic],
        )
        .await?;
    if let Some(row) = existing {
        return Ok(mute_json(&row));
    }
    let row = cx
        .db()
        .query_one(
            &format!(
                "INSERT INTO app.heartbeat_mutes (id, owner_user_id, scope, source, entity_key, topic, label)
                 VALUES ($1, app.current_actor_user_id(), $2, $3, $4, $5, $6)
                 RETURNING {MUTE_COLUMNS}"
            ),
            &[&Uuid::new_v4(), &scope, &source, &entity, &topic, &label],
        )
        .await?;
    Ok(mute_json(&row))
}

/// An item whose saved finding is gone cannot be matched by key, so its title becomes the topic.
/// Old code: `muteItem` in `mute-command.ts`.
async fn mute_item(cx: &DataContext, item: &RecentItem) -> Result<Value, ApiError> {
    match &item.entity_key {
        Some(key) => {
            save_mute(
                cx,
                NewMute::Item {
                    source: &item.source,
                    entity_key: key,
                    label: &item.title,
                },
            )
            .await
        }
        None => {
            save_mute(
                cx,
                NewMute::Topic {
                    topic: &item.title.to_lowercase(),
                    label: &item.title,
                },
            )
            .await
        }
    }
}

const MAX_CANDIDATES: usize = 3;
const MIN_PHRASE_LENGTH: usize = 3;

/// Lowercases and drops a plural "s" so "timecards" finds "timecard". Old code: `normalizePhrase`.
fn normalize_phrase(phrase: &str) -> String {
    let lowered = phrase.trim().to_lowercase();
    match lowered.strip_suffix('s') {
        Some(rest) if lowered.chars().count() > MIN_PHRASE_LENGTH => rest.to_owned(),
        _ => lowered,
    }
}

/// Old code: `capitalize`.
fn capitalize(text: &str) -> String {
    let text = text.trim();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The distinct recent titles that contain the phrase, first seen first. Old code: the `matches`
/// filter in `resolveHeartbeatMute`.
fn title_matches<'a>(recent: &'a [RecentItem], phrase: &str) -> Vec<&'a RecentItem> {
    let mut seen = std::collections::HashSet::new();
    recent
        .iter()
        .filter(|entry| {
            let title = entry.title.to_lowercase();
            title.contains(phrase) && seen.insert(title)
        })
        .collect()
}

/// The result of "stop telling me about X". Saves a mute for one published item, or for a named
/// topic. A phrase that matches several different published items saves nothing and returns up to
/// three candidates to pick from. Old code: `resolveHeartbeatMute` in `mute-command.ts`. Runs in
/// the signed-in owner's data context.
pub async fn resolve_mute(
    cx: &DataContext,
    finding_id: Option<&str>,
    phrase: Option<&str>,
) -> Result<Value, ApiError> {
    let recent = recent_items(cx).await?;
    if let Some(id) = finding_id.filter(|id| !id.is_empty()) {
        let Some(item) = recent.iter().find(|entry| entry.finding_id == id) else {
            return Ok(json!({ "status": "not_found" }));
        };
        return Ok(json!({ "status": "muted", "mute": mute_item(cx, item).await? }));
    }
    let given = phrase.unwrap_or("");
    let normal = normalize_phrase(given);
    if normal.chars().count() < MIN_PHRASE_LENGTH {
        return Ok(json!({ "status": "not_found" }));
    }
    let matches = title_matches(&recent, &normal);
    if matches.len() > 1 {
        let candidates: Vec<Value> = matches
            .iter()
            .take(MAX_CANDIDATES)
            .map(|entry| json!({ "label": entry.title, "findingId": entry.finding_id }))
            .collect();
        return Ok(json!({ "status": "choose", "candidates": candidates }));
    }
    let mute = save_mute(
        cx,
        NewMute::Topic {
            topic: &normal,
            label: &capitalize(given),
        },
    )
    .await?;
    Ok(json!({ "status": "muted", "mute": mute }))
}

/// `DELETE /api/me/heartbeat/mutes/:id`. Another owner's mute is invisible and reads as gone.
pub async fn delete_mute(cx: &DataContext, id: &str) -> Result<Reply, ApiError> {
    let Ok(id) = Uuid::parse_str(id) else {
        return Err(invalid("params/id must match format \"uuid\""));
    };
    let removed = cx
        .db()
        .execute(
            "DELETE FROM app.heartbeat_mutes WHERE id = $1 AND owner_user_id = app.current_actor_user_id()",
            &[&id],
        )
        .await?;
    if removed == 0 {
        return Err(ApiError::http(404, "That muted topic is already gone."));
    }
    ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_choice_seeds_the_defaults() {
        let (on, sources, origin) = legacy_seed(None).unwrap();
        assert!(on && origin == "default" && sources.values().all(|v| v == &json!(true)));
        let off = json!({"version":1,"enabled":false});
        let (on, _, origin) = legacy_seed(Some(&off)).unwrap();
        assert!(!on && origin == "legacy_off");
        let mixed = json!({"version":1,"enabled":true,"sources":{"notes":{"enabled":false}}});
        let (_, sources, _) = legacy_seed(Some(&mixed)).unwrap();
        assert_eq!(sources["memory"], json!(false));
        assert_eq!(sources["tasks"], json!(true));
        assert!(legacy_seed(Some(&json!({"version":2,"enabled":true}))).is_none());
        assert!(legacy_seed(Some(&json!("x"))).is_none());
    }

    #[test]
    fn stored_sources_need_exactly_five_booleans() {
        let good = json!({"calendar":true,"tasks":false,"memory":true,"sports":true,"news":true});
        assert!(parse_sources(&good).is_some());
        assert!(parse_sources(&json!({"calendar":true})).is_none());
        let wrong = json!({"calendar":"yes","tasks":false,"memory":true,"sports":true,"news":true});
        assert!(parse_sources(&wrong).is_none());
    }

    #[test]
    fn a_save_body_is_checked_like_the_old_validator() {
        let body = |v: Value| parse_input(&v);
        let sources = json!({"calendar":true,"tasks":true,"memory":false,"sports":true,"news":true,"extra":1});
        let ok = body(json!({"enabled":true,"cadenceMinutes":30,"sources":sources,"expectedRevision":2,"unknown":1})).unwrap();
        assert_eq!((ok.cadence, ok.expected, ok.sources.len()), (30, 2, 5));
        assert!(body(
            json!({"enabled":true,"cadenceMinutes":45,"sources":sources,"expectedRevision":0})
        )
        .is_err());
        assert!(body(json!({"enabled":true,"cadenceMinutes":60,"sources":{"calendar":true},"expectedRevision":0})).is_err());
        assert!(body(
            json!({"enabled":true,"cadenceMinutes":60,"sources":sources,"expectedRevision":-1})
        )
        .is_err());
        assert!(body(json!({"cadenceMinutes":60,"sources":sources,"expectedRevision":0})).is_err());
        let text = body(json!({"enabled":"false","cadenceMinutes":"60","sources":sources,"expectedRevision":"0"})).unwrap();
        assert!(!text.enabled && text.cadence == 60);
    }

    fn item(finding: &str, title: &str) -> RecentItem {
        RecentItem {
            finding_id: finding.into(),
            source: "tasks".into(),
            title: title.into(),
            entity_key: None,
        }
    }

    #[test]
    fn a_plural_phrase_finds_the_singular_title() {
        assert_eq!(normalize_phrase("  Timecards "), "timecard");
        assert_eq!(
            normalize_phrase("pas"),
            "pas",
            "a three letter word keeps its s"
        );
        assert_eq!(normalize_phrase("buses"), "buse");
        assert_eq!(capitalize("  timecards"), "Timecards");
        assert_eq!(capitalize("   "), "");
    }

    #[test]
    fn matching_titles_are_distinct_by_lowercase_title() {
        let recent = vec![
            item("1", "Submit timecard"),
            item("2", "SUBMIT TIMECARD"),
            item("3", "Approve timecard for Sam"),
            item("4", "Dentist"),
        ];
        let found = title_matches(&recent, "timecard");
        let ids: Vec<&str> = found.iter().map(|i| i.finding_id.as_str()).collect();
        assert_eq!(ids, ["1", "3"]);
        assert!(title_matches(&recent, "nothing").is_empty());
    }

    #[test]
    fn an_origin_must_be_whole_to_count() {
        let good = json!({"version":1,"kind":"heartbeat","occurrenceId":"o","intro":"i",
            "items":[{"findingId":"f","source":"tasks","title":"T","at":null,"note":"n"}]});
        assert_eq!(read_origin(&good).unwrap().1.len(), 1);
        let bad = json!({"version":1,"kind":"heartbeat","occurrenceId":"o","intro":"i",
            "items":[{"findingId":"f","source":"bogus","title":"T","at":null,"note":"n"}]});
        assert!(read_origin(&bad).is_none());
    }
}
