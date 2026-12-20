//! `chat.scheduled-read` and `chat.scheduled-read-bookkeeping`: a saved "check this task" reminder.
//!
//! The read job admits one attempt under a 90 second lease, reads the task as its owner, asks
//! the model for a short report, and posts exactly one message. The bookkeeping job is the
//! watchdog. It wakes when a lease runs out and either dispatches the one recovery run or ends
//! the occurrence with an interruption message, so an abandoned check never goes silent.
//! Ported from `packages/chat/src/scheduled-reads/`.
//!
//! The old app stored pg-boss job ids in the attempt row. A Rust handler is not given its job id,
//! so the row holds the job's stable queue key instead, and a wake compares the key its payload
//! implies. The retry count comes from the running queue row.

use std::time::Duration;

use chrono::{DateTime, Utc};
use moss_chat_store as chat_store;
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use safety_core::db::DataContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::chat_jobs::{db, enqueue_notify_reminder, uuid_param};
use crate::model_jobs::Ability;
use crate::reminder_deliver::{self as rd, Due};
use crate::scheduled_report::{self as report, Interruption};
use crate::source_read::ReadFailure;
use crate::HostJobs;

pub const SCHEDULED_READ: &str = "chat.scheduled-read";
pub const SCHEDULED_READ_BOOKKEEPING: &str = "chat.scheduled-read-bookkeeping";

const LEASE_SECONDS: i64 = 90;
const RENEWAL: Duration = Duration::from_secs(20);
const REPORT_TIMEOUT: Duration = Duration::from_secs(120);
const REPORT_MAX_TOKENS: u32 = 300;
const LATE_AFTER_MS: i64 = 60_000;
/// A re-queued watchdog waits this long past the lease, so it never wakes before the row update commits.
const WATCHDOG_CUSHION_SECONDS: i64 = 2;

// ---- queue keys and follow-up jobs ----------------------------------------------------------

fn watchdog_key(message: Uuid, token: Option<Uuid>, generation: i32) -> Uuid {
    let token = token.map(|t| t.to_string()).unwrap_or_default();
    Uuid::new_v5(
        &message,
        format!("watchdog:{token}:{generation}").as_bytes(),
    )
}

fn recovery_key(message: Uuid) -> Uuid {
    Uuid::new_v5(&message, b"recovery")
}

fn actor_of(actor: Uuid) -> Actor {
    Actor::from_authenticated_session(actor, Uuid::new_v4())
}

/// Queues the read of one occurrence. `recovery` carries the occurrence's message id and makes it the recovery run.
pub async fn enqueue_scheduled_read(
    queue: &Queue,
    actor: Uuid,
    reminder: Uuid,
    version: i32,
    recovery: Option<Uuid>,
    at: DateTime<Utc>,
) -> Result<(), Error> {
    let mut params = json!({"resourceId": reminder, "version": version});
    let key = match recovery {
        Some(message) => {
            params["idempotencyKey"] = json!(message);
            recovery_key(message)
        }
        None => Uuid::new_v5(&reminder, format!("scheduled-read:{version}").as_bytes()),
    };
    queue
        .enqueue(
            actor_of(actor),
            SCHEDULED_READ,
            crate::payload_with(actor, SCHEDULED_READ, params),
            key,
            at,
        )
        .await
        .map(|_| ())
}

// Queue payload fields stay explicit so retry identity is reviewed at each call.
#[allow(clippy::too_many_arguments)]
async fn enqueue_watchdog(
    queue: &Queue,
    actor: Uuid,
    reminder: Uuid,
    version: i32,
    message: Uuid,
    token: Option<Uuid>,
    generation: i32,
    at: DateTime<Utc>,
) -> Result<Uuid, Error> {
    if !(1..=1_000_000).contains(&generation) {
        return Err(Error::Unavailable);
    }
    let mut params = json!({"resourceId": reminder, "version": version, "idempotencyKey": message, "step": generation});
    if let Some(token) = token {
        params["operationId"] = json!(token);
    }
    let key = watchdog_key(message, token, generation);
    // A repeated key means the identical wake is already queued.
    queue
        .enqueue(
            actor_of(actor),
            SCHEDULED_READ_BOOKKEEPING,
            crate::payload_with(actor, SCHEDULED_READ_BOOKKEEPING, params),
            key,
            at,
        )
        .await?;
    Ok(key)
}

/// Follow-up jobs to queue once the transaction has committed.
#[derive(Default, Debug, PartialEq)]
pub struct After {
    pub notify: Option<(i32, Uuid)>,
    pub read: Option<(i32, DateTime<Utc>)>,
}

impl After {
    fn is_empty(&self) -> bool {
        self.notify.is_none() && self.read.is_none()
    }
}

// ---- the attempt row ------------------------------------------------------------------------

struct Op {
    owner: Uuid,
    operation: String,
    item: Uuid,
    observation_key: Option<String>,
    failure_streak: i32,
    message: Option<Uuid>,
    count: i32,
    state: String,
    token: Option<Uuid>,
    version: Option<i32>,
    lease_until: Option<DateTime<Utc>>,
    recovery_job: Option<Uuid>,
    wd_token: Option<Uuid>,
    wd_generation: i32,
    wd_job: Option<Uuid>,
}

async fn read_op(cx: &DataContext, reminder: Uuid) -> Result<Option<Op>, Error> {
    let row = cx
        .db()
        .query_opt(
            "SELECT owner_user_id, operation, item_id, observation_key, failure_streak, attempt_message_id, attempt_count, attempt_state,
                    attempt_token, attempt_version, attempt_lease_until, recovery_job_id, watchdog_token, watchdog_generation, watchdog_job_id
               FROM app.chat_scheduled_reads WHERE reminder_id=$1",
            &[&reminder],
        )
        .await
        .map_err(db)?;
    Ok(row.map(|r| Op {
        owner: r.get(0),
        operation: r.get(1),
        item: r.get(2),
        observation_key: r.get(3),
        failure_streak: r.get(4),
        message: r.get(5),
        count: r.get(6),
        state: r.get(7),
        token: r.get(8),
        version: r.get(9),
        lease_until: r.get(10),
        recovery_job: r.get(11),
        wd_token: r.get(12),
        wd_generation: r.get(13),
        wd_job: r.get(14),
    }))
}

async fn clock(cx: &DataContext) -> Result<DateTime<Utc>, Error> {
    Ok(cx
        .db()
        .query_one("SELECT clock_timestamp()", &[])
        .await
        .map_err(db)?
        .get(0))
}

fn eligible(due: &Due, now: DateTime<Utc>) -> bool {
    due.state == "queued" && due.due_at <= now && due.deadline.is_none_or(|d| d >= now)
}

/// One admitted execution. Its token is the lease owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub message: Uuid,
    pub token: Uuid,
    pub ordinal: i32,
    pub version: i32,
}

/// The caller holds the reminder lock.
async fn valid_attempt(
    cx: &DataContext,
    due: &Due,
    reminder: Uuid,
    attempt: &Attempt,
) -> Result<bool, Error> {
    let Some(op) = read_op(cx, reminder).await? else {
        return Ok(false);
    };
    let now = clock(cx).await?;
    Ok(eligible(due, now)
        && op.owner == due.owner
        && due.reserved == attempt.message
        && due.version == attempt.version
        && op.message == Some(attempt.message)
        && op.state == "running"
        && op.token == Some(attempt.token)
        && op.count == attempt.ordinal
        && op.version == Some(attempt.version)
        && op.lease_until.is_some_and(|l| l > now))
}

async fn admit(
    cx: &DataContext,
    queue: &Queue,
    actor: Uuid,
    due: &Due,
    reminder: Uuid,
) -> Result<Option<Attempt>, Error> {
    let Some(op) = read_op(cx, reminder).await? else {
        return Ok(None);
    };
    let now = clock(cx).await?;
    if !eligible(due, now) || op.owner != due.owner {
        return Ok(None);
    }
    if matches!(
        op.state.as_str(),
        "legacy_unknown" | "terminal" | "bookkeeping_pending"
    ) || op.count >= 2
    {
        return Ok(None);
    }
    if op.message.is_some_and(|m| m != due.reserved) {
        return Ok(None);
    }
    if op.state == "running"
        && op.version == Some(due.version)
        && op.lease_until.is_some_and(|l| l > now)
    {
        return Ok(None);
    }
    let attempt = Attempt {
        message: due.reserved,
        token: Uuid::new_v4(),
        ordinal: if op.count == 0 { 1 } else { 2 },
        version: due.version,
    };
    let generation = op.wd_generation + 1;
    let lease_until = now + chrono::Duration::seconds(LEASE_SECONDS);
    let job = enqueue_watchdog(
        queue,
        actor,
        reminder,
        due.version,
        attempt.message,
        Some(attempt.token),
        generation,
        lease_until,
    )
    .await?;
    let n = cx
        .db()
        .execute(
            "UPDATE app.chat_scheduled_reads SET attempt_message_id=$2, attempt_count=$3, attempt_state='running', attempt_token=$4, attempt_version=$5,
                    attempt_lease_until=$6, watchdog_token=$4, watchdog_generation=$7, watchdog_job_id=$8 WHERE reminder_id=$1",
            &[&reminder, &attempt.message, &attempt.ordinal, &attempt.token, &attempt.version, &lease_until, &generation, &job],
        )
        .await
        .map_err(db)?;
    if n != 1 {
        return Err(Error::Database);
    }
    Ok(Some(attempt))
}

async fn renew(
    cx: &DataContext,
    due: &Due,
    reminder: Uuid,
    attempt: &Attempt,
) -> Result<bool, Error> {
    if !valid_attempt(cx, due, reminder, attempt).await? {
        return Ok(false);
    }
    let n = cx
        .db()
        .execute(
            "UPDATE app.chat_scheduled_reads SET attempt_lease_until = clock_timestamp() + interval '90 seconds'
              WHERE reminder_id=$1 AND attempt_token=$2 AND attempt_lease_until > clock_timestamp()",
            &[&reminder, &attempt.token],
        )
        .await
        .map_err(db)?;
    Ok(n == 1)
}

/// Moves a running ordinal-one attempt (or one named by `failed`) to its single recovery run.
async fn dispatch_recovery(
    cx: &DataContext,
    queue: &Queue,
    actor: Uuid,
    due: &Due,
    reminder: Uuid,
    failed: Option<&Attempt>,
) -> Result<Option<Uuid>, Error> {
    let Some(op) = read_op(cx, reminder).await? else {
        return Ok(None);
    };
    let now = clock(cx).await?;
    if !eligible(due, now)
        || op.owner != due.owner
        || op.message != Some(due.reserved)
        || op.count != 1
    {
        return Ok(None);
    }
    if op.state == "retry_pending" {
        return Ok(op.recovery_job);
    }
    if op.state != "running" || op.recovery_job.is_some() {
        return Ok(None);
    }
    let active = op.version == Some(due.version) && op.lease_until.is_some_and(|l| l > now);
    match failed {
        Some(attempt) if !valid_attempt(cx, due, reminder, attempt).await? => return Ok(None),
        None if active => return Ok(None),
        _ => {}
    }
    enqueue_scheduled_read(
        queue,
        actor,
        reminder,
        due.version,
        Some(due.reserved),
        Utc::now(),
    )
    .await?;
    let key = recovery_key(due.reserved);
    cx.db()
        .execute(
            "UPDATE app.chat_scheduled_reads SET attempt_state='retry_pending', attempt_token=NULL, attempt_version=NULL, attempt_lease_until=NULL, recovery_job_id=$2
              WHERE reminder_id=$1",
            &[&reminder, &key],
        )
        .await
        .map_err(db)?;
    Ok(Some(key))
}

/// Runs after the final effects, in their transaction and under the reminder lock.
async fn finish(
    cx: &DataContext,
    due: &Due,
    reminder: Uuid,
    attempt: Option<&Attempt>,
) -> Result<(), Error> {
    let op = read_op(cx, reminder)
        .await?
        .filter(|o| o.message == Some(due.reserved))
        .ok_or(Error::Database)?;
    match attempt {
        Some(a) => {
            if !valid_attempt(cx, due, reminder, a).await? {
                return Err(Error::Database);
            }
        }
        None => {
            if let (true, Some(token), Some(version), 1 | 2) =
                (op.state == "running", op.token, op.version, op.count)
            {
                let live = Attempt {
                    message: due.reserved,
                    token,
                    ordinal: op.count,
                    version,
                };
                if valid_attempt(cx, due, reminder, &live).await? {
                    return Err(Error::Database);
                }
            }
        }
    }
    let next: Uuid = cx
        .db()
        .query_one(
            "SELECT reserved_message_id FROM app.chat_reminders WHERE id=$1",
            &[&reminder],
        )
        .await
        .map_err(db)?
        .get(0);
    let sql = if next != due.reserved {
        "UPDATE app.chat_scheduled_reads SET attempt_state='ready', attempt_message_id=NULL, attempt_count=0, attempt_token=NULL, attempt_version=NULL,
                attempt_lease_until=NULL, recovery_job_id=NULL, watchdog_token=NULL, watchdog_generation=0, watchdog_job_id=NULL WHERE reminder_id=$1"
    } else {
        "UPDATE app.chat_scheduled_reads SET attempt_state='terminal', attempt_token=NULL, attempt_version=NULL, attempt_lease_until=NULL WHERE reminder_id=$1"
    };
    if cx.db().execute(sql, &[&reminder]).await.map_err(db)? != 1 {
        return Err(Error::Database);
    }
    Ok(())
}

// ---- the watchdog ---------------------------------------------------------------------------

/// The wake a bookkeeping job carries.
#[derive(Clone, Copy, Debug)]
pub struct Wake {
    pub message: Uuid,
    pub operation: Option<Uuid>,
    pub step: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Stale,
    Waiting,
    Expired,
}

async fn advance_watchdog(
    cx: &DataContext,
    queue: &Queue,
    actor: Uuid,
    due: &Due,
    reminder: Uuid,
    wake: &Wake,
) -> Result<Disposition, Error> {
    let op = read_op(cx, reminder).await?;
    let Some(op) = op.filter(|o| {
        wake.step >= 0
            && wake.message == due.reserved
            && o.message == Some(due.reserved)
            && !matches!(
                o.state.as_str(),
                "terminal" | "retry_pending" | "bookkeeping_pending" | "ready"
            )
            && o.wd_token == wake.operation
            && o.wd_generation == wake.step
            && o.wd_job == Some(watchdog_key(wake.message, wake.operation, wake.step))
    }) else {
        return Ok(Disposition::Stale);
    };
    let (Some(token), Some(version), 1 | 2, "running") =
        (op.token, op.version, op.count, op.state.as_str())
    else {
        return Ok(Disposition::Expired);
    };
    let attempt = Attempt {
        message: due.reserved,
        token,
        ordinal: op.count,
        version,
    };
    if !valid_attempt(cx, due, reminder, &attempt).await? {
        return Ok(Disposition::Expired);
    }
    let generation = op.wd_generation + 1;
    let lease_until = op.lease_until.ok_or(Error::Database)?
        + chrono::Duration::seconds(WATCHDOG_CUSHION_SECONDS);
    let job = enqueue_watchdog(
        queue,
        actor,
        reminder,
        attempt.version,
        attempt.message,
        Some(attempt.token),
        generation,
        lease_until,
    )
    .await?;
    cx.db()
        .execute("UPDATE app.chat_scheduled_reads SET watchdog_generation=$2, watchdog_job_id=$3 WHERE reminder_id=$1", &[&reminder, &generation, &job])
        .await
        .map_err(db)?;
    Ok(Disposition::Waiting)
}

/// Queues the next wake of a running or carried-over occurrence at `at`.
async fn schedule_bookkeeping(
    cx: &DataContext,
    queue: &Queue,
    actor: Uuid,
    due: &Due,
    reminder: Uuid,
    at: DateTime<Utc>,
) -> Result<(), Error> {
    let op = read_op(cx, reminder)
        .await?
        .filter(|o| {
            o.message == Some(due.reserved)
                && matches!(o.state.as_str(), "running" | "legacy_unknown")
        })
        .ok_or(Error::Database)?;
    let generation = op.wd_generation + 1;
    let job = enqueue_watchdog(
        queue,
        actor,
        reminder,
        due.version,
        due.reserved,
        op.wd_token,
        generation,
        at,
    )
    .await?;
    cx.db()
        .execute("UPDATE app.chat_scheduled_reads SET watchdog_generation=$2, watchdog_job_id=$3 WHERE reminder_id=$1", &[&reminder, &generation, &job])
        .await
        .map_err(db)?;
    Ok(())
}

/// Only a queue row that really failed after its last retry shows the recovery run is gone.
async fn recovery_exhausted(
    cx: &DataContext,
    actor: Uuid,
    reminder: Uuid,
    due: &Due,
    key: Uuid,
) -> Result<bool, Error> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT 1 FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 AND idempotency_key=$3 AND state='failed'
                AND payload->'params'->>'resourceId'=$4 AND payload->'params'->>'idempotencyKey'=$5",
            &[&actor, &SCHEDULED_READ, &key, &reminder.to_string(), &due.reserved.to_string()],
        )
        .await
        .map_err(db)?
        .is_some())
}

/// What a read that was not posted leaves behind, for the worker role that locks only queued rows.
async fn paused_occurrence(cx: &DataContext, reminder: Uuid, message: Uuid) -> Result<bool, Error> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT r.id FROM app.chat_reminders r JOIN app.chat_scheduled_reads s ON s.reminder_id=r.id
              WHERE r.id=$1 AND r.owner_user_id=app.current_actor_user_id() AND s.attempt_message_id=$2 AND r.reserved_message_id=$2 AND r.state='paused'",
            &[&reminder, &message],
        )
        .await
        .map_err(db)?
        .is_some())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    Inactive,
    Stale,
    Paused,
    Deferred,
    Waiting,
    InFlight,
    RecoveryDispatched,
    AwaitingRecovery,
    Expired,
    Failed,
}

async fn db_now(cx: &DataContext) -> Result<DateTime<Utc>, Error> {
    Ok(cx
        .db()
        .query_one("SELECT now()", &[])
        .await
        .map_err(db)?
        .get(0))
}

async fn recover(
    cx: &DataContext,
    queue: &Queue,
    actor: Uuid,
    reminder: Uuid,
    expected: Uuid,
    wake: Option<&Wake>,
) -> Result<(Recovery, After), Error> {
    let quiet = |r| Ok((r, After::default()));
    let Some(due) = rd::lock(cx, reminder).await? else {
        return quiet(if paused_occurrence(cx, reminder, expected).await? {
            Recovery::Paused
        } else {
            Recovery::Inactive
        });
    };
    if due.owner != actor || due.reserved != expected {
        return quiet(Recovery::Inactive);
    }
    let op = read_op(cx, reminder).await?;
    let Some(op) = op.filter(|o| {
        o.owner == actor
            && o.message == Some(expected)
            && !matches!(o.state.as_str(), "ready" | "terminal")
            && matches!(due.state.as_str(), "queued" | "paused")
    }) else {
        return quiet(Recovery::Inactive);
    };
    if let Some(wake) = wake {
        match advance_watchdog(cx, queue, actor, &due, reminder, wake).await? {
            Disposition::Stale => return quiet(Recovery::Stale),
            Disposition::Waiting => return quiet(Recovery::Waiting),
            Disposition::Expired => {}
        }
    }
    if due.state == "paused" {
        return quiet(Recovery::Paused);
    }
    let now = db_now(cx).await?;
    if now < due.due_at {
        if matches!(op.state.as_str(), "running" | "legacy_unknown") {
            schedule_bookkeeping(cx, queue, actor, &due, reminder, due.due_at).await?;
        }
        return quiet(Recovery::Deferred);
    }
    if let (true, Some(token), Some(version), 1 | 2) =
        (op.state == "running", op.token, op.version, op.count)
    {
        if valid_attempt(
            cx,
            &due,
            reminder,
            &Attempt {
                message: expected,
                token,
                ordinal: op.count,
                version,
            },
        )
        .await?
        {
            return quiet(Recovery::InFlight);
        }
    }
    let expired = due.deadline.is_some_and(|d| now > d);
    if !expired && op.state == "running" && op.count == 1 && op.recovery_job.is_none() {
        let dispatched = dispatch_recovery(cx, queue, actor, &due, reminder, None).await?;
        return quiet(if dispatched.is_some() {
            Recovery::RecoveryDispatched
        } else {
            Recovery::Inactive
        });
    }
    if !expired && op.state == "retry_pending" {
        if let Some(key) = op.recovery_job {
            if !recovery_exhausted(cx, actor, reminder, &due, key).await? {
                return quiet(Recovery::AwaitingRecovery);
            }
        }
    }
    // No valid execution is left. Fence it before any final effect, in this transaction.
    cx.db()
        .execute(
            "UPDATE app.chat_scheduled_reads SET attempt_state='bookkeeping_pending', attempt_token=NULL, attempt_version=NULL, attempt_lease_until=NULL WHERE reminder_id=$1",
            &[&reminder],
        )
        .await
        .map_err(db)?;
    if expired {
        if due.repeat_kind.is_some() {
            rd::record_run(cx, &due, reminder, "expired", false, None).await?;
        }
        rd::set_state(cx, reminder, "expired").await?;
        finish(cx, &due, reminder, None).await?;
        return quiet(Recovery::Expired);
    }
    if !rd::destination_ok(cx, &due).await? {
        rd::set_state(cx, reminder, "failed").await?;
        finish(cx, &due, reminder, None).await?;
        return quiet(Recovery::Failed);
    }
    let kind = if op.state == "legacy_unknown" {
        Interruption::Unknown
    } else {
        Interruption::Interrupted
    };
    let result = Finding {
        outcome: Kind::Failed,
        text: report::interruption_message(kind, None),
        observation_key: None,
        quiet: false,
        interruption: Some(kind),
    };
    let after = complete(cx, &due, reminder, now, op.failure_streak, &result, None).await?;
    Ok((Recovery::Failed, after))
}

// ---- completion -----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Success,
    Refused,
    Failed,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Success => "success",
            Kind::Refused => "refused",
            Kind::Failed => "failed",
        }
    }
}

/// What one run found, before it is saved.
pub struct Finding {
    pub outcome: Kind,
    pub text: String,
    pub observation_key: Option<String>,
    pub quiet: bool,
    pub interruption: Option<Interruption>,
}

/// Moves the cadence on after a run. Returns the next occurrence, or None when none fits before the stop time.
async fn step_cadence(
    cx: &DataContext,
    due: &Due,
    reminder: Uuid,
    now: DateTime<Utc>,
    late: bool,
) -> Result<Option<(i32, DateTime<Utc>)>, Error> {
    let (next_due, next_local) = rd::next_occurrence(cx, due, now).await?;
    if due.deadline.is_some_and(|d| next_due > d) {
        rd::mark_delivered(cx, reminder, late).await?;
        return Ok(None);
    }
    let row = cx
        .db()
        .query_one(
            "UPDATE app.chat_reminders SET due_at=$3, local_due=$4, version=version+1, reserved_message_id=gen_random_uuid()
              WHERE id=$1 AND version=$2 RETURNING version, due_at",
            &[&reminder, &due.version, &next_due, &next_local],
        )
        .await
        .map_err(db)?;
    Ok(Some((row.get(0), row.get(1))))
}

/// The caller holds the thread-selection and reminder locks. Every final effect commits together.
async fn complete(
    cx: &DataContext,
    due: &Due,
    reminder: Uuid,
    now: DateTime<Utc>,
    previous_streak: i32,
    result: &Finding,
    attempt: Option<&Attempt>,
) -> Result<After, Error> {
    let repeating = due.repeat_kind.is_some();
    let continues = match (repeating, due.deadline) {
        (true, Some(deadline)) => rd::next_occurrence(cx, due, now).await?.0 <= deadline,
        _ => true,
    };
    let posted = if repeating && result.outcome != Kind::Success {
        match result.interruption {
            Some(kind) => report::interruption_message(kind, Some(continues)),
            None => report::recurring_failure_message(result.outcome == Kind::Refused, continues),
        }
    } else {
        result.text.clone()
    };
    let mut after = After::default();
    if repeating {
        if result.outcome == Kind::Success {
            cx.db()
                .execute(
                    "UPDATE app.chat_scheduled_reads SET outcome='success', observation_key=$2, failure_streak=0 WHERE reminder_id=$1",
                    &[&reminder, &result.observation_key],
                )
                .await
                .map_err(db)?;
        } else {
            cx.db()
                .execute(
                    "UPDATE app.chat_scheduled_reads SET outcome=$2, failure_streak=least(failure_streak, 2147483646) + 1 WHERE reminder_id=$1",
                    &[&reminder, &result.outcome.as_str()],
                )
                .await
                .map_err(db)?;
        }
        if result.quiet
            || (result.outcome != Kind::Success && !report::failure_notification(previous_streak))
        {
            let run = if result.outcome == Kind::Success {
                "quiet"
            } else {
                result.outcome.as_str()
            };
            rd::record_run(cx, due, reminder, run, false, None).await?;
            after.read = step_cadence(cx, due, reminder, now, false).await?;
            finish(cx, due, reminder, attempt).await?;
            return Ok(after);
        }
    } else if cx
        .db()
        .execute(
            "UPDATE app.chat_scheduled_reads SET outcome=$2 WHERE reminder_id=$1",
            &[&reminder, &result.outcome.as_str()],
        )
        .await
        .map_err(db)?
        != 1
    {
        return Err(Error::Database);
    }

    let late = (now - due.due_at).num_milliseconds() > LATE_AFTER_MS;
    let mut metadata = json!({"origin": {"version": 1, "kind": "reminder", "event": "delivered", "reminderId": reminder, "late": late}});
    if result.outcome == Kind::Success {
        metadata["scheduledReadSource"] = json!("tasks");
    }
    chat_store::insert_assistant_message(
        cx.db(),
        due.thread,
        due.reserved,
        &posted,
        Some(&metadata),
        Some(now),
    )
    .await
    .map_err(db)?;
    if repeating {
        let run = if result.outcome == Kind::Success {
            "delivered"
        } else {
            result.outcome.as_str()
        };
        rd::record_run(cx, due, reminder, run, late, Some(due.reserved)).await?;
        after.read = step_cadence(cx, due, reminder, now, late).await?;
    } else {
        rd::mark_delivered(cx, reminder, late).await?;
    }
    chat_store::notify_arrival(
        cx.db(),
        "moss_chat_reminder_arrival",
        due.owner,
        due.thread,
        due.reserved,
    )
    .await
    .map_err(db)?;
    after.notify = Some((due.version, due.reserved));
    finish(cx, due, reminder, attempt).await?;
    Ok(after)
}

/// What a committed run still owes when its own follow-up queueing failed, so a retry reaches the owner.
async fn owed(cx: &DataContext, actor: Uuid, reminder: Uuid, version: i32) -> Result<After, Error> {
    let Some(row) = cx
        .db()
        .query_opt("SELECT state, version, due_at, repeat_kind, reserved_message_id FROM app.chat_reminders WHERE id=$1 AND owner_user_id=$2", &[&reminder, &actor])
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
        .query_opt("SELECT message_id FROM app.chat_reminder_runs WHERE reminder_id=$1 AND version=$2 AND message_id IS NOT NULL", &[&reminder, &version])
        .await
        .map_err(db)?;
    after.notify = run
        .and_then(|r| r.get::<_, Option<Uuid>>(0))
        .map(|m| (version, m));
    if state == "queued" && current > version {
        after.read = Some((current, due_at));
    }
    Ok(after)
}

// ---- the read job ---------------------------------------------------------------------------

struct Ready {
    due: Due,
    op: Op,
    now: DateTime<Utc>,
}

/// Locks and checks one occurrence. A passed deadline or a lost destination ends it here.
async fn load(
    cx: &DataContext,
    actor: Uuid,
    reminder: Uuid,
    version: i32,
    key: Option<Uuid>,
    attempt: Option<&Attempt>,
) -> Result<Option<Ready>, Error> {
    let Some(due) = rd::lock(cx, reminder).await? else {
        return Ok(None);
    };
    if due.owner != actor || due.state != "queued" || due.version != version {
        return Ok(None);
    }
    if key.is_some_and(|k| k != due.reserved) {
        return Ok(None);
    }
    if let Some(attempt) = attempt {
        if !valid_attempt(cx, &due, reminder, attempt).await? {
            return Ok(None);
        }
    }
    let now = db_now(cx).await?;
    if now < due.due_at {
        return Err(Error::Unavailable);
    }
    if due.deadline.is_some_and(|d| now > d) {
        if due.repeat_kind.is_some() {
            rd::record_run(cx, &due, reminder, "expired", false, None).await?;
        }
        rd::set_state(cx, reminder, "expired").await?;
        return Ok(None);
    }
    let Some(op) = read_op(cx, reminder).await?.filter(|o| o.owner == actor) else {
        return Ok(None);
    };
    if !rd::destination_ok(cx, &due).await? {
        rd::set_state(cx, reminder, "failed").await?;
        return Ok(None);
    }
    Ok(Some(Ready { due, op, now }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReportFailure {
    Unavailable,
    Failed,
    Timeout,
}

/// Turns the model's answer into the posted report. `None` means the wait ran out.
fn interpret_answer(
    answer: Option<Result<String, Error>>,
    task: &report::Task,
) -> Result<String, ReportFailure> {
    match answer {
        None => Err(ReportFailure::Timeout),
        Some(Err(_)) => Err(ReportFailure::Failed),
        Some(Ok(text)) => crate::heartbeat::parse_model_json(&text)
            .and_then(|v| report::render_report(&v, task))
            .ok_or(ReportFailure::Failed),
    }
}

/// How the run reads a failed read, from the failure and the attempt's place in the retry chain.
fn read_failure_finding(failure: Option<ReadFailure>, retry_count: i64) -> Finding {
    let (outcome, text) = match failure {
        Some(ReadFailure::Refused) => (Kind::Refused, report::READ_REFUSED),
        Some(ReadFailure::Failed { retryable: true }) if retry_count > 0 => {
            (Kind::Failed, report::READ_FAILED)
        }
        // A reply that came back but is not the asked-for task counts as a lasting failure.
        _ => (Kind::Failed, report::READ_IMMEDIATE_FAILURE),
    };
    Finding {
        outcome,
        text: text.to_owned(),
        observation_key: None,
        quiet: false,
        interruption: None,
    }
}

fn failure_text(reason: ReportFailure) -> &'static str {
    match reason {
        ReportFailure::Unavailable => report::REPORT_UNAVAILABLE,
        ReportFailure::Timeout => report::REPORT_TIMEOUT,
        ReportFailure::Failed => report::REPORT_FAILED,
    }
}

fn int_param(params: &Value, name: &str) -> Result<i32, Error> {
    params
        .get(name)
        .and_then(Value::as_i64)
        .and_then(|v| i32::try_from(v).ok())
        .ok_or(Error::InvalidPayload)
}

fn optional_uuid(params: &Value, name: &str) -> Result<Option<Uuid>, Error> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => uuid_param(params, name).map(Some),
    }
}

impl HostJobs {
    async fn post_commit(&self, actor: Uuid, reminder: Uuid, after: &After) -> Result<(), Error> {
        if after.is_empty() {
            return Ok(());
        }
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
        if let Some((version, at)) = after.read {
            enqueue_scheduled_read(queue, actor, reminder, version, None, at).await?;
        }
        if let Some((version, message)) = after.notify {
            enqueue_notify_reminder(queue, actor, reminder, i64::from(version), message).await?;
        }
        Ok(())
    }

    /// The running queue row of this very job says how many times it has been retried.
    async fn retry_count(
        &self,
        actor: Uuid,
        reminder: Uuid,
        version: i32,
        key: Option<Uuid>,
    ) -> Result<i64, Error> {
        let cx = self.open_cx(actor).await?;
        let row = cx
            .db()
            .query_opt(
                "SELECT attempts FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 AND state='running'
                    AND payload->'params'->>'resourceId'=$3 AND (payload->'params'->>'version')::bigint=$4
                    AND (payload->'params'->>'idempotencyKey') IS NOT DISTINCT FROM $5::text
                  ORDER BY attempts DESC LIMIT 1",
                &[&actor, &SCHEDULED_READ, &reminder.to_string(), &i64::from(version), &key.map(|k| k.to_string())],
            )
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)?;
        Ok(row.map_or(0, |r| i64::from(r.get::<_, i32>(0)) - 1).max(0))
    }

    async fn recheck(
        &self,
        actor: Uuid,
        reminder: Uuid,
        version: i32,
        key: Option<Uuid>,
        attempt: &Attempt,
    ) -> Result<Option<Ready>, Error> {
        let cx = self.open_cx(actor).await?;
        let ready = load(&cx, actor, reminder, version, key, Some(attempt)).await?;
        cx.commit().await.map_err(db)?;
        Ok(ready)
    }

    /// One owner-scoped read of the task. The outer error is a job failure; the inner one is the read's.
    async fn read_task(
        &self,
        actor: Uuid,
        operation: &str,
        item: Uuid,
    ) -> Result<Result<Value, ReadFailure>, Error> {
        let reads = self.reads.as_ref().ok_or(Error::Unavailable)?;
        Ok(reads
            .read_classified(actor, operation, json!({"taskId": item}))
            .await)
    }

    async fn report_for(&self, actor: Uuid, task: &report::Task) -> Result<String, ReportFailure> {
        let Some(model) = self.model.as_ref() else {
            return Err(ReportFailure::Unavailable);
        };
        if model.json_model(actor).await.is_none() {
            return Err(ReportFailure::Unavailable);
        }
        let prompt = report::report_prompt(task);
        let answer = tokio::time::timeout(
            REPORT_TIMEOUT,
            model.generate(actor, Ability::JsonEconomy, &prompt, REPORT_MAX_TOKENS),
        )
        .await
        .ok();
        interpret_answer(answer, task)
    }

    /// Runs one occurrence. Returns what became of it.
    pub async fn scheduled_read(&self, actor: Uuid, params: &Value) -> Result<&'static str, Error> {
        let reminder = uuid_param(params, "resourceId")?;
        let version = int_param(params, "version")?;
        let key = optional_uuid(params, "idempotencyKey")?;
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;

        let cx = self.open_cx(actor).await?;
        let Some(ready) = load(&cx, actor, reminder, version, key, None).await? else {
            cx.commit().await.map_err(db)?;
            return Ok("inactive");
        };
        let admitted = admit(&cx, queue, actor, &ready.due, reminder).await?;
        cx.commit().await.map_err(db)?;
        let Some(admitted) = admitted else {
            self.recover_occurrence(actor, reminder, ready.due.reserved)
                .await?;
            return Ok("inactive");
        };
        let work = self.run_attempt(actor, reminder, version, key, &ready, &admitted);
        let renewal = self.renew_until_dropped(actor, reminder, &admitted);
        tokio::select! {
            result = work => result,
            () = renewal => Err(Error::Unavailable),
        }
    }

    /// Extends the lease every 20 seconds. Dropping this future stops it.
    async fn renew_until_dropped(&self, actor: Uuid, reminder: Uuid, attempt: &Attempt) {
        loop {
            tokio::time::sleep(RENEWAL).await;
            let _ = self.renew_attempt(actor, reminder, attempt).await;
        }
    }

    /// One lease renewal under the reminder lock. False when the attempt no longer holds the lease.
    pub async fn renew_attempt(
        &self,
        actor: Uuid,
        reminder: Uuid,
        attempt: &Attempt,
    ) -> Result<bool, Error> {
        let cx = self.open_cx(actor).await?;
        let renewed = match rd::lock(&cx, reminder).await? {
            Some(due) if due.owner == actor => renew(&cx, &due, reminder, attempt).await?,
            _ => false,
        };
        cx.commit().await.map_err(db)?;
        Ok(renewed)
    }

    async fn run_attempt(
        &self,
        actor: Uuid,
        reminder: Uuid,
        version: i32,
        key: Option<Uuid>,
        first: &Ready,
        admitted: &Attempt,
    ) -> Result<&'static str, Error> {
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
        let item = first.op.item;
        let item_text = item.to_string();
        let repeating = first.due.repeat_kind.is_some();

        // A read failure either hands the occurrence to its one recovery run or becomes the result.
        let failed_read = |failure: Option<ReadFailure>| async move {
            let retry = if matches!(failure, Some(ReadFailure::Failed { retryable: true })) {
                self.retry_count(actor, reminder, version, key).await?
            } else {
                0
            };
            if matches!(failure, Some(ReadFailure::Failed { retryable: true }))
                && retry == 0
                && admitted.ordinal == 1
            {
                let cx = self.open_cx(actor).await?;
                let dispatched =
                    match load(&cx, actor, reminder, version, key, Some(admitted)).await? {
                        Some(r) => {
                            dispatch_recovery(&cx, queue, actor, &r.due, reminder, Some(admitted))
                                .await?
                        }
                        None => None,
                    };
                cx.commit().await.map_err(db)?;
                return if dispatched.is_some() {
                    Err(Error::Unavailable)
                } else {
                    Ok(None)
                };
            }
            Ok::<_, Error>(Some(read_failure_finding(failure, retry)))
        };

        if self
            .recheck(actor, reminder, version, key, admitted)
            .await?
            .is_none()
        {
            return Ok("inactive");
        }
        let reply = self.read_task(actor, &first.op.operation, item).await?;
        let task = reply
            .as_ref()
            .ok()
            .and_then(|v| report::read_task(v, &item_text));
        let finding = match task {
            None => {
                let failure = reply.err();
                match failed_read(failure).await? {
                    Some(f) => f,
                    None => return Ok("inactive"),
                }
            }
            Some(task) => {
                if self
                    .recheck(actor, reminder, version, key, admitted)
                    .await?
                    .is_none()
                {
                    return Ok("inactive");
                }
                let decision = report::decision(first.op.observation_key.as_deref(), &task);
                let quiet = repeating && decision != report::Decision::Changed;
                let generated = if quiet {
                    Ok(String::new())
                } else {
                    self.report_for(actor, &task).await
                };
                if self
                    .recheck(actor, reminder, version, key, admitted)
                    .await?
                    .is_none()
                {
                    return Ok("inactive");
                }
                let latest_reply = self.read_task(actor, &first.op.operation, item).await?;
                match latest_reply
                    .as_ref()
                    .ok()
                    .and_then(|v| report::read_task(v, &item_text))
                {
                    None => match failed_read(latest_reply.err()).await? {
                        Some(f) => f,
                        None => return Ok("inactive"),
                    },
                    Some(latest) if latest.title != task.title || latest.status != task.status => {
                        Finding {
                            outcome: Kind::Failed,
                            text: report::SOURCE_CHANGED.to_owned(),
                            observation_key: None,
                            quiet: false,
                            interruption: None,
                        }
                    }
                    Some(_) => match generated {
                        Err(reason) => Finding {
                            outcome: Kind::Failed,
                            text: failure_text(reason).to_owned(),
                            observation_key: None,
                            quiet: false,
                            interruption: None,
                        },
                        Ok(text) => Finding {
                            outcome: Kind::Success,
                            text,
                            observation_key: Some(report::observation_key(&task)),
                            quiet,
                            interruption: None,
                        },
                    },
                }
            }
        };

        let cx = self.open_cx(actor).await?;
        let Some(current) = load(&cx, actor, reminder, version, key, Some(admitted)).await? else {
            cx.commit().await.map_err(db)?;
            return Ok("inactive");
        };
        let after = complete(
            &cx,
            &current.due,
            reminder,
            current.now,
            current.op.failure_streak,
            &finding,
            Some(admitted),
        )
        .await?;
        cx.commit().await.map_err(db)?;
        self.post_commit(actor, reminder, &after).await?;
        Ok(match (finding.outcome, finding.quiet) {
            (Kind::Success, true) => "quiet",
            (outcome, _) => outcome.as_str(),
        })
    }

    /// The watchdog's check of one exact occurrence. It never grants an execution.
    pub async fn recover_occurrence(
        &self,
        actor: Uuid,
        reminder: Uuid,
        expected: Uuid,
    ) -> Result<Recovery, Error> {
        self.recover_with(actor, reminder, expected, None, 0).await
    }

    async fn recover_with(
        &self,
        actor: Uuid,
        reminder: Uuid,
        expected: Uuid,
        wake: Option<&Wake>,
        version: i32,
    ) -> Result<Recovery, Error> {
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
        let cx = self.open_cx(actor).await?;
        let (outcome, mut after) = recover(&cx, queue, actor, reminder, expected, wake).await?;
        if outcome == Recovery::Inactive && wake.is_some() {
            after = owed(&cx, actor, reminder, version).await?;
        }
        cx.commit().await.map_err(db)?;
        self.post_commit(actor, reminder, &after).await?;
        Ok(outcome)
    }

    /// The bookkeeping job: wakes when an attempt's lease runs out.
    pub async fn scheduled_read_bookkeeping(
        &self,
        actor: Uuid,
        params: &Value,
    ) -> Result<Recovery, Error> {
        let reminder = uuid_param(params, "resourceId")?;
        let version = int_param(params, "version")?;
        let message = uuid_param(params, "idempotencyKey")?;
        let step = int_param(params, "step")?;
        let wake = Wake {
            message,
            operation: optional_uuid(params, "operationId")?,
            step,
        };
        self.recover_with(actor, reminder, message, Some(&wake), version)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> report::Task {
        report::Task {
            id: "i".into(),
            title: "T".into(),
            status: "done".into(),
        }
    }

    #[test]
    fn keys_are_stable_and_distinct() {
        let m = Uuid::new_v4();
        let t = Uuid::new_v4();
        assert_eq!(watchdog_key(m, Some(t), 1), watchdog_key(m, Some(t), 1));
        assert_ne!(watchdog_key(m, Some(t), 1), watchdog_key(m, Some(t), 2));
        assert_ne!(watchdog_key(m, Some(t), 1), watchdog_key(m, None, 1));
        assert_ne!(watchdog_key(m, Some(t), 1), recovery_key(m));
    }

    #[test]
    fn read_failures_pick_the_old_texts() {
        let text = |f, n| read_failure_finding(f, n).text;
        assert_eq!(text(Some(ReadFailure::Refused), 0), report::READ_REFUSED);
        assert_eq!(
            read_failure_finding(Some(ReadFailure::Refused), 0).outcome,
            Kind::Refused
        );
        assert_eq!(
            text(Some(ReadFailure::Failed { retryable: true }), 1),
            report::READ_FAILED
        );
        assert_eq!(
            text(Some(ReadFailure::Failed { retryable: true }), 0),
            report::READ_IMMEDIATE_FAILURE
        );
        assert_eq!(
            text(Some(ReadFailure::Failed { retryable: false }), 1),
            report::READ_IMMEDIATE_FAILURE
        );
        assert_eq!(text(None, 1), report::READ_IMMEDIATE_FAILURE);
    }

    #[test]
    fn answers_map_to_the_three_report_failures() {
        let good = r#"{"taskId":"i","status":"done","summary":"T is done."}"#;
        assert!(interpret_answer(Some(Ok(good.into())), &task())
            .unwrap()
            .starts_with("T is done."));
        assert!(interpret_answer(Some(Ok(format!("```json\n{good}\n```"))), &task()).is_ok());
        assert_eq!(interpret_answer(None, &task()), Err(ReportFailure::Timeout));
        assert_eq!(
            interpret_answer(Some(Err(Error::Unavailable)), &task()),
            Err(ReportFailure::Failed)
        );
        assert_eq!(
            interpret_answer(Some(Ok("nope".into())), &task()),
            Err(ReportFailure::Failed)
        );
        assert_eq!(
            interpret_answer(
                Some(Ok(r#"{"taskId":"i","status":"todo","summary":"x"}"#.into())),
                &task()
            ),
            Err(ReportFailure::Failed)
        );
        assert_eq!(
            failure_text(ReportFailure::Unavailable),
            report::REPORT_UNAVAILABLE
        );
        assert_eq!(failure_text(ReportFailure::Timeout), report::REPORT_TIMEOUT);
        assert_eq!(failure_text(ReportFailure::Failed), report::REPORT_FAILED);
    }
}
