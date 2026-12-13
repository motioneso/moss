//! `notifications.digest.compose`: emails one owner the notifications they have not read since the
//! last digest.
//!
//! Ported from `runNotificationDigestCompose` in `packages/notifications/src/digest.ts`. The job
//! has no model call. It reads the owner's `notifications:digest` setting and their unread
//! notifications, sends one plain-text mail through the Connectors module's first active Google
//! account (else the first active mail account), and moves the saved watermark forward. The
//! payload carries the owner and the reason only.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::chat_jobs::db;
use crate::push_jobs::module_enabled;
use crate::HostJobs;

pub const DIGEST_COMPOSE: &str = "notifications.digest.compose";
pub const PREFERENCE_KEY: &str = "notifications:digest";
/// Importer-owned hold. Only a reconciled provider outcome or owner decision may remove it.
pub const IMPORT_HOLD_KEY: &str = "notifications:digest-import-hold";
/// A source receipt requires a usable saved watermark before future digests may send.
pub const IMPORT_RECEIPT_KEY: &str = "notifications:digest-import-receipt";
pub const REASONS: [&str; 1] = ["scheduled-digest"];

/// Rows read per run. A full batch moves the watermark to the last row read.
/// The daily 07:00 default, used when the saved time is missing or unreadable.
pub const DEFAULT_CRON: &str = "0 7 * * *";
pub const BATCH_SIZE: i64 = 50;

const DEFAULT_BASE_URL: &str = "http://localhost:3000";
const SUBJECT: &str = "Moss notification digest";

/// How a send ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    Sent,
    /// No active Google or mail account exists.
    NoSender,
    Failed,
}

/// Sends the digest through the first active Google account, else the first active mail account.
#[async_trait]
pub trait DigestPort: Send + Sync {
    async fn send(&self, actor: Uuid, to: &str, subject: &str, text: &str) -> Sent;
}

pub type Port = Arc<dyn DigestPort>;

/// The owner's saved digest setting, read the way the old app read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Preference {
    pub enabled: bool,
    /// Stored separately from the setting, so an ordinary preference save cannot clear it.
    pub import_hold: bool,
    pub weekly: bool,
    pub schedule: Map<String, Value>,
    pub last_sent_at: Option<DateTime<Utc>>,
    pub last_sent_id: Option<String>,
}

fn default_schedule() -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("targetTime".into(), json!("07:00"));
    map.insert("timezone".into(), json!("UTC"));
    map
}

impl Preference {
    pub fn from_saved(saved: Option<&Value>) -> Self {
        let object = saved.and_then(Value::as_object);
        let field = |name: &str| object.and_then(|o| o.get(name));
        Self {
            enabled: field("enabled") == Some(&Value::Bool(true)),
            import_hold: false,
            weekly: field("cadence").and_then(Value::as_str) == Some("weekly"),
            schedule: field("scheduleMetadata")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(default_schedule),
            last_sent_at: field("lastDigestSentAt")
                .and_then(Value::as_str)
                .and_then(|s| s.parse().ok()),
            last_sent_id: field("lastDigestSentId")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }

    pub(crate) fn to_saved(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "cadence": if self.weekly { "weekly" } else { "daily" },
            "scheduleMetadata": self.schedule,
            "lastDigestSentAt": self.last_sent_at.map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true)),
            "lastDigestSentId": self.last_sent_id,
        })
    }
}

/// One notification as the mail shows it.
#[derive(Debug, Clone)]
pub struct Item {
    pub title: String,
    pub body: Option<String>,
}

/// The text the old app sent: a heading, one bullet per notification with its body indented
/// under it, and a link to the digest settings.
pub fn render_text(base_url: &str, items: &[Item]) -> String {
    let base = base_url.strip_suffix('/').unwrap_or(base_url);
    let mut lines: Vec<String> = vec!["Moss notification digest".into(), String::new()];
    for item in items {
        lines.push(format!("- {}", item.title));
        if let Some(body) = item.body.as_deref().filter(|b| !b.is_empty()) {
            lines.push(format!("  {body}"));
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "Manage digest settings: {base}/settings?section=notifications"
    ));
    lines.join("\n")
}

pub fn subject() -> &'static str {
    SUBJECT
}

fn base_url() -> String {
    ["MOSS_PUBLIC_BASE_URL", "JARVIS_PUBLIC_BASE_URL"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned())
}

/// The five-field cron the old app built from the saved time. A missing or malformed time means
/// 07:00. Weekly digests use the saved day (0 or 7 Sunday, default Monday), written as a name
/// because the queue's cron reader counts days from Sunday = 1.
pub fn cron_for(weekly: bool, schedule: &Map<String, Value>) -> Result<String, Error> {
    let time = schedule
        .get("targetTime")
        .and_then(Value::as_str)
        .and_then(parse_time);
    let Some((hour, minute)) = time else {
        return Ok(DEFAULT_CRON.into());
    };
    if !weekly {
        return Ok(format!("{minute} {hour} * * *"));
    }
    const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    let day = match schedule.get("dayOfWeek") {
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|d| (0..=7).contains(d))
            .ok_or(Error::InvalidPayload)?,
        _ => 1,
    };
    Ok(format!("{minute} {hour} * * {}", DAYS[(day % 7) as usize]))
}

/// `H:MM` or `HH:MM`, hour 0-23, as the old pattern read it.
fn parse_time(raw: &str) -> Option<(u32, u32)> {
    let (h, m) = raw.trim().split_once(':')?;
    let digits =
        |s: &str, len: &[usize]| len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h, &[1, 2]) || !digits(m, &[2]) {
        return None;
    }
    let (hour, minute) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

/// The saved time zone in its proper spelling when the system knows it, else UTC. A lower-case
/// name is turned into the proper one here, because the schedule only accepts that spelling.
pub fn zone_for(schedule: &Map<String, Value>) -> String {
    schedule
        .get("timezone")
        .and_then(Value::as_str)
        .and_then(moss_zone::canonical)
        .unwrap_or("UTC")
        .to_owned()
}

fn schedule_id(owner: Uuid) -> Uuid {
    Uuid::new_v5(&owner, DIGEST_COMPOSE.as_bytes())
}

/// Saves or removes this owner's digest schedule to match their saved setting. Safe to repeat: a
/// schedule whose time and zone did not change keeps its saved next run.
pub async fn reconcile_schedule(
    queue: &Queue,
    owner: Uuid,
    preference: &Preference,
) -> Result<(), Error> {
    let actor = Actor::from_authenticated_session(owner, Uuid::new_v4());
    let id = schedule_id(owner);
    if !preference.enabled || preference.import_hold {
        queue.unschedule(actor, id).await?;
        return Ok(());
    }
    queue
        .ensure_schedule(
            actor,
            id,
            DIGEST_COMPOSE,
            crate::payload_with(
                owner,
                DIGEST_COMPOSE,
                json!({ "reason": "scheduled-digest" }),
            ),
            &cron_for(preference.weekly, &preference.schedule)?,
            &zone_for(&preference.schedule),
            Utc::now(),
        )
        .await
}

/// Queues one digest run now, for the proof and for a manual trigger. Each call has its own key.
pub async fn enqueue_digest(queue: &Queue, owner: Uuid) -> Result<(), Error> {
    queue
        .enqueue(
            Actor::from_authenticated_session(owner, Uuid::new_v4()),
            DIGEST_COMPOSE,
            crate::payload_with(
                owner,
                DIGEST_COMPOSE,
                json!({ "reason": "scheduled-digest" }),
            ),
            Uuid::new_v4(),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// What `app.preferences` holds for the owner, or the old app's default when nothing is saved.
pub async fn read_preference(
    cx: &safety_core::db::DataContext,
    owner: Uuid,
) -> Result<Preference, Error> {
    let row = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key=$2",
            &[&owner, &PREFERENCE_KEY],
        )
        .await
        .map_err(db)?;
    let mut preference = Preference::from_saved(row.map(|r| r.get::<_, Value>(0)).as_ref());
    let keys = if preference.last_sent_at.is_some() {
        vec![IMPORT_HOLD_KEY]
    } else {
        vec![IMPORT_HOLD_KEY, IMPORT_RECEIPT_KEY]
    };
    preference.import_hold = cx
        .db()
        .query_opt(
            "SELECT 1 FROM app.preferences WHERE owner_user_id=$1 AND key=ANY($2) LIMIT 1",
            &[&owner, &keys],
        )
        .await
        .map_err(db)?
        .is_some();
    Ok(preference)
}

struct Eligible {
    id: Uuid,
    module: Option<String>,
    title: String,
    body: Option<String>,
    visible_at: DateTime<Utc>,
}

/// The owner's unread notifications that became visible after the watermark, oldest first. A row
/// becomes visible when it is created, re-fired or released from quiet hours, whichever is last.
/// Row rules keep other people's notifications out.
async fn eligible(
    cx: &safety_core::db::DataContext,
    since: Option<DateTime<Utc>>,
    since_id: Option<Uuid>,
) -> Result<Vec<Eligible>, Error> {
    let rows = cx
        .db()
        .query(
            "SELECT id, module_id, title, body, visible_at FROM (
               SELECT n.id, n.module_id, n.title, n.body,
                      date_trunc('milliseconds', greatest(n.created_at, coalesce(n.updated_at, n.created_at), coalesce(n.deferred_until, n.created_at))) AS visible_at
                 FROM app.notifications n
                 LEFT JOIN app.notification_reads r ON r.notification_id = n.id AND r.user_id = app.current_actor_user_id()
                WHERE (n.deferred_until IS NULL OR now() >= n.deferred_until)
                  AND r.notification_id IS NULL
             ) v
              WHERE ($1::timestamptz IS NULL
                     OR visible_at > $1
                     OR ($2::uuid IS NOT NULL AND visible_at = $1 AND id > $2))
              ORDER BY visible_at ASC, id
              LIMIT $3",
            &[&since, &since_id, &BATCH_SIZE],
        )
        .await
        .map_err(db)?;
    Ok(rows
        .iter()
        .map(|r| Eligible {
            id: r.get(0),
            module: r.get(1),
            title: r.get(2),
            body: r.get(3),
            visible_at: r.get(4),
        })
        .collect())
}

impl HostJobs {
    async fn save_preference(&self, actor: Uuid, preference: &Preference) -> Result<(), Error> {
        let cx = self.open_cx(actor).await?;
        cx.db()
            .execute(
                "INSERT INTO app.preferences(owner_user_id, key, value_json, updated_at)
                 VALUES (app.current_actor_user_id(), $1, $2, now())
                 ON CONFLICT (owner_user_id, key)
                 DO UPDATE SET value_json = EXCLUDED.value_json, revision = app.preferences.revision + 1, updated_at = now()",
                &[&PREFERENCE_KEY, &preference.to_saved()],
            )
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)
    }

    /// Sends the digest when the setting is on and something new is waiting. Off, nothing new and
    /// no sender all end the run without a send and without moving the watermark, except that a
    /// full batch of rows the owner has turned off still moves it past them.
    pub(crate) async fn digest_compose(&self, actor: Uuid) -> Result<(), Error> {
        let port = self.digest.clone().ok_or(Error::Unavailable)?;
        let cx = self.open_cx(actor).await?;
        let preference = read_preference(&cx, actor).await?;
        if preference.import_hold {
            return Err(Error::Unavailable);
        }
        if !preference.enabled {
            return cx.commit().await.map_err(db);
        }
        // Taken before the query, so rows created while the mail sends stay after the watermark.
        let started = Utc::now().trunc_subsecs_to_millis();
        let since_id = preference
            .last_sent_id
            .as_deref()
            .and_then(|s| s.parse::<Uuid>().ok());
        let rows = eligible(&cx, preference.last_sent_at, since_id).await?;
        let truncated = rows.len() as i64 >= BATCH_SIZE;
        let watermark = rows
            .last()
            .filter(|_| truncated)
            .map(|r| (r.visible_at, r.id));
        let mut shown = Vec::new();
        for row in &rows {
            let Some(module) = row.module.as_deref() else {
                continue;
            };
            if module_enabled(&cx, actor, module).await? {
                shown.push(Item {
                    title: row.title.clone(),
                    body: row.body.clone(),
                });
            }
        }
        let to: Option<String> = if shown.is_empty() {
            None
        } else {
            let row = cx
                .db()
                .query_opt(
                    "SELECT email FROM app.users WHERE id = app.current_actor_user_id()",
                    &[],
                )
                .await
                .map_err(db)?;
            Some(
                row.map(|r| r.get::<_, String>(0))
                    .ok_or(Error::Unavailable)?,
            )
        };
        cx.commit().await.map_err(db)?;

        let advance = Preference {
            last_sent_at: Some(watermark.map_or(started, |(at, _)| at)),
            last_sent_id: watermark.map(|(_, id)| id.to_string()),
            ..preference
        };
        let Some(to) = to else {
            // A full batch may leave eligible rows behind, so the watermark stops at the last row read.
            if truncated {
                self.save_preference(actor, &advance).await?;
            }
            return Ok(());
        };
        // No transaction stays open across the send.
        let text = render_text(&base_url(), &shown);
        match port.send(actor, &to, SUBJECT, &text).await {
            Sent::Sent => self.save_preference(actor, &advance).await,
            Sent::NoSender | Sent::Failed => Ok(()),
        }
    }
}

trait TruncMillis {
    fn trunc_subsecs_to_millis(self) -> Self;
}

impl TruncMillis for DateTime<Utc> {
    fn trunc_subsecs_to_millis(self) -> Self {
        use chrono::SubsecRound;
        self.trunc_subsecs(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, body: Option<&str>) -> Item {
        Item {
            title: title.into(),
            body: body.map(str::to_owned),
        }
    }

    #[test]
    fn the_text_matches_the_old_digest() {
        let text = render_text(
            "https://moss.example/",
            &[
                item("Lunch", Some("12:30 at the cafe")),
                item("Call Sam", None),
                item("Empty body", Some("")),
            ],
        );
        assert_eq!(
            text,
            "Moss notification digest\n\n- Lunch\n  12:30 at the cafe\n- Call Sam\n- Empty body\n\nManage digest settings: https://moss.example/settings?section=notifications"
        );
        assert_eq!(subject(), "Moss notification digest");
    }

    #[test]
    fn only_one_trailing_slash_is_dropped_from_the_link() {
        assert!(render_text("http://localhost:3000//", &[])
            .ends_with("http://localhost:3000//settings?section=notifications"));
    }

    #[test]
    fn a_missing_setting_reads_as_off_and_daily() {
        let p = Preference::from_saved(None);
        assert!(!p.enabled && !p.weekly && p.last_sent_at.is_none());
        assert_eq!(p.schedule, default_schedule());
        let p = Preference::from_saved(Some(
            &json!({"enabled": "yes", "cadence": "monthly", "scheduleMetadata": 4, "lastDigestSentAt": "nonsense"}),
        ));
        assert!(!p.enabled && !p.weekly && p.last_sent_at.is_none());
        assert_eq!(p.schedule, default_schedule());
    }

    #[test]
    fn a_saved_setting_round_trips_in_the_old_shape() {
        let saved = json!({"enabled": true, "cadence": "weekly", "scheduleMetadata": {"targetTime": "06:15", "dayOfWeek": 3}, "lastDigestSentAt": "2026-12-07T01:02:03.456Z", "lastDigestSentId": "abc"});
        let p = Preference::from_saved(Some(&saved));
        assert!(p.enabled && p.weekly);
        assert_eq!(p.to_saved(), saved);
    }

    #[test]
    fn the_schedule_follows_the_saved_time_and_cadence() {
        let meta = |v: Value| v.as_object().unwrap().clone();
        assert_eq!(cron_for(false, &default_schedule()).unwrap(), "0 7 * * *");
        assert_eq!(
            cron_for(false, &meta(json!({"targetTime": "6:05"}))).unwrap(),
            "5 6 * * *"
        );
        assert_eq!(
            cron_for(false, &meta(json!({"targetTime": "24:00"}))).unwrap(),
            "0 7 * * *"
        );
        assert_eq!(
            cron_for(false, &meta(json!({"targetTime": 7}))).unwrap(),
            "0 7 * * *"
        );
        assert_eq!(
            cron_for(true, &meta(json!({"targetTime": "08:30"}))).unwrap(),
            "30 8 * * MON"
        );
        assert_eq!(
            cron_for(true, &meta(json!({"targetTime": "08:30", "dayOfWeek": 0}))).unwrap(),
            "30 8 * * SUN"
        );
        assert_eq!(
            cron_for(true, &meta(json!({"targetTime": "08:30", "dayOfWeek": 7}))).unwrap(),
            "30 8 * * SUN"
        );
        assert_eq!(
            cron_for(true, &meta(json!({"targetTime": "08:30", "dayOfWeek": 6}))).unwrap(),
            "30 8 * * SAT"
        );
        assert!(cron_for(true, &meta(json!({"targetTime": "08:30", "dayOfWeek": 9}))).is_err());
        assert_eq!(cron_for(true, &meta(json!({}))).unwrap(), "0 7 * * *");
    }

    #[test]
    fn weekly_days_land_on_the_day_the_old_app_meant() {
        // 2026-12-07 is a Monday. Day 1 is Monday and day 0 is Sunday, as in the old cron.
        let after: DateTime<Utc> = "2026-12-07T12:00:00Z".parse().unwrap();
        let next = |day: i64| {
            let meta = json!({"targetTime": "07:00", "dayOfWeek": day})
                .as_object()
                .unwrap()
                .clone();
            moss_platform_jobs::next_occurrence(&cron_for(true, &meta).unwrap(), "UTC", after)
                .unwrap()
                .format("%Y-%m-%d")
                .to_string()
        };
        assert_eq!(next(1), "2026-12-14");
        assert_eq!(next(2), "2026-12-08");
        assert_eq!(next(0), "2026-12-13");
        assert_eq!(next(6), "2026-12-12");
    }

    #[test]
    fn a_bad_zone_falls_back_to_utc() {
        let meta = |v: Value| v.as_object().unwrap().clone();
        assert_eq!(
            zone_for(&meta(json!({"timezone": "America/New_York"}))),
            "America/New_York"
        );
        assert_eq!(zone_for(&meta(json!({"timezone": "Not/AZone"}))), "UTC");
        assert_eq!(
            zone_for(&meta(json!({"timezone": "america/new_york"}))),
            "America/New_York"
        );
        assert_eq!(zone_for(&meta(json!({"timezone": "  "}))), "UTC");
        assert_eq!(zone_for(&meta(json!({}))), "UTC");
    }

    #[test]
    fn the_run_saves_its_time_with_milliseconds() {
        let at: DateTime<Utc> = "2026-12-07T01:02:03.456789Z".parse().unwrap();
        assert_eq!(
            at.trunc_subsecs_to_millis()
                .to_rfc3339_opts(SecondsFormat::Millis, true),
            "2026-12-07T01:02:03.456Z"
        );
    }
}
