//! `chat.notify-reminder` and `chat.heartbeat-notify`: turn a delivered reminder or a published
//! check-in into a notification, then queue its push. Both re-read the stored message through
//! the owner's data context, so a job that outlives its message does nothing.

use chrono::{DateTime, Utc};
use moss_platform_contracts::Error;
use safety_core::db::DataContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::push_jobs::{self, enqueue_deliver, enqueue_summary};
use crate::HostJobs;

pub const NOTIFY_REMINDER: &str = "chat.notify-reminder";
pub const HEARTBEAT_NOTIFY: &str = "chat.heartbeat-notify";
pub const EMAIL_NOTIFY: &str = "chat.email-notify";

/// Queues the reminder notification for a delivered reminder message.
pub async fn enqueue_notify_reminder(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    reminder: Uuid,
    version: i64,
    message: Uuid,
) -> Result<(), Error> {
    queue
        .enqueue(
            moss_platform_contracts::Actor::from_authenticated_session(actor, Uuid::new_v4()),
            NOTIFY_REMINDER,
            crate::payload_with(
                actor,
                NOTIFY_REMINDER,
                json!({"resourceId": reminder, "version": version, "idempotencyKey": message}),
            ),
            message,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// Queues the check-in notification for a published heartbeat message.
pub async fn enqueue_heartbeat_notify(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    occurrence: Uuid,
    message: Uuid,
) -> Result<(), Error> {
    queue
        .enqueue(
            moss_platform_contracts::Actor::from_authenticated_session(actor, Uuid::new_v4()),
            HEARTBEAT_NOTIFY,
            crate::payload_with(
                actor,
                HEARTBEAT_NOTIFY,
                json!({"resourceId": occurrence, "version": 0, "idempotencyKey": message}),
            ),
            message,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// Queues the phone & desktop chat notification for a Main-chat important-email message.
/// Carries only the message UUID (no email content).
pub async fn enqueue_email_notify(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    message: Uuid,
) -> Result<(), Error> {
    queue
        .enqueue(
            moss_platform_contracts::Actor::from_authenticated_session(actor, Uuid::new_v4()),
            EMAIL_NOTIFY,
            crate::payload_with(actor, EMAIL_NOTIFY, json!({"messageId": message})),
            message,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

pub(crate) fn db(_: impl std::any::Any) -> Error {
    Error::Database
}

fn message_href(message: Uuid) -> String {
    format!("/chat/messages/{message}")
}

/// The delivered message a reminder notification is about.
pub(crate) struct ReminderResult {
    pub owner: Uuid,
    pub version: i32,
    pub message: Uuid,
    pub body: String,
}

/// Reads the delivered reminder message, from a repeat run or from a one-off reminder.
pub(crate) async fn reminder_result(
    cx: &DataContext,
    actor: Uuid,
    reminder: Uuid,
    message: Option<Uuid>,
) -> Result<Option<ReminderResult>, Error> {
    if let Some(message) = message {
        let row = cx
            .db()
            .query_opt(
                "SELECT run.owner_user_id, run.version, msg.id, msg.body
                   FROM app.chat_reminder_runs run
                   JOIN app.chat_reminders reminder ON reminder.id = run.reminder_id
                   JOIN app.chat_messages msg ON msg.id = run.message_id AND msg.owner_user_id = run.owner_user_id
                   JOIN app.chat_threads thread ON thread.id = msg.thread_id
                  WHERE run.reminder_id = $1 AND run.message_id = $2
                    AND run.outcome IN ('delivered', 'failed', 'refused')
                    AND run.context_state <> 'dismissed'
                    AND run.owner_user_id = $3 AND reminder.owner_user_id = $3 AND thread.owner_user_id = $3
                    AND thread.surface = 'drawer' AND thread.incognito = false
                    AND reminder.state IN ('queued', 'delivered')
                    AND msg.role = 'assistant' AND msg.status = 'stored'",
                &[&reminder, &message, &actor],
            )
            .await
            .map_err(db)?;
        if let Some(r) = row {
            return Ok(Some(ReminderResult {
                owner: r.get(0),
                version: r.get(1),
                message: r.get(2),
                body: r.get(3),
            }));
        }
    }
    let row = cx
        .db()
        .query_opt(
            "SELECT reminder.owner_user_id, reminder.version, msg.id, msg.body
               FROM app.chat_reminders reminder
               JOIN app.chat_messages msg ON msg.id = reminder.reserved_message_id
                AND msg.thread_id = reminder.thread_id AND msg.owner_user_id = reminder.owner_user_id
              WHERE reminder.id = $1 AND reminder.owner_user_id = $2 AND reminder.state = 'delivered'
                AND reminder.repeat_kind IS NULL AND reminder.context_state <> 'dismissed'
                AND msg.role = 'assistant' AND msg.status = 'stored'",
            &[&reminder, &actor],
        )
        .await
        .map_err(db)?;
    Ok(row.map(|r| ReminderResult {
        owner: r.get(0),
        version: r.get(1),
        message: r.get(2),
        body: r.get(3),
    }))
}

/// The check-in items that still deserve a push.
pub(crate) struct Remaining {
    pub titles: Vec<String>,
}

impl Remaining {
    pub fn push_body(&self) -> String {
        let shown = self
            .titles
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        match self.titles.len() {
            n if n > 3 => format!("{shown} and {} more", n - 3),
            _ => shown,
        }
    }
}

fn expired(at: Option<&str>, now: DateTime<Utc>) -> bool {
    let Some(at) = at.filter(|a| a.contains('T')) else {
        return false;
    };
    DateTime::parse_from_rfc3339(at).is_ok_and(|t| t.with_timezone(&Utc) < now)
}

/// The published items that still deserve a push: the owner has check-ins on, the message still
/// exists, and each kept item is neither muted nor past its time.
pub(crate) async fn heartbeat_remaining(
    cx: &DataContext,
    actor: Uuid,
    message: Uuid,
) -> Result<Option<(Uuid, Remaining)>, Error> {
    let settings = cx
        .db()
        .query_opt(
            "SELECT enabled FROM app.heartbeat_settings WHERE owner_user_id=$1",
            &[&actor],
        )
        .await
        .map_err(db)?;
    if settings.is_some_and(|r| !r.get::<_, bool>(0)) {
        return Ok(None);
    }
    let row = cx
        .db()
        .query_opt(
            "SELECT model_metadata FROM app.chat_messages WHERE id=$1 AND owner_user_id=$2",
            &[&message, &actor],
        )
        .await
        .map_err(db)?;
    let Some(metadata) = row.map(|r| r.get::<_, Option<Value>>(0).unwrap_or(Value::Null)) else {
        return Ok(None);
    };
    let origin = &metadata["origin"];
    let Some(occurrence) = origin["occurrenceId"]
        .as_str()
        .and_then(|s| s.parse::<Uuid>().ok())
        .filter(|_| origin["kind"] == "heartbeat")
    else {
        return Ok(None);
    };
    let findings = cx
        .db()
        .query("SELECT id::text, entity_key FROM app.heartbeat_findings WHERE owner_user_id=$1 AND occurrence_id=$2", &[&actor, &occurrence])
        .await
        .map_err(db)?;
    let entity = |finding: &str| {
        findings
            .iter()
            .find(|f| f.get::<_, String>(0) == finding)
            .map(|f| f.get::<_, String>(1))
    };
    let mutes = cx
        .db()
        .query("SELECT scope, source, entity_key, topic FROM app.heartbeat_mutes WHERE owner_user_id=$1", &[&actor])
        .await
        .map_err(db)?;
    let now = Utc::now();
    let mut titles = Vec::new();
    for item in origin["items"].as_array().into_iter().flatten() {
        let title = item["title"].as_str().unwrap_or("");
        let finding = item["findingId"].as_str().unwrap_or("");
        let key = entity(finding).unwrap_or_else(|| finding.to_string());
        let muted = mutes.iter().any(|m| {
            let (scope, source, entity_key, topic): (
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            ) = (m.get(0), m.get(1), m.get(2), m.get(3));
            if scope == "item" {
                source.as_deref() == item["source"].as_str()
                    && entity_key.as_deref() == Some(key.as_str())
            } else {
                topic.as_deref().is_some_and(|t| {
                    !t.trim().is_empty() && title.to_lowercase().contains(&t.to_lowercase())
                })
            }
        });
        if !expired(item["at"].as_str(), now) && !muted {
            titles.push(title.to_string());
        }
    }
    Ok((!titles.is_empty()).then_some((occurrence, Remaining { titles })))
}

pub(crate) struct NewNotice<'a> {
    /// The module the notification belongs to, which also decides whether its owner muted it.
    pub module: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub event_key: String,
    pub href: Option<String>,
    pub metadata: Value,
    /// The owner allowed this notification during quiet hours.
    pub quiet_ok: bool,
}

/// A notification already saved for an event, with what its push needs.
struct Saved {
    id: Uuid,
    deferred: Option<DateTime<Utc>>,
    push: bool,
}

async fn saved_notice(
    cx: &DataContext,
    actor: Uuid,
    event_key: &str,
) -> Result<Option<Saved>, Error> {
    let row = cx
        .db()
        .query_opt(
            "SELECT id, deferred_until FROM app.notifications WHERE recipient_user_id=$1 AND module_id='chat' AND event_key=$2",
            &[&actor, &event_key],
        )
        .await
        .map_err(db)?;
    let Some(row) = row else { return Ok(None) };
    let sensitivity = push_jobs::sensitivity_of(cx, actor).await?;
    Ok(Some(Saved {
        id: row.get(0),
        deferred: row.get(1),
        push: push_jobs::push_now(&sensitivity, "normal"),
    }))
}

/// Queues the push for a saved notification. Repeating it is harmless, so a retry after a
/// failed queueing still reaches the device.
async fn queue_push(jobs: &HostJobs, actor: Uuid, saved: Saved) -> Result<(), Error> {
    if !saved.push {
        return Ok(());
    }
    let queue = jobs.queue.as_ref().ok_or(Error::Unavailable)?;
    match saved.deferred {
        Some(at) => enqueue_summary(queue, actor, at).await,
        None => enqueue_deliver(queue, actor, saved.id, None).await,
    }
}

/// Saves one chat notification (urgency normal) and queues its push. Returns false when the
/// owner has chat notifications turned off.
pub(crate) async fn notify(
    jobs: &HostJobs,
    cx: DataContext,
    actor: Uuid,
    n: NewNotice<'_>,
) -> Result<bool, Error> {
    if !push_jobs::module_enabled(&cx, actor, n.module).await? {
        cx.commit().await.map_err(db)?;
        return Ok(false);
    }
    let deferred = if n.quiet_ok {
        None
    } else {
        push_jobs::quiet_release(&cx, actor, "normal").await?
    };
    let sensitivity = push_jobs::sensitivity_of(&cx, actor).await?;
    let row = cx
        .db()
        .query_one(
            "WITH upserted AS (
               INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,metadata,urgency,deferred_until,event_key,href,module_id,updated_at)
               VALUES($1,$2,$2,$3,$4,$5,'normal',$6,$7,$8,$9,now())
               ON CONFLICT (recipient_user_id, module_id, event_key) WHERE event_key IS NOT NULL
               DO UPDATE SET title=excluded.title, body=excluded.body, metadata=excluded.metadata, urgency=excluded.urgency,
                             deferred_until=excluded.deferred_until, href=excluded.href, updated_at=now()
               RETURNING id
             ), cleared AS (DELETE FROM app.notification_reads WHERE notification_id IN (SELECT id FROM upserted))
             SELECT id FROM upserted",
            &[&Uuid::new_v4(), &actor, &n.title, &n.body, &n.metadata, &deferred, &n.event_key, &n.href, &n.module],
        )
        .await
        .map_err(db)?;
    let id: Uuid = row.get(0);
    cx.commit().await.map_err(db)?;
    queue_push(
        jobs,
        actor,
        Saved {
            id,
            deferred,
            push: push_jobs::push_now(&sensitivity, "normal"),
        },
    )
    .await?;
    Ok(true)
}

pub(crate) fn uuid_param(params: &Value, name: &str) -> Result<Uuid, Error> {
    params
        .get(name)
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .ok_or(Error::InvalidPayload)
}

impl HostJobs {
    pub(crate) async fn notify_reminder(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let reminder = uuid_param(params, "resourceId")?;
        let message = uuid_param(params, "idempotencyKey")?;
        let version = params
            .get("version")
            .and_then(Value::as_i64)
            .ok_or(Error::InvalidPayload)?;
        let cx = self.open_cx(actor).await?;
        let result = reminder_result(&cx, actor, reminder, Some(message)).await?;
        let Some(result) = result.filter(|r| {
            r.owner == actor && i64::from(r.version) == version && r.message == message
        }) else {
            return cx.commit().await.map_err(db);
        };
        let event_key = result.message.to_string();
        if let Some(saved) = saved_notice(&cx, actor, &event_key).await? {
            cx.commit().await.map_err(db)?;
            return queue_push(self, actor, saved).await;
        }
        let quiet_ok = cx
            .db()
            .query_opt(
                "SELECT 1 FROM app.chat_reminder_quiet_allowances WHERE reminder_id=$1",
                &[&reminder],
            )
            .await
            .map_err(db)?
            .is_some();
        let metadata =
            json!({"kind": "chat_reminder", "reminderId": reminder, "messageId": result.message});
        notify(
            self,
            cx,
            actor,
            NewNotice {
                module: "chat",
                title: "Reminder from Moss",
                body: &result.body,
                event_key,
                href: Some(message_href(result.message)),
                metadata,
                quiet_ok,
            },
        )
        .await
        .map(|_| ())
    }

    pub(crate) async fn heartbeat_notify(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let occurrence = uuid_param(params, "resourceId")?;
        let message = uuid_param(params, "idempotencyKey")?;
        let cx = self.open_cx(actor).await?;
        let event_key = format!("heartbeat:{occurrence}");
        if let Some(saved) = saved_notice(&cx, actor, &event_key).await? {
            cx.commit().await.map_err(db)?;
            return queue_push(self, actor, saved).await;
        }
        let Some((found, remaining)) = heartbeat_remaining(&cx, actor, message)
            .await?
            .filter(|(o, _)| *o == occurrence)
        else {
            return cx.commit().await.map_err(db);
        };
        let metadata =
            json!({"kind": "chat_heartbeat", "occurrenceId": found, "messageId": message});
        let body = remaining.push_body();
        notify(
            self,
            cx,
            actor,
            NewNotice {
                module: "chat",
                title: "Check-in from Moss",
                body: &body,
                event_key,
                href: Some(message_href(message)),
                metadata,
                quiet_ok: false,
            },
        )
        .await
        .map(|_| ())
    }

    pub(crate) async fn email_notify(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let message = uuid_param(params, "messageId")?;
        let cx = self.open_cx(actor).await?;
        let event_key = format!("email-alert:{message}");
        if let Some(saved) = saved_notice(&cx, actor, &event_key).await? {
            cx.commit().await.map_err(db)?;
            return queue_push(self, actor, saved).await;
        }
        let row = cx
            .db()
            .query_opt(
                "SELECT model_metadata FROM app.chat_messages
                  WHERE id = $1 AND owner_user_id = $2
                    AND role = 'assistant' AND status = 'stored'",
                &[&message, &actor],
            )
            .await
            .map_err(db)?;
        let Some(row) = row else {
            return cx.commit().await.map_err(db);
        };
        let meta = row.get::<_, Option<Value>>(0).unwrap_or(Value::Null);
        let push_body = meta["origin"]["pushBody"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("You have an important email in chat.")
            .to_owned();
        let metadata = json!({"kind": "chat_email_alert", "messageId": message});
        notify(
            self,
            cx,
            actor,
            NewNotice {
                module: "chat",
                title: "New message from Moss",
                body: &push_body,
                event_key,
                href: Some(message_href(message)),
                metadata,
                quiet_ok: false,
            },
        )
        .await
        .map(|_| ())
    }
}
