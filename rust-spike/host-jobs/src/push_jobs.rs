//! `notifications.push.deliver` and `notifications.push.summary`: send one saved notification
//! (or one "while you were away" summary) to the owner's devices. Database work finishes
//! before any network call, and a lease row stops two workers sending the same payload.

use access_context::AccessContext;
use chrono::{DateTime, TimeZone, Utc};
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use safety_core::db::DataContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::sender::{send, Outcome};
use crate::HostJobs;

#[path = "../../module-host/src/quiet_hours.rs"]
#[allow(dead_code)]
mod quiet_hours;

pub const PUSH_DELIVER: &str = "notifications.push.deliver";
pub const PUSH_SUMMARY: &str = "notifications.push.summary";

const TITLE_MAX: usize = 60;
const BODY_MAX: usize = 120;
const FAILURES_TO_DISABLE: i32 = 5;

fn db(_: impl std::any::Any) -> Error {
    Error::Database
}

/// One notification as the push worker needs it.
pub(crate) struct Notice {
    pub id: Uuid,
    pub title: String,
    pub body: Option<String>,
    pub href: Option<String>,
    pub module_id: Option<String>,
    pub urgency: String,
    pub metadata: Value,
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A link that could leave the app is dropped, not sent.
fn app_path(href: Option<&str>) -> Option<&str> {
    href.filter(|h| {
        h.starts_with('/') && !h.starts_with("//") && !h.contains('\\') && !h.contains(['\r', '\n'])
    })
}

fn payload_json(id: &str, title: &str, body: &str, href: Option<&str>) -> Vec<u8> {
    json!({"id": id, "title": truncate(title, TITLE_MAX), "body": truncate(body.split('\n').next().unwrap_or(""), BODY_MAX), "href": app_path(href)})
        .to_string()
        .into_bytes()
}

pub(crate) fn push_now(sensitivity: &str, urgency: &str) -> bool {
    match urgency {
        "urgent" => true,
        _ if sensitivity == "quiet" => false,
        _ if sensitivity == "balanced" => urgency != "low",
        _ => true,
    }
}

pub(crate) fn release_parts(at: DateTime<Utc>) -> Value {
    let secs = at.timestamp();
    json!({"releaseDay": secs.div_euclid(86400), "releaseSecond": secs.rem_euclid(86400)})
}

fn release_from(params: &Value) -> Option<DateTime<Utc>> {
    let day = params.get("releaseDay")?.as_i64()?;
    let sec = params.get("releaseSecond")?.as_i64()?;
    Utc.timestamp_opt(day * 86400 + sec, 0).single()
}

/// Queues one push for a saved notification, now or at its quiet-hours release.
pub async fn enqueue_deliver(
    queue: &Queue,
    actor: Uuid,
    notification: Uuid,
    at: Option<DateTime<Utc>>,
) -> Result<(), Error> {
    let key = Uuid::new_v5(
        &notification,
        at.map(|t| t.to_rfc3339()).unwrap_or_default().as_bytes(),
    );
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            PUSH_DELIVER,
            crate::payload_with(actor, PUSH_DELIVER, json!({"notificationId": notification})),
            key,
            at.unwrap_or_else(Utc::now),
        )
        .await
        .map(|_| ())
}

/// Queues the summary push for everything deferred to `release`.
pub async fn enqueue_summary(
    queue: &Queue,
    actor: Uuid,
    release: DateTime<Utc>,
) -> Result<(), Error> {
    let key = Uuid::new_v5(
        &actor,
        format!("summary:{}", release.timestamp()).as_bytes(),
    );
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            PUSH_SUMMARY,
            crate::payload_with(actor, PUSH_SUMMARY, release_parts(release)),
            key,
            release,
        )
        .await
        .map(|_| ())
}

/// The release time when `urgency` is quiet-hours deferrable and the window is open now.
pub(crate) async fn quiet_release(
    cx: &DataContext,
    actor: Uuid,
    urgency: &str,
) -> Result<Option<DateTime<Utc>>, Error> {
    if urgency == "urgent" {
        return Ok(None);
    }
    let Some(w) = quiet_hours::window(cx, actor).await.map_err(db)? else {
        return Ok(None);
    };
    let row = cx
        .db()
        .query_one(
            "WITH win AS (SELECT $1::text AS zone, $2::text::time AS s, $3::text::time AS e),
             here AS (SELECT date_trunc('minute', now() AT TIME ZONE zone) AS l, s, e FROM win)
             SELECT CASE WHEN s = e THEN NULL
                    WHEN CASE WHEN s >= e THEN l::time >= s OR l::time < e ELSE l::time >= s AND l::time < e END
                    THEN ((l::date + CASE WHEN e <= l::time THEN 1 ELSE 0 END) + e) AT TIME ZONE (SELECT zone FROM win) END
               FROM here",
            &[&w.zone, &w.start, &w.end],
        )
        .await
        .map_err(db)?;
    Ok(row.get::<_, Option<DateTime<Utc>>>(0))
}

pub(crate) async fn sensitivity_of(cx: &DataContext, actor: Uuid) -> Result<String, Error> {
    let row = cx
        .db()
        .query_opt("SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key='notifications:sensitivity'", &[&actor])
        .await
        .map_err(db)?;
    Ok(row
        .and_then(|r| {
            r.get::<_, Value>(0)
                .get("sensitivity")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|s| matches!(s.as_str(), "quiet" | "balanced" | "proactive"))
        .unwrap_or_else(|| "balanced".into()))
}

pub(crate) async fn module_enabled(
    cx: &DataContext,
    actor: Uuid,
    module: &str,
) -> Result<bool, Error> {
    let row = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key=$2",
            &[&actor, &format!("notifications:{module}")],
        )
        .await
        .map_err(db)?;
    Ok(!row.is_some_and(|r| r.get::<_, Value>(0)["enabled"] == false))
}

/// Chat owns whether its reminder or check-in is still worth a push.
async fn still_wanted(cx: &DataContext, actor: Uuid, n: &Notice) -> Result<bool, Error> {
    if n.module_id.as_deref() != Some("chat") {
        return Ok(true);
    }
    let id = |name: &str| {
        n.metadata
            .get(name)
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok())
    };
    match n.metadata.get("kind").and_then(Value::as_str) {
        Some("chat_heartbeat") => match id("messageId") {
            Some(message) => Ok(crate::chat_jobs::heartbeat_remaining(cx, actor, message)
                .await?
                .is_some()),
            None => Ok(false),
        },
        Some("chat_reminder") => match (id("reminderId"), id("messageId")) {
            (Some(reminder), Some(message)) => {
                Ok(
                    crate::chat_jobs::reminder_result(cx, actor, reminder, Some(message))
                        .await?
                        .is_some_and(|r| r.message == message),
                )
            }
            _ => Ok(false),
        },
        Some("chat_email_alert") => match id("messageId") {
            Some(message) => {
                let row = cx
                    .db()
                    .query_opt(
                        "SELECT 1 FROM app.chat_messages
                          WHERE id = $1 AND owner_user_id = $2
                            AND role = 'assistant' AND status = 'stored'",
                        &[&message, &actor],
                    )
                    .await
                    .map_err(db)?;
                Ok(row.is_some())
            }
            None => Ok(false),
        },
        _ => Ok(true),
    }
}

/// True when the owner saved a quiet-hours allowance for the reminder this notification announces.
async fn reminder_allowed_in_quiet_hours(
    cx: &DataContext,
    notification: Uuid,
) -> Result<bool, Error> {
    let row = cx
        .db()
        .query_opt(
            "SELECT 1 FROM app.notifications n
               JOIN app.chat_reminder_quiet_allowances a ON a.reminder_id::text = n.metadata->>'reminderId'
              WHERE n.id=$1 AND n.module_id='chat' AND n.metadata->>'kind'='chat_reminder' AND n.event_key = n.metadata->>'messageId'",
            &[&notification],
        )
        .await
        .map_err(db)?;
    Ok(row.is_some())
}

enum Verdict {
    Send,
    Skip,
    /// Inside quiet hours until this time.
    Wait(DateTime<Utc>),
}

async fn verdict(cx: &DataContext, actor: Uuid, n: &Notice) -> Result<Verdict, Error> {
    if let Some(module) = &n.module_id {
        if !module_enabled(cx, actor, module).await? {
            return Ok(Verdict::Skip);
        }
    }
    if !still_wanted(cx, actor, n).await? {
        return Ok(Verdict::Skip);
    }
    if !push_now(&sensitivity_of(cx, actor).await?, &n.urgency) {
        return Ok(Verdict::Skip);
    }
    if reminder_allowed_in_quiet_hours(cx, n.id).await? {
        return Ok(Verdict::Send);
    }
    Ok(match quiet_release(cx, actor, &n.urgency).await? {
        Some(at) => Verdict::Wait(at),
        None => Verdict::Send,
    })
}

struct Device {
    id: Uuid,
    sealed: Value,
    last_key: Option<String>,
}

struct Prepared {
    token: Uuid,
    key: String,
    public_key: String,
    sealed_key: Value,
    devices: Vec<Device>,
}

/// Takes the lease, reads the devices and the signing key. `None` means there is nothing to send.
async fn prepare(
    cx: &DataContext,
    actor: Uuid,
    key: &str,
) -> Result<Result<Prepared, Busy>, Error> {
    let token = Uuid::new_v4();
    let claimed = cx
        .db()
        .query_opt(
            "INSERT INTO app.push_delivery_claims(owner_user_id,delivery_key,token,expires_at) VALUES($1,$2,$3,now()+interval '1 minute')
             ON CONFLICT (owner_user_id,delivery_key) DO UPDATE SET token=excluded.token, expires_at=excluded.expires_at
             WHERE app.push_delivery_claims.expires_at <= now() RETURNING token",
            &[&actor, &key, &token],
        )
        .await
        .map_err(db)?;
    if claimed.is_none() {
        return Ok(Err(Busy::InFlight));
    }
    let rows = cx
        .db()
        .query(
            "SELECT id, credentials_ciphertext, last_delivered_key FROM app.push_subscriptions WHERE owner_user_id=$1 AND disabled_at IS NULL ORDER BY created_at, id",
            &[&actor],
        )
        .await
        .map_err(db)?;
    let signing = cx
        .db()
        .query_opt("SELECT public_key, private_key_ciphertext FROM app.push_signing_key WHERE id='default'", &[])
        .await
        .map_err(db)?;
    let (Some(signing), false) = (signing, rows.is_empty()) else {
        release(cx, actor, key, token).await?;
        return Ok(Err(Busy::Nothing));
    };
    Ok(Ok(Prepared {
        token,
        key: key.to_string(),
        public_key: signing.get(0),
        sealed_key: signing.get(1),
        devices: rows
            .iter()
            .map(|r| Device {
                id: r.get(0),
                sealed: r.get(1),
                last_key: r.get(2),
            })
            .collect(),
    }))
}

enum Busy {
    Nothing,
    InFlight,
}

async fn release(cx: &DataContext, actor: Uuid, key: &str, token: Uuid) -> Result<bool, Error> {
    let n = cx
        .db()
        .execute("DELETE FROM app.push_delivery_claims WHERE owner_user_id=$1 AND delivery_key=$2 AND token=$3", &[&actor, &key, &token])
        .await
        .map_err(db)?;
    Ok(n == 1)
}

impl HostJobs {
    pub(crate) async fn open_cx(&self, actor: Uuid) -> Result<DataContext, Error> {
        DataContext::open(&self.db, &AccessContext::new(actor, Uuid::new_v4()))
            .await
            .map_err(db)
    }

    async fn send_all(
        &self,
        prepared: &Prepared,
        per_device: &impl Fn(Option<&str>) -> Option<Vec<u8>>,
    ) -> Result<Vec<(Uuid, Option<Outcome>)>, Error> {
        let ai_env = self.ai_env.as_ref().ok_or(Error::Unavailable)?;
        let mut results = Vec::new();
        for d in &prepared.devices {
            let Some(message) = per_device(d.last_key.as_deref()) else {
                results.push((d.id, None));
                continue;
            };
            let out = send(
                ai_env,
                &prepared.public_key,
                &prepared.sealed_key,
                std::slice::from_ref(&d.sealed),
                &message,
            )
            .await
            .map_err(|_| Error::Unavailable)?;
            results.push((d.id, out.first().copied()));
        }
        Ok(results)
    }

    /// Sends `per_device(last_key)` to each active device, then records what happened.
    async fn push(
        &self,
        actor: Uuid,
        prepared: Prepared,
        per_device: impl Fn(Option<&str>) -> Option<Vec<u8>>,
    ) -> Result<(), Error> {
        let results = match self.send_all(&prepared, &per_device).await {
            Ok(results) => results,
            Err(e) => {
                // Free the lease so the retry is not told this send is still in flight.
                if let Ok(cx) = self.open_cx(actor).await {
                    let _ = release(&cx, actor, &prepared.key, prepared.token).await;
                    let _ = cx.commit().await;
                }
                return Err(e);
            }
        };
        let cx = self.open_cx(actor).await?;
        if !release(&cx, actor, &prepared.key, prepared.token).await? {
            // Another worker owns this send, so nothing is recorded here.
            return Err(Error::Unavailable);
        }
        let mut temporary = 0;
        for (id, outcome) in &results {
            match outcome {
                Some(Outcome::Delivered) => {
                    cx.db()
                        .execute("UPDATE app.push_subscriptions SET failure_count=0, last_used_at=now(), last_delivered_key=$2 WHERE id=$1 AND owner_user_id=$3", &[id, &prepared.key, &actor])
                        .await
                        .map_err(db)?;
                }
                Some(Outcome::Gone) => {
                    cx.db()
                        .execute(
                            "DELETE FROM app.push_subscriptions WHERE id=$1 AND owner_user_id=$2",
                            &[id, &actor],
                        )
                        .await
                        .map_err(db)?;
                }
                Some(Outcome::Permanent) | Some(Outcome::Unreadable) => {
                    cx.db()
                        .execute(
                            "UPDATE app.push_subscriptions SET failure_count=failure_count+1, disabled_at=CASE WHEN failure_count+1 >= $3 THEN now() ELSE disabled_at END WHERE id=$1 AND owner_user_id=$2",
                            &[id, &actor, &FAILURES_TO_DISABLE],
                        )
                        .await
                        .map_err(db)?;
                }
                Some(Outcome::Temporary) => temporary += 1,
                None => {}
            }
        }
        cx.commit().await.map_err(db)?;
        if temporary > 0 {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    pub(crate) async fn push_deliver(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let id: Uuid = params
            .get("notificationId")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .ok_or(Error::InvalidPayload)?;
        let cx = self.open_cx(actor).await?;
        let row = cx
            .db()
            .query_opt("SELECT id,title,body,href,module_id,urgency,metadata FROM app.notifications WHERE id=$1", &[&id])
            .await
            .map_err(db)?;
        let Some(row) = row else { return Ok(()) };
        let n = Notice {
            id: row.get(0),
            title: row.get(1),
            body: row.get(2),
            href: row.get(3),
            module_id: row.get(4),
            urgency: row.get(5),
            metadata: row.get(6),
        };
        match verdict(&cx, actor, &n).await? {
            Verdict::Skip => return Ok(()),
            Verdict::Wait(at) => {
                cx.commit().await.map_err(db)?;
                let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
                return enqueue_deliver(queue, actor, n.id, Some(at)).await;
            }
            Verdict::Send => {}
        }
        let key = n.id.to_string();
        let prepared = match prepare(&cx, actor, &key).await? {
            Ok(p) => p,
            Err(Busy::Nothing) => return cx.commit().await.map_err(db),
            Err(Busy::InFlight) => {
                cx.commit().await.map_err(db)?;
                return Err(Error::Unavailable);
            }
        };
        cx.commit().await.map_err(db)?;
        let message = payload_json(
            &key,
            &n.title,
            n.body.as_deref().unwrap_or(""),
            n.href.as_deref(),
        );
        self.push(actor, prepared, |last| {
            (last != Some(key.as_str())).then(|| message.clone())
        })
        .await
    }

    pub(crate) async fn push_summary(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let release_at = release_from(params).ok_or(Error::InvalidPayload)?;
        let cx = self.open_cx(actor).await?;
        let rows = cx
            .db()
            .query(
                "SELECT n.id,n.title,n.body,n.href,n.module_id,n.urgency,n.metadata FROM app.notifications n
                 WHERE date_trunc('second', n.deferred_until) = $1
                   AND NOT EXISTS (SELECT 1 FROM app.notification_reads r WHERE r.notification_id=n.id AND r.user_id=$2)
                 ORDER BY n.id",
                &[&release_at, &actor],
            )
            .await
            .map_err(db)?;
        let mut ids: Vec<String> = Vec::new();
        let mut waiting: Option<DateTime<Utc>> = None;
        for r in &rows {
            let n = Notice {
                id: r.get(0),
                title: r.get(1),
                body: r.get(2),
                href: r.get(3),
                module_id: r.get(4),
                urgency: r.get(5),
                metadata: r.get(6),
            };
            match verdict(&cx, actor, &n).await? {
                Verdict::Send => ids.push(n.id.to_string()),
                Verdict::Skip => {}
                Verdict::Wait(at) => {
                    cx.db()
                        .execute(
                            "UPDATE app.notifications SET deferred_until=$2 WHERE id=$1",
                            &[&n.id, &at],
                        )
                        .await
                        .map_err(db)?;
                    waiting = Some(at);
                }
            }
        }
        let key = format!("summary:{}", release_at.format("%Y-%m-%dT%H:%M:%S%.3fZ"));
        let prepared = if ids.is_empty() {
            None
        } else {
            match prepare(&cx, actor, &key).await? {
                Ok(p) => Some(p),
                Err(Busy::Nothing) => None,
                Err(Busy::InFlight) => {
                    cx.commit().await.map_err(db)?;
                    return Err(Error::Unavailable);
                }
            }
        };
        cx.commit().await.map_err(db)?;
        if let Some(at) = waiting {
            let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
            enqueue_summary(queue, actor, at).await?;
        }
        let Some(prepared) = prepared else {
            return Ok(());
        };
        let ids = &ids;
        let key_for_body = key.clone();
        self.push(actor, prepared, move |last| {
            let count = ids.iter().filter(|i| Some(i.as_str()) != last).count();
            (last != Some(key_for_body.as_str()) && count > 0).then(|| {
                payload_json(
                    &key_for_body,
                    "Moss",
                    &format!(
                        "{count} notification{} while you were away",
                        if count == 1 { "" } else { "s" }
                    ),
                    Some("/notifications"),
                )
            })
        })
        .await
    }
}
