//! `chat.archive-day`: writes one owner's chat for one local day into the linked notes folder.
//!
//! Ported from `handleArchiveDayJob` in `packages/chat/src/jobs.ts`. The job reads the day's
//! stored messages through the owner's data context and hands the sessions to the Notes module's
//! `writeDailyChatArchive` call, which does all file work and queues the notes sync. This crate
//! never touches the filesystem. The payload carries the owner and the local day only.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Datelike, NaiveDate, SecondsFormat, Utc};
use moss_agent_backend::{Overview, OwnerId, Status};
use moss_platform_contracts::{Actor, Error};
use safety_core::redact::redact_text;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::chat_jobs::db;
use crate::locale::format_time;
use crate::HostJobs;

pub const ARCHIVE_DAY: &str = "chat.archive-day";

pub const ENABLED_KEY: &str = "chat-archive.enabled";
pub const FOLDER_KEY: &str = "chat-archive.folder";
pub const STATUS_KEY: &str = "chat-archive.status";
pub const DEFAULT_FOLDER: &str = "Moss/Chats";

const DEFAULT_ZONE: &str = "America/Los_Angeles";
const DEFAULT_REGION: &str = "en-US";

/// Why the Notes writer could not write.
pub enum ArchiveFailure {
    /// Both the day's file names are held by files the person wrote.
    Conflict,
    Other,
}

/// The Notes module's `writeDailyChatArchive`, reached through the module installer.
#[async_trait]
pub trait ArchivePort: Send + Sync {
    /// Returns the writer's reply: `{"written":true,"path":..}` or `{"written":false,"reason":..}`.
    async fn write(
        &self,
        actor: Uuid,
        local_date: &str,
        folder: &str,
        sessions: Value,
    ) -> Result<Value, ArchiveFailure>;
}

/// The day as a count of days since 1970-01-01, because job parameters carry no text and
/// whole numbers stop at one million.
pub fn day_number(local_date: &str) -> Option<i64> {
    let day = NaiveDate::parse_from_str(local_date, "%Y-%m-%d").ok()?;
    Some(i64::from(day.num_days_from_ce() - EPOCH_DAYS_FROM_CE))
}

fn day_text(number: i64) -> Option<String> {
    let day = NaiveDate::from_num_days_from_ce_opt(
        i32::try_from(number)
            .ok()?
            .checked_add(EPOCH_DAYS_FROM_CE)?,
    )?;
    Some(day.format("%Y-%m-%d").to_string())
}

/// `num_days_from_ce` of 1970-01-01.
const EPOCH_DAYS_FROM_CE: i32 = 719_163;

/// An assistant body followed by its visual reply's plain fallback text, as the old archive did.
fn with_visual_text(body: String, visual: Option<&Value>) -> String {
    match visual
        .and_then(|v| v.get("fallbackText"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    {
        Some(fallback) => format!("{body}\n\n{fallback}"),
        None => body,
    }
}

/// What the owner's saved locale says, with the old app's defaults for anything missing or bad.
pub struct OwnerLocale {
    pub zone: String,
    pub region: String,
    pub twelve_hour: bool,
}

impl OwnerLocale {
    pub fn from_saved(saved: Option<&Value>) -> Self {
        let field = |name: &str| saved.and_then(|v| v.get(name)).and_then(Value::as_str);
        let zone = field("timezone")
            .filter(|z| z.len() <= 100 && crate::locale::parse_zone(z.trim()).is_some())
            .map_or(DEFAULT_ZONE, str::trim);
        let region = field("region")
            .map(str::trim)
            .filter(|r| !r.is_empty() && r.len() <= 35)
            .unwrap_or(DEFAULT_REGION);
        // The old default clock is 24 hour.
        Self {
            zone: zone.to_owned(),
            region: region.to_owned(),
            twelve_hour: field("dateFormat") == Some("12"),
        }
    }

    fn tz(&self) -> chrono_tz::Tz {
        crate::locale::parse_zone(&self.zone).unwrap_or(chrono_tz::America::Los_Angeles)
    }
}

/// The owner's local day for `now` when their archive setting is on, else `None`.
pub async fn local_day_if_enabled(
    db: &tokio_postgres::Client,
    owner: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<String>, tokio_postgres::Error> {
    let rows = db
        .query(
            "SELECT key, value_json FROM app.preferences WHERE owner_user_id=$1 AND key IN ($2,'locale')",
            &[&owner, &ENABLED_KEY],
        )
        .await?;
    let saved = |key: &str| {
        rows.iter()
            .find(|r| r.get::<_, String>(0) == key)
            .map(|r| r.get::<_, Value>(1))
    };
    if saved(ENABLED_KEY) != Some(Value::Bool(true)) {
        return Ok(None);
    }
    let locale = OwnerLocale::from_saved(saved("locale").as_ref());
    Ok(Some(
        now.with_timezone(&locale.tz())
            .date_naive()
            .format("%Y-%m-%d")
            .to_string(),
    ))
}

/// Queues one archive run for a saved reply. Each reply has its own key, so a later turn the same
/// day queues a run that rewrites the file.
pub async fn enqueue_archive_day(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    local_date: &str,
    reply: Uuid,
) -> Result<(), Error> {
    let day = day_number(local_date).ok_or(Error::InvalidPayload)?;
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            ARCHIVE_DAY,
            crate::payload_with(actor, ARCHIVE_DAY, json!({ "localDate": day })),
            Uuid::new_v5(&reply, b"archive-day"),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// One stored message, as the day's query returns it.
pub struct Row {
    pub thread: Uuid,
    pub title: String,
    pub thread_first: DateTime<Utc>,
    pub role: String,
    pub body: String,
    pub created: DateTime<Utc>,
}

/// Groups the owner's messages that fall on `local_date` by conversation, oldest conversation
/// first, with each session's time label in the owner's zone, region and clock.
pub fn build_sessions(rows: &[Row], local_date: &str, locale: &OwnerLocale) -> Vec<Value> {
    let tz = locale.tz();
    let mut order: Vec<(Uuid, String, String, Vec<Value>, String)> = Vec::new();
    for row in rows {
        if row
            .created
            .with_timezone(&tz)
            .date_naive()
            .format("%Y-%m-%d")
            .to_string()
            != local_date
        {
            continue;
        }
        let at = match order.iter().position(|s| s.0 == row.thread) {
            Some(i) => i,
            None => {
                let label = format_time(
                    &row.created.to_rfc3339_opts(SecondsFormat::Millis, true),
                    &locale.zone,
                    &locale.region,
                    locale.twelve_hour,
                );
                order.push((
                    row.thread,
                    row.title.clone(),
                    row.thread_first
                        .to_rfc3339_opts(SecondsFormat::Millis, true),
                    Vec::new(),
                    label,
                ));
                order.len() - 1
            }
        };
        order[at]
            .3
            .push(json!({ "role": row.role, "body": row.body }));
    }
    order.sort_by(|a, b| a.2.cmp(&b.2));
    order
        .into_iter()
        .map(|(thread, title, _, messages, label)| {
            json!({ "threadId": thread.to_string(), "title": title, "timeLabel": label, "messages": messages })
        })
        .collect()
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::ToDo => "To do",
        Status::Queued => "Queued",
        Status::OnHold => "On hold",
        Status::Working => "Working",
        Status::NeedsYou => "Needs you",
        Status::Ready => "Ready",
        Status::Merging => "Merging",
        Status::Done => "Done",
    }
}

/// Builds one deterministic daily-notes section per space from the backend's overview:
/// every task in that space whose `updated_at` or `done_at` falls on `local_date` in the owner's
/// timezone, with key, title, status, and ready summary when present. No model is called.
pub fn build_agent_space_sessions(
    overview: &Overview,
    local_date: &str,
    locale: &OwnerLocale,
) -> Vec<Value> {
    let tz = locale.tz();
    let on_day = |t: Option<std::time::SystemTime>| -> bool {
        t.map(|ts| {
            DateTime::<Utc>::from(ts)
                .with_timezone(&tz)
                .date_naive()
                .format("%Y-%m-%d")
                .to_string()
                == local_date
        })
        .unwrap_or(false)
    };

    let mut spaces: Vec<_> = overview.spaces.iter().collect();
    spaces.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.0.cmp(&b.id.0)));

    let mut out = Vec::new();
    for space in spaces {
        let mut tasks: Vec<_> = overview
            .tasks
            .iter()
            .filter(|t| t.space == space.id && (on_day(t.updated_at) || on_day(t.done_at)))
            .collect();
        if tasks.is_empty() {
            continue;
        }
        tasks.sort_by(|a, b| a.reference.cmp(&b.reference));
        let mut lines = Vec::with_capacity(tasks.len());
        for task in tasks {
            let title = redact_text(task.title.trim());
            let status = status_label(task.status);
            let summary = task
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(redact_text);
            match summary {
                Some(summary) => {
                    lines.push(format!(
                        "- **{}** — {} ({}): {}",
                        task.reference, title, status, summary
                    ));
                }
                None => {
                    lines.push(format!("- **{}** — {} ({})", task.reference, title, status));
                }
            }
        }
        out.push(json!({
            "threadId": format!("agent-space:{}", space.id.0),
            "title": redact_text(&space.name),
            "timeLabel": "Agents",
            "messages": [{
                "role": "assistant",
                "body": lines.join("\n"),
            }],
        }));
    }
    out
}

fn paused(reason: &str) -> Value {
    json!({ "state": "paused", "reason": reason })
}

fn failed(reason: &str) -> Value {
    json!({ "state": "failed", "reason": reason })
}

impl HostJobs {
    async fn save_status(&self, actor: Uuid, status: Value) -> Result<(), Error> {
        let cx = self.open_cx(actor).await?;
        cx.db()
            .execute(
                "INSERT INTO app.preferences(owner_user_id, key, value_json, updated_at)
                 VALUES (app.current_actor_user_id(), $1, $2, now())
                 ON CONFLICT (owner_user_id, key)
                 DO UPDATE SET value_json = EXCLUDED.value_json, revision = app.preferences.revision + 1, updated_at = now()",
                &[&STATUS_KEY, &status],
            )
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)
    }

    /// Writes the day's archive. A day with nothing saved, or a setting that is off, does nothing.
    pub(crate) async fn archive_day(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let local_date = params
            .get("localDate")
            .and_then(Value::as_i64)
            .and_then(day_text)
            .ok_or(Error::InvalidPayload)?;
        let port = self.archive.clone().ok_or(Error::Unavailable)?;

        let cx = self.open_cx(actor).await?;
        let prefs = cx
            .db()
            .query(
                "SELECT key, value_json FROM app.preferences WHERE owner_user_id=app.current_actor_user_id() AND key IN ($1,$2,'locale')",
                &[&ENABLED_KEY, &FOLDER_KEY],
            )
            .await
            .map_err(db)?;
        let saved = |key: &str| {
            prefs
                .iter()
                .find(|r| r.get::<_, String>(0) == key)
                .map(|r| r.get::<_, Value>(1))
        };
        if saved(ENABLED_KEY) != Some(Value::Bool(true)) {
            return cx.commit().await.map_err(db);
        }
        let folder = match saved(FOLDER_KEY) {
            Some(Value::String(f)) if !f.is_empty() => f,
            _ => DEFAULT_FOLDER.to_owned(),
        };
        let locale = OwnerLocale::from_saved(saved("locale").as_ref());

        // The old query widens the day by a day before and two after, then filters in the zone.
        let midnight = NaiveDate::parse_from_str(&local_date, "%Y-%m-%d")
            .map_err(|_| Error::InvalidPayload)?
            .and_hms_opt(0, 0, 0)
            .ok_or(Error::InvalidPayload)?
            .and_utc();
        let (from, to) = (
            midnight - chrono::Duration::hours(24),
            midnight + chrono::Duration::hours(48),
        );
        let found = cx
            .db()
            .query(
                "SELECT m.thread_id, t.title, min(m.created_at) OVER (PARTITION BY m.thread_id), m.role::text, m.body, m.created_at, m.tool_metadata->'visualReplyV1'
                   FROM app.chat_messages m
                   JOIN app.chat_threads t ON t.id = m.thread_id
                  WHERE m.owner_user_id = app.current_actor_user_id()
                    AND t.incognito = false AND t.surface NOT LIKE 'mtg-%' AND t.surface <> 'agent'
                    AND m.status = 'stored' AND m.role IN ('user','assistant')
                    AND NOT COALESCE(m.body = '' AND m.role = 'assistant'
                                     AND m.tool_metadata->'actionOutcomeOnly' = 'true'::jsonb
                                     AND m.tool_metadata->'actionOutcomeHidden' = 'true'::jsonb, false)
                    AND m.created_at >= $1 AND m.created_at <= $2
                  ORDER BY 3, m.created_at, CASE WHEN m.role = 'user' THEN 0 ELSE 1 END, m.id",
                &[&from, &to],
            )
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)?;
        let rows: Vec<Row> = found
            .iter()
            .map(|r| {
                let role: String = r.get(3);
                let body: String = r.get(4);
                let visual: Option<Value> = r.get(6);
                let body = if role == "assistant" {
                    with_visual_text(body, visual.as_ref())
                } else {
                    body
                };
                Row {
                    thread: r.get(0),
                    title: r.get(1),
                    thread_first: r.get(2),
                    role,
                    body,
                    created: r.get(5),
                }
            })
            .collect();
        let mut sessions = build_sessions(&rows, &local_date, &locale);
        if let Some(env) = crate::agents_keep::agents_env() {
            if let Some(backend) = env.backend.backend().await {
                if let Ok(overview) = backend.overview(&OwnerId(actor)).await {
                    sessions.extend(build_agent_space_sessions(&overview, &local_date, &locale));
                }
            }
        }
        if sessions.is_empty() {
            return Ok(());
        }

        // No transaction stays open across the Notes call.
        let status = match port
            .write(actor, &local_date, &folder, Value::Array(sessions))
            .await
        {
            Err(ArchiveFailure::Conflict) => Some(failed(
                "Today's note already exists and wasn't written by chat archiving.",
            )),
            Err(ArchiveFailure::Other) => Some(failed(
                "Something went wrong while saving today's chat archive.",
            )),
            Ok(reply) if reply["written"] == true => Some(Value::Null),
            Ok(reply) => match reply["reason"].as_str() {
                Some("no-notes-source") => Some(paused("No notes folder is connected.")),
                Some("bad-folder") => Some(failed("The transcript folder setting isn't valid.")),
                _ => None,
            },
        };
        match status {
            Some(status) => self.save_status(actor, status).await,
            None => Ok(()),
        }
    }
}

pub type Port = Arc<dyn ArchivePort>;

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn row(thread: u128, first: &str, role: &str, body: &str, created: &str) -> Row {
        Row {
            thread: Uuid::from_u128(thread),
            title: format!("T{thread}"),
            thread_first: at(first),
            role: role.into(),
            body: body.into(),
            created: at(created),
        }
    }

    fn us() -> OwnerLocale {
        OwnerLocale::from_saved(Some(
            &json!({"timezone": "America/New_York", "region": "en-US", "dateFormat": "12"}),
        ))
    }

    #[test]
    fn a_visual_reply_adds_its_fallback_text() {
        let visual = json!({"fallbackText": "A chart of sales"});
        assert_eq!(
            with_visual_text("Here".into(), Some(&visual)),
            "Here\n\nA chart of sales"
        );
        assert_eq!(
            with_visual_text("Here".into(), Some(&json!({"fallbackText": ""}))),
            "Here"
        );
        assert_eq!(with_visual_text("Here".into(), None), "Here");
    }

    #[test]
    fn day_numbers_round_trip() {
        assert_eq!(day_number("2026-12-07"), Some(20794));
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_text(20794).as_deref(), Some("2026-12-07"));
        assert_eq!(day_number("2026-13-07"), None);
        assert_eq!(day_text(-999_999_999_999), None);
    }

    #[test]
    fn a_missing_or_bad_locale_reads_as_the_old_default() {
        let l = OwnerLocale::from_saved(Some(
            &json!({"timezone": "Not/AZone", "region": " ", "dateFormat": "9"}),
        ));
        assert_eq!(
            (l.zone.as_str(), l.region.as_str(), l.twelve_hour),
            ("America/Los_Angeles", "en-US", false)
        );
        assert_eq!(OwnerLocale::from_saved(None).zone, "America/Los_Angeles");
    }

    #[test]
    fn sessions_keep_the_owners_local_day_and_order() {
        // 03:00 UTC on the 8th is 22:00 on the 7th in New York.
        let rows = [
            row(
                2,
                "2026-12-07T15:00:00Z",
                "user",
                "later chat",
                "2026-12-07T15:00:00Z",
            ),
            row(
                1,
                "2026-12-07T14:00:00Z",
                "user",
                "first",
                "2026-12-07T14:00:00Z",
            ),
            row(
                1,
                "2026-12-07T14:00:00Z",
                "assistant",
                "reply",
                "2026-12-08T03:00:00Z",
            ),
            row(
                1,
                "2026-12-07T14:00:00Z",
                "user",
                "next day",
                "2026-12-08T06:00:00Z",
            ),
        ];
        let sessions = build_sessions(&rows, "2026-12-07", &us());
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0]["threadId"], Uuid::from_u128(1).to_string());
        assert_eq!(sessions[0]["timeLabel"], "9:00 AM");
        assert_eq!(
            sessions[0]["messages"],
            json!([{"role":"user","body":"first"},{"role":"assistant","body":"reply"}])
        );
        assert_eq!(sessions[1]["timeLabel"], "10:00 AM");
        assert!(build_sessions(&rows, "2026-12-09", &us()).is_empty());
    }
}
