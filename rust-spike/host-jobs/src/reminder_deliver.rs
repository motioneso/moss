//! `chat.deliver-reminder`: posts one due reminder into its owner's Main chat, once. The job
//! names the reminder and its version, and every fact the delivery depends on is re-read under
//! the row lock. The message, the reminder state change and the live-arrival signal commit
//! together. The follow-up jobs are queued after the commit, and a retry queues them again.

use chrono::{DateTime, Utc};
use moss_chat_store as chat_store;
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use safety_core::db::DataContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::chat_jobs::{db, enqueue_notify_reminder, uuid_param};
use crate::HostJobs;

pub const DELIVER_REMINDER: &str = "chat.deliver-reminder";

const LATE_AFTER_MS: i64 = 60_000;
/// About how long the retries last. Past this a still-failing reminder is ended instead of retried.
const GIVE_UP_AFTER_SECONDS: i64 = 2_745;

/// Queues delivery of one reminder at its due time. Repeating it for the same version is harmless.
pub async fn enqueue_deliver_reminder(
    queue: &Queue,
    actor: Uuid,
    reminder: Uuid,
    version: i64,
    due_at: DateTime<Utc>,
) -> Result<(), Error> {
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            DELIVER_REMINDER,
            crate::payload_with(
                actor,
                DELIVER_REMINDER,
                json!({"resourceId": reminder, "version": version}),
            ),
            Uuid::new_v5(&reminder, format!("deliver:{version}").as_bytes()),
            due_at,
        )
        .await
        .map(|_| ())
}

/// Follow-up jobs to queue once the delivery has committed.
#[derive(Default)]
struct After {
    notify: Option<(i32, Uuid)>,
    deliver: Option<(i32, DateTime<Utc>)>,
}

pub(crate) struct Due {
    pub(crate) owner: Uuid,
    pub(crate) thread: Uuid,
    pub(crate) destination_title: Option<String>,
    pub(crate) reserved: Uuid,
    pub(crate) text: String,
    pub(crate) state: String,
    pub(crate) version: i32,
    pub(crate) due_at: DateTime<Utc>,
    pub(crate) deadline: Option<DateTime<Utc>>,
    pub(crate) repeat_kind: Option<String>,
    pub(crate) repeat_seconds: Option<i32>,
    pub(crate) local_due: Option<String>,
    pub(crate) time_zone: Option<String>,
}

pub(crate) async fn lock(cx: &DataContext, reminder: Uuid) -> Result<Option<Due>, Error> {
    let q = cx.db();
    chat_store::lock_thread_selection(q).await.map_err(db)?;
    q.query_one(
        "SELECT pg_advisory_xact_lock(hashtextextended('reminder-notification:' || app.current_actor_user_id()::text || ':' || $1::text, 0))",
        &[&reminder.to_string()],
    )
    .await
    .map_err(db)?;
    let row = q
        .query_opt(
            "SELECT owner_user_id, thread_id, destination_title, reserved_message_id, reminder_text, state, version, due_at, deadline_at,
                    repeat_kind, repeat_seconds, local_due, time_zone
               FROM app.chat_reminders WHERE id=$1 FOR UPDATE",
            &[&reminder],
        )
        .await
        .map_err(db)?;
    Ok(row.map(|r| Due {
        owner: r.get(0),
        thread: r.get(1),
        destination_title: r.get(2),
        reserved: r.get(3),
        text: r.get(4),
        state: r.get(5),
        version: r.get(6),
        due_at: r.get(7),
        deadline: r.get(8),
        repeat_kind: r.get(9),
        repeat_seconds: r.get(10),
        local_due: r.get(11),
        time_zone: r.get(12),
    }))
}

pub(crate) async fn set_state(cx: &DataContext, reminder: Uuid, state: &str) -> Result<(), Error> {
    let n = cx
        .db()
        .execute(
            "UPDATE app.chat_reminders SET state=$2 WHERE id=$1 AND state='queued'",
            &[&reminder, &state],
        )
        .await
        .map_err(db)?;
    if n == 1 {
        Ok(())
    } else {
        Err(Error::Database)
    }
}

pub(crate) async fn record_run(
    cx: &DataContext,
    due: &Due,
    reminder: Uuid,
    outcome: &str,
    late: bool,
    message: Option<Uuid>,
) -> Result<(), Error> {
    cx.db()
        .execute(
            "INSERT INTO app.chat_reminder_runs(id,reminder_id,owner_user_id,version,due_at,at,outcome,message_id,late)
             SELECT gen_random_uuid(), $1, $2, $3, due_at, now(), $4, $5, $6 FROM app.chat_reminders WHERE id=$1",
            &[&reminder, &due.owner, &due.version, &outcome, &message, &late],
        )
        .await
        .map_err(db)?;
    Ok(())
}

/// The first occurrence after `now` that keeps the saved cadence.
pub(crate) async fn next_occurrence(
    cx: &DataContext,
    due: &Due,
    now: DateTime<Utc>,
) -> Result<(DateTime<Utc>, Option<String>), Error> {
    match due.repeat_kind.as_deref() {
        Some("interval") => {
            let step = i64::from(due.repeat_seconds.ok_or(Error::InvalidPayload)?);
            if !(60..86_400).contains(&step) {
                return Err(Error::InvalidPayload);
            }
            let missed = ((now - due.due_at).num_seconds().div_euclid(step) + 1).max(1);
            Ok((due.due_at + chrono::Duration::seconds(missed * step), None))
        }
        Some(kind @ ("daily" | "weekly")) => {
            let step: i32 = if kind == "weekly" { 7 } else { 1 };
            let (Some(local), Some(zone)) = (&due.local_due, &due.time_zone) else {
                return Err(Error::InvalidPayload);
            };
            let row = cx
                .db()
                .query_one(
                    "WITH d AS (SELECT substr($1::text,1,10)::date AS ad, substr($1::text,11) AS tail, $2::text AS tz, $3::int AS step, $4::timestamptz AS due, $5::timestamptz AS now_),
                          c AS (SELECT *, (now_ AT TIME ZONE tz)::date AS today FROM d),
                          t AS (SELECT *, ad + (greatest(0, today - ad) / step) * step AS dt FROM c),
                          u AS (SELECT *, ((dt::text || tail)::timestamp AT TIME ZONE tz) AS cand FROM t),
                          n AS (SELECT *, CASE WHEN cand <= now_ OR cand <= due THEN dt + step ELSE dt END AS fd FROM u)
                     SELECT ((fd::text || tail)::timestamp AT TIME ZONE tz), (fd::text || tail) FROM n",
                    &[local, zone, &step, &due.due_at, &now],
                )
                .await
                .map_err(db)?;
            Ok((row.get(0), Some(row.get(1))))
        }
        _ => Err(Error::InvalidPayload),
    }
}

/// Queues what a committed delivery owes when its own follow-up queueing failed, so a retry
/// that finds the work done still reaches the owner.
async fn owed(cx: &DataContext, reminder: Uuid, version: i32) -> Result<After, Error> {
    let Some(row) = cx
        .db()
        .query_opt("SELECT state, version, due_at, repeat_kind, reserved_message_id FROM app.chat_reminders WHERE id=$1", &[&reminder])
        .await
        .map_err(db)?
    else {
        return Ok(After::default());
    };
    let (state, current, due_at, repeat, reserved): (
        String,
        i32,
        DateTime<Utc>,
        Option<String>,
        Uuid,
    ) = (row.get(0), row.get(1), row.get(2), row.get(3), row.get(4));
    let mut after = After::default();
    if repeat.is_none() {
        if state == "delivered" && current == version {
            after.notify = Some((version, reserved));
        }
        return Ok(after);
    }
    let run = cx
        .db()
        .query_opt("SELECT message_id FROM app.chat_reminder_runs WHERE reminder_id=$1 AND version=$2 AND outcome='delivered'", &[&reminder, &version])
        .await
        .map_err(db)?;
    after.notify = run
        .and_then(|r| r.get::<_, Option<Uuid>>(0))
        .map(|m| (version, m));
    if state == "queued" && current > version {
        after.deliver = Some((current, due_at));
    }
    Ok(after)
}

async fn attempt(
    cx: &DataContext,
    actor: Uuid,
    reminder: Uuid,
    version: i32,
) -> Result<After, Error> {
    let Some(due) = lock(cx, reminder).await? else {
        // The worker locks only queued rows, so a finished or paused reminder reads back here.
        let seen = cx
            .db()
            .query_opt(
                "SELECT owner_user_id, state FROM app.chat_reminders WHERE id=$1",
                &[&reminder],
            )
            .await
            .map_err(db)?;
        return match seen.map(|r| (r.get::<_, Uuid>(0), r.get::<_, String>(1))) {
            Some((owner, state))
                if owner == actor
                    && !matches!(state.as_str(), "paused" | "cancelled" | "expired") =>
            {
                owed(cx, reminder, version).await
            }
            _ => Ok(After::default()),
        };
    };
    if due.owner != actor {
        return Ok(After::default());
    }
    if cx
        .db()
        .query_opt(
            "SELECT 1 FROM app.chat_scheduled_reads WHERE reminder_id=$1",
            &[&reminder],
        )
        .await
        .map_err(db)?
        .is_some()
    {
        return Ok(After::default());
    }
    if due.state == "paused" {
        return Ok(After::default());
    }
    if due.state != "queued" || due.version != version {
        return owed(cx, reminder, version).await;
    }
    let now: DateTime<Utc> = cx
        .db()
        .query_one("SELECT now()", &[])
        .await
        .map_err(db)?
        .get(0);
    if now < due.due_at {
        return Err(Error::Unavailable);
    }
    if due.deadline.is_some_and(|d| now > d) {
        if due.repeat_kind.is_some() {
            record_run(cx, &due, reminder, "expired", false, None).await?;
        }
        set_state(cx, reminder, "expired").await?;
        return Ok(After::default());
    }
    let target = destination_ok(cx, &due).await?;
    if !target {
        set_state(cx, reminder, "failed").await?;
        return Ok(After::default());
    }

    let late = (now - due.due_at).num_milliseconds() > LATE_AFTER_MS;
    let body = if late {
        format!(
            "Reminder (this is late, I couldn't send it on time): {}",
            due.text
        )
    } else {
        format!("Reminder: {}", due.text)
    };
    let origin = json!({"origin": {"version": 1, "kind": "reminder", "event": "delivered", "reminderId": reminder, "late": late}});
    chat_store::insert_assistant_message(
        cx.db(),
        due.thread,
        due.reserved,
        &body,
        Some(&origin),
        Some(now),
    )
    .await
    .map_err(db)?;

    let mut after = After {
        notify: Some((due.version, due.reserved)),
        deliver: None,
    };
    if due.repeat_kind.is_some() {
        record_run(cx, &due, reminder, "delivered", late, Some(due.reserved)).await?;
        let (next_due, next_local) = next_occurrence(cx, &due, now).await?;
        if due.deadline.is_some_and(|d| next_due > d) {
            mark_delivered(cx, reminder, late).await?;
        } else {
            let row = cx
                .db()
                .query_one(
                    "UPDATE app.chat_reminders SET due_at=$3, local_due=$4, version=version+1, reserved_message_id=gen_random_uuid()
                      WHERE id=$1 AND version=$2 RETURNING version, due_at",
                    &[&reminder, &due.version, &next_due, &next_local],
                )
                .await
                .map_err(db)?;
            after.deliver = Some((row.get(0), row.get(1)));
        }
    } else {
        mark_delivered(cx, reminder, late).await?;
    }
    chat_store::notify_arrival(
        cx.db(),
        "moss_chat_reminder_arrival",
        actor,
        due.thread,
        due.reserved,
    )
    .await
    .map_err(db)?;
    Ok(after)
}

/// Whether the owner's drawer chat can still take the message. Locks the thread row shared.
pub(crate) async fn destination_ok(cx: &DataContext, due: &Due) -> Result<bool, Error> {
    let main_only = due.destination_title.is_none();
    let row = cx
        .db()
        .query_opt(
            "SELECT id FROM app.chat_threads WHERE id=$1 AND owner_user_id=$2 AND incognito=false AND surface='drawer' AND ($3 = false OR is_main = true) FOR SHARE",
            &[&due.thread, &due.owner, &main_only],
        )
        .await
        .map_err(db)?;
    Ok(row.is_some())
}

pub(crate) async fn mark_delivered(
    cx: &DataContext,
    reminder: Uuid,
    late: bool,
) -> Result<(), Error> {
    let n = cx
        .db()
        .execute("UPDATE app.chat_reminders SET state='delivered', delivered_at=now(), late=$2 WHERE id=$1 AND state='queued'", &[&reminder, &late])
        .await
        .map_err(db)?;
    if n == 1 {
        Ok(())
    } else {
        Err(Error::Database)
    }
}

impl HostJobs {
    /// Ends a reminder whose delivery keeps failing past the retry window, so it stops holding a slot.
    async fn give_up(&self, actor: Uuid, reminder: Uuid, version: i32) -> Result<bool, Error> {
        let cx = self.open_cx(actor).await?;
        let Some(due) = lock(&cx, reminder)
            .await?
            .filter(|d| d.owner == actor && d.state == "queued" && d.version == version)
        else {
            return Ok(false);
        };
        let now: DateTime<Utc> = cx
            .db()
            .query_one("SELECT now()", &[])
            .await
            .map_err(db)?
            .get(0);
        if (now - due.due_at).num_seconds() < GIVE_UP_AFTER_SECONDS {
            return Ok(false);
        }
        set_state(
            &cx,
            reminder,
            if due.deadline.is_some_and(|d| now > d) {
                "expired"
            } else {
                "failed"
            },
        )
        .await?;
        cx.commit().await.map_err(db)?;
        Ok(true)
    }

    pub(crate) async fn deliver_reminder(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let reminder = uuid_param(params, "resourceId")?;
        let version = params
            .get("version")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(Error::InvalidPayload)?;
        let cx = self.open_cx(actor).await?;
        let after = match attempt(&cx, actor, reminder, version).await {
            Ok(after) => {
                cx.commit().await.map_err(db)?;
                after
            }
            Err(e) => {
                drop(cx);
                return if self
                    .give_up(actor, reminder, version)
                    .await
                    .unwrap_or(false)
                {
                    Ok(())
                } else {
                    Err(e)
                };
            }
        };
        if after.notify.is_none() && after.deliver.is_none() {
            return Ok(());
        }
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
        if let Some((v, message)) = after.notify {
            enqueue_notify_reminder(queue, actor, reminder, i64::from(v), message).await?;
        }
        if let Some((v, at)) = after.deliver {
            enqueue_deliver_reminder(queue, actor, reminder, i64::from(v), at).await?;
        }
        Ok(())
    }
}
