//! Owner-only storage for coordinator dispatches and relay state
//! (`app.coordinator_dispatches`, `app.coordinator_task_state`, `app.coordinator_space_state`).
//!
//! Every function runs inside the caller's open `DataContext` transaction so row-level
//! security applies for both `jarvis_app_runtime` and `jarvis_worker_runtime`. None of these
//! tables store message text or secrets.

use chrono::{DateTime, Utc};
use tokio_postgres::{Client, Error, Row};
use uuid::Uuid;

/// Default age after which a `sending` dispatch row is resolved as `uncertain` (5 minutes).
pub const STALE_SENDING_SECS: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchKind {
    Message,
    TaskAdd,
    Triage,
    Stop,
}

impl DispatchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DispatchKind::Message => "message",
            DispatchKind::TaskAdd => "task_add",
            DispatchKind::Triage => "triage",
            DispatchKind::Stop => "stop",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "message" => Some(DispatchKind::Message),
            "task_add" => Some(DispatchKind::TaskAdd),
            "triage" => Some(DispatchKind::Triage),
            "stop" => Some(DispatchKind::Stop),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchStatus {
    Sending,
    Sent,
    Waiting,
    Refused,
    Uncertain,
}

impl DispatchStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DispatchStatus::Sending => "sending",
            DispatchStatus::Sent => "sent",
            DispatchStatus::Waiting => "waiting",
            DispatchStatus::Refused => "refused",
            DispatchStatus::Uncertain => "uncertain",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sending" => Some(DispatchStatus::Sending),
            "sent" => Some(DispatchStatus::Sent),
            "waiting" => Some(DispatchStatus::Waiting),
            "refused" => Some(DispatchStatus::Refused),
            "uncertain" => Some(DispatchStatus::Uncertain),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoticeState {
    #[default]
    None,
    Held,
    Posted,
}

impl NoticeState {
    pub fn as_str(self) -> &'static str {
        match self {
            NoticeState::None => "none",
            NoticeState::Held => "held",
            NoticeState::Posted => "posted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "none" => Some(NoticeState::None),
            "held" => Some(NoticeState::Held),
            "posted" => Some(NoticeState::Posted),
            _ => None,
        }
    }
}

pub struct NewDispatch<'a> {
    pub id: Uuid,
    pub main_thread_id: Uuid,
    pub main_turn_id: Uuid,
    pub space_id: &'a str,
    pub target_chat_key: Option<&'a str>,
    pub task_ref: Option<&'a str>,
    pub kind: DispatchKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatorDispatch {
    pub id: Uuid,
    pub owner_user_id: Uuid,
    pub main_thread_id: Uuid,
    pub main_turn_id: Uuid,
    pub space_id: String,
    pub target_chat_key: Option<String>,
    pub task_ref: Option<String>,
    pub kind: DispatchKind,
    pub status: DispatchStatus,
    pub created_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatorTaskState {
    pub space_id: String,
    pub task_ref: String,
    pub last_status: String,
    pub last_activity_at: DateTime<Utc>,
    pub activity_hash: String,
    pub notice: NoticeState,
    pub stall_notice: NoticeState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatorSpaceState {
    pub space_id: String,
    pub offline_since: Option<DateTime<Utc>>,
    pub offline_notice: NoticeState,
}

fn dispatch_from_row(row: &Row) -> CoordinatorDispatch {
    let kind_raw: String = row.get(7);
    let status_raw: String = row.get(8);
    CoordinatorDispatch {
        id: row.get(0),
        owner_user_id: row.get(1),
        main_thread_id: row.get(2),
        main_turn_id: row.get(3),
        space_id: row.get(4),
        target_chat_key: row.get(5),
        task_ref: row.get(6),
        kind: DispatchKind::parse(&kind_raw).unwrap_or(DispatchKind::Message),
        status: DispatchStatus::parse(&status_raw).unwrap_or(DispatchStatus::Uncertain),
        created_at: row.get(9),
        resolved_at: row.get(10),
    }
}

fn task_state_from_row(row: &Row) -> CoordinatorTaskState {
    let notice_raw: String = row.get(5);
    let stall_raw: String = row.get(6);
    CoordinatorTaskState {
        space_id: row.get(0),
        task_ref: row.get(1),
        last_status: row.get(2),
        last_activity_at: row.get(3),
        activity_hash: row.get(4),
        notice: NoticeState::parse(&notice_raw).unwrap_or(NoticeState::None),
        stall_notice: NoticeState::parse(&stall_raw).unwrap_or(NoticeState::None),
    }
}

fn space_state_from_row(row: &Row) -> CoordinatorSpaceState {
    let notice_raw: String = row.get(2);
    CoordinatorSpaceState {
        space_id: row.get(0),
        offline_since: row.get(1),
        offline_notice: NoticeState::parse(&notice_raw).unwrap_or(NoticeState::None),
    }
}

/// Inserts a dispatch record in the `sending` state before calling Herdr.
pub async fn insert_sending(
    db: &Client,
    dispatch: &NewDispatch<'_>,
) -> Result<CoordinatorDispatch, Error> {
    let kind = dispatch.kind.as_str();
    let row = db
        .query_one(
            "INSERT INTO app.coordinator_dispatches \
             (id, owner_user_id, main_thread_id, main_turn_id, space_id, \
              target_chat_key, task_ref, dispatch_kind, status) \
             VALUES ($1, app.current_actor_user_id(), $2, $3, $4, $5, $6, $7, 'sending') \
             RETURNING id, owner_user_id, main_thread_id, main_turn_id, space_id, \
                       target_chat_key, task_ref, dispatch_kind, status, created_at, resolved_at",
            &[
                &dispatch.id,
                &dispatch.main_thread_id,
                &dispatch.main_turn_id,
                &dispatch.space_id,
                &dispatch.target_chat_key,
                &dispatch.task_ref,
                &kind,
            ],
        )
        .await?;
    Ok(dispatch_from_row(&row))
}

/// Records the outcome of a `sending` dispatch row (`sent`, `waiting`, `refused`, or `uncertain`).
/// Returns `None` if no matching `sending` row exists for the current actor.
pub async fn resolve(
    db: &Client,
    id: Uuid,
    status: DispatchStatus,
    task_ref: Option<&str>,
) -> Result<Option<CoordinatorDispatch>, Error> {
    let status_str = status.as_str();
    let row = db
        .query_opt(
            "UPDATE app.coordinator_dispatches \
             SET status = $2, \
                 task_ref = COALESCE($3, task_ref), \
                 resolved_at = now() \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND id = $1 \
               AND status = 'sending' \
             RETURNING id, owner_user_id, main_thread_id, main_turn_id, space_id, \
                       target_chat_key, task_ref, dispatch_kind, status, created_at, resolved_at",
            &[&id, &status_str, &task_ref],
        )
        .await?;
    Ok(row.as_ref().map(dispatch_from_row))
}

/// Transitions rows left at `sending` for at least `max_age_secs` seconds to `uncertain`.
pub async fn expire_stale_sending(db: &Client, max_age_secs: i64) -> Result<u64, Error> {
    let secs = max_age_secs.max(0) as f64;
    db.execute(
        "UPDATE app.coordinator_dispatches \
         SET status = 'uncertain', \
             resolved_at = now() \
         WHERE owner_user_id = app.current_actor_user_id() \
           AND status = 'sending' \
           AND created_at <= now() - make_interval(secs => $1)",
        &[&secs],
    )
    .await
}

/// Loads one dispatch row for the current actor.
pub async fn get_dispatch(db: &Client, id: Uuid) -> Result<Option<CoordinatorDispatch>, Error> {
    let row = db
        .query_opt(
            "SELECT id, owner_user_id, main_thread_id, main_turn_id, space_id, \
                    target_chat_key, task_ref, dispatch_kind, status, created_at, resolved_at \
             FROM app.coordinator_dispatches \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND id = $1",
            &[&id],
        )
        .await?;
    Ok(row.as_ref().map(dispatch_from_row))
}

/// Lists recent dispatch rows for the current actor, newest first.
pub async fn list_dispatches(db: &Client, limit: i64) -> Result<Vec<CoordinatorDispatch>, Error> {
    let rows = db
        .query(
            "SELECT id, owner_user_id, main_thread_id, main_turn_id, space_id, \
                    target_chat_key, task_ref, dispatch_kind, status, created_at, resolved_at \
             FROM app.coordinator_dispatches \
             WHERE owner_user_id = app.current_actor_user_id() \
             ORDER BY created_at DESC, id DESC \
             LIMIT $1",
            &[&limit.max(0)],
        )
        .await?;
    Ok(rows.iter().map(dispatch_from_row).collect())
}

/// Reads the stored relay state for one task in one space.
pub async fn get_task_state(
    db: &Client,
    space_id: &str,
    task_ref: &str,
) -> Result<Option<CoordinatorTaskState>, Error> {
    let row = db
        .query_opt(
            "SELECT space_id, task_ref, last_status, last_activity_at, activity_hash, \
                    notice, stall_notice \
             FROM app.coordinator_task_state \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id = $1 \
               AND task_ref = $2",
            &[&space_id, &task_ref],
        )
        .await?;
    Ok(row.as_ref().map(task_state_from_row))
}

/// Lists stored relay task states for one space.
pub async fn list_task_states(
    db: &Client,
    space_id: &str,
) -> Result<Vec<CoordinatorTaskState>, Error> {
    let rows = db
        .query(
            "SELECT space_id, task_ref, last_status, last_activity_at, activity_hash, \
                    notice, stall_notice \
             FROM app.coordinator_task_state \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id = $1 \
             ORDER BY task_ref",
            &[&space_id],
        )
        .await?;
    Ok(rows.iter().map(task_state_from_row).collect())
}

/// Inserts or updates a task's relay state row.
pub async fn upsert_task_state(
    db: &Client,
    state: &CoordinatorTaskState,
) -> Result<CoordinatorTaskState, Error> {
    let notice = state.notice.as_str();
    let stall_notice = state.stall_notice.as_str();
    let row = db
        .query_one(
            "INSERT INTO app.coordinator_task_state \
             (owner_user_id, space_id, task_ref, last_status, last_activity_at, \
              activity_hash, notice, stall_notice) \
             VALUES (app.current_actor_user_id(), $1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (owner_user_id, space_id, task_ref) \
             DO UPDATE SET \
               last_status = EXCLUDED.last_status, \
               last_activity_at = EXCLUDED.last_activity_at, \
               activity_hash = EXCLUDED.activity_hash, \
               notice = EXCLUDED.notice, \
               stall_notice = EXCLUDED.stall_notice \
             RETURNING space_id, task_ref, last_status, last_activity_at, activity_hash, \
                       notice, stall_notice",
            &[
                &state.space_id,
                &state.task_ref,
                &state.last_status,
                &state.last_activity_at,
                &state.activity_hash,
                &notice,
                &stall_notice,
            ],
        )
        .await?;
    Ok(task_state_from_row(&row))
}

/// Reads the stored offline-notice state for one space.
pub async fn get_space_state(
    db: &Client,
    space_id: &str,
) -> Result<Option<CoordinatorSpaceState>, Error> {
    let row = db
        .query_opt(
            "SELECT space_id, offline_since, offline_notice \
             FROM app.coordinator_space_state \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id = $1",
            &[&space_id],
        )
        .await?;
    Ok(row.as_ref().map(space_state_from_row))
}

/// Lists stored offline-notice state rows for the current actor.
pub async fn list_space_states(db: &Client) -> Result<Vec<CoordinatorSpaceState>, Error> {
    let rows = db
        .query(
            "SELECT space_id, offline_since, offline_notice \
             FROM app.coordinator_space_state \
             WHERE owner_user_id = app.current_actor_user_id() \
             ORDER BY space_id",
            &[],
        )
        .await?;
    Ok(rows.iter().map(space_state_from_row).collect())
}

/// Inserts or updates a space's offline-notice state row.
pub async fn upsert_space_state(
    db: &Client,
    state: &CoordinatorSpaceState,
) -> Result<CoordinatorSpaceState, Error> {
    let notice = state.offline_notice.as_str();
    let row = db
        .query_one(
            "INSERT INTO app.coordinator_space_state \
             (owner_user_id, space_id, offline_since, offline_notice) \
             VALUES (app.current_actor_user_id(), $1, $2, $3) \
             ON CONFLICT (owner_user_id, space_id) \
             DO UPDATE SET \
               offline_since = EXCLUDED.offline_since, \
               offline_notice = EXCLUDED.offline_notice \
             RETURNING space_id, offline_since, offline_notice",
            &[&state.space_id, &state.offline_since, &notice],
        )
        .await?;
    Ok(space_state_from_row(&row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_kind_round_trips() {
        for kind in [
            DispatchKind::Message,
            DispatchKind::TaskAdd,
            DispatchKind::Triage,
            DispatchKind::Stop,
        ] {
            assert_eq!(DispatchKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(DispatchKind::parse("delete"), None);
        assert_eq!(DispatchKind::parse(""), None);
    }

    #[test]
    fn dispatch_status_round_trips() {
        for status in [
            DispatchStatus::Sending,
            DispatchStatus::Sent,
            DispatchStatus::Waiting,
            DispatchStatus::Refused,
            DispatchStatus::Uncertain,
        ] {
            assert_eq!(DispatchStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(DispatchStatus::parse("queued"), None);
    }

    #[test]
    fn notice_state_round_trips() {
        for state in [NoticeState::None, NoticeState::Held, NoticeState::Posted] {
            assert_eq!(NoticeState::parse(state.as_str()), Some(state));
        }
        assert_eq!(NoticeState::default(), NoticeState::None);
        assert_eq!(NoticeState::parse("sent"), None);
    }
}
