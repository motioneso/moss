//! Daily work Phase 6 (Stage 2A-1) task controls, stop and autopilot routes:
//! - `POST /api/agents/tasks/{task_ref}/change` — hold, release, move, comment, note, edit, resume, close
//! - `POST /api/agents/chats/{key}/stop`        — stop the agent's turn
//! - `PUT  /api/agents/spaces/{id}/autopilot`   — autopilot on or off
//!
//! All three are linked account only, check their target against the live overview and are blocked
//! from `app.callAction` (`SelfAuthority`). No body here can name a delete.

use crate::agents_task_routes::spawn_block_reply;
use crate::module_ai::agent_tasks::Verdict;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Extension;
use moss_agent_backend::{
    AgentBackend, BackendError, ChatKey, Overview, OwnerId, Position, SpaceId, Status, TaskChange,
    AUTOPILOT_OTHER_MACHINE, MAX_NOTE_CHARS, MAX_TEXT_CHARS,
};
use moss_chat_store::agents::{ActionOutcome, ActionTargetKind, AgentAction};
use safety_core::access::AccessContext;
use safety_core::devices::Talker;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::agents_routes::{backend_action_outcome, err_reply, json_reply, AgentsApi};
use crate::agents_task_routes::{
    overview_error_reply, require_owner, TaskRouteEnv, UNCERTAIN_REPLY,
};
use crate::Accounts;

pub(crate) const AGENTS_TASK_CHANGE: &str = "agents.task_change";
pub(crate) const AGENTS_STOP: &str = "agents.stop";
pub(crate) const AGENTS_AUTOPILOT: &str = "agents.autopilot";

const AUTOPILOT_REMOTE_REPLY: &str = "This space runs on another machine. \
     Change its autopilot in the Herdr window on that machine.";

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MoveWord {
    First,
    Last,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum MoveTo {
    Word(MoveWord),
    /// 1-based place in the space's To do list.
    Place(u32),
}

// Empty struct variants, because serde ignores `deny_unknown_fields` on unit variants.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ChangeBody {
    Hold {},
    Release {},
    Move { to: MoveTo },
    Comment { text: String },
    Note { text: String },
    Edit { text: String },
    Resume {},
    Close {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutopilotBody {
    pub on: bool,
}

pub async fn post_task_change(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(task_ref): Path<String>,
    body: Bytes,
) -> Response {
    handle_task_change_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &task_ref,
        &body,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn post_chat_stop(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(key): Path<String>,
) -> Response {
    handle_chat_stop_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &key,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn put_space_autopilot(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    handle_autopilot_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &id,
        &body,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Response> {
    serde_json::from_slice(body)
        .map_err(|_| err_reply(StatusCode::BAD_REQUEST, "Invalid request body"))
}

/// `refused` is the plain sentence for a `Refused` reply. The service's own text is not shown.
fn write_error_reply(err: BackendError, missing: &str, refused: &str) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, missing)
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => err_reply(StatusCode::UNPROCESSABLE_ENTITY, refused),
    }
}

async fn live(
    env: &dyn TaskRouteEnv,
    owner: &OwnerId,
) -> Result<(Arc<dyn AgentBackend>, Overview), Response> {
    let Some(backend) = env.backend().await else {
        return Err(err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "herdr is not reachable",
        ));
    };
    let overview = backend
        .overview(owner)
        .await
        .map_err(overview_error_reply)?;
    Ok((backend, overview))
}

fn bad(message: &str) -> Response {
    err_reply(StatusCode::BAD_REQUEST, message)
}

fn conflict(message: &str) -> Response {
    err_reply(StatusCode::CONFLICT, message)
}

/// Refuses over-long text whole. The service cuts at its own limit without saying so, and it
/// counts UTF-16 units, so this counts them too.
fn checked_text(raw: &str, max: usize, what: &str, empty: &str) -> Result<String, Response> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(bad(empty));
    }
    let length = text.encode_utf16().count();
    if length > max {
        return Err(bad(&format!(
            "{what} can be at most {max} characters. Yours is {length}."
        )));
    }
    Ok(text.to_owned())
}

/// The change to send, once the task's live status allows it.
fn checked_change(
    body: ChangeBody,
    status: Status,
    agent_running: bool,
) -> Result<TaskChange, Response> {
    let done = status == Status::Done;
    Ok(match body {
        ChangeBody::Hold {} | ChangeBody::Release {} if done => {
            return Err(conflict("This task is done. There is nothing to hold."));
        }
        ChangeBody::Hold {} => TaskChange::Hold,
        ChangeBody::Release {} => TaskChange::Release,
        ChangeBody::Move { to } => {
            if status != Status::ToDo {
                return Err(conflict("Only To do tasks can be reordered"));
            }
            TaskChange::Move(match to {
                MoveTo::Word(MoveWord::First) => Position::First,
                MoveTo::Word(MoveWord::Last) => Position::Last,
                MoveTo::Place(0) => return Err(bad("The first place is 1")),
                MoveTo::Place(n) => Position::Place(n),
            })
        }
        ChangeBody::Comment { text } => {
            if status != Status::Ready {
                return Err(conflict("Only ready tasks can be commented on"));
            }
            TaskChange::Comment(checked_text(
                &text,
                MAX_TEXT_CHARS,
                "A comment",
                "Write a comment first",
            )?)
        }
        ChangeBody::Note { text } => TaskChange::Note(checked_text(
            &text,
            MAX_NOTE_CHARS,
            "A note",
            "Write a note first",
        )?),
        ChangeBody::Edit { text } => TaskChange::Edit(checked_text(
            &text,
            MAX_TEXT_CHARS,
            "A brief",
            "A task needs a brief",
        )?),
        ChangeBody::Resume {} => match status {
            Status::ToDo | Status::Queued => {
                return Err(conflict("This task hasn't started yet"));
            }
            Status::OnHold => return Err(conflict("Take this task off hold first")),
            _ if agent_running => {
                return Err(conflict(
                    "Its agent is still running, so there is nothing to resume",
                ));
            }
            _ => TaskChange::Resume,
        },
        ChangeBody::Close {} if done => return Err(conflict("This task is already done")),
        ChangeBody::Close {} => TaskChange::Close,
    })
}

fn change_words(change: &TaskChange) -> (&'static str, &'static str) {
    match change {
        TaskChange::Hold => ("hold", "Herdr didn't put this task on hold"),
        TaskChange::Release => ("release", "Herdr didn't take this task off hold"),
        TaskChange::Move(_) => ("move", "Herdr didn't move this task"),
        TaskChange::Comment(_) => (
            "comment",
            "Herdr didn't send the comment. The space may have no coordinator running.",
        ),
        TaskChange::Note(_) => ("note", "Herdr didn't add the note"),
        TaskChange::SendBack(_) => ("send-back", "Herdr refused the send-back"),
        TaskChange::Edit(_) => ("edit", "Herdr didn't change the brief"),
        TaskChange::Resume => (
            "resume",
            "Herdr didn't resume this task. Its agent may still be running.",
        ),
        TaskChange::Close => ("close", "Herdr didn't close this task"),
    }
}

#[cfg(test)]
pub(crate) async fn handle_task_change(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
    body: &[u8],
) -> Response {
    handle_task_change_with_device(env, access, task_ref, body, None).await
}

pub(crate) async fn handle_task_change_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
    body: &[u8],
    device_id: Option<Uuid>,
) -> Response {
    match task_change(env, access, task_ref.trim(), body, device_id).await {
        Ok(reply) | Err(reply) => reply,
    }
}

async fn task_change(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
    body: &[u8],
    device_id: Option<Uuid>,
) -> Result<Response, Response> {
    // Ownership comes first, so another account gets 403 whatever it sends.
    let owner = OwnerId(require_owner(env, access).await?);
    let body: ChangeBody = parse(body)?;
    let (backend, overview) = live(env, &owner).await?;
    let task = overview
        .tasks
        .iter()
        .find(|t| t.reference == task_ref)
        .ok_or_else(|| err_reply(StatusCode::NOT_FOUND, "Task not found"))?;
    let change = checked_change(body, task.status, task.agent_running)?;
    // Resume starts an agent.
    if matches!(change, TaskChange::Resume) {
        env.check_space(access, &task.space.0)
            .await
            .map_err(spawn_block_reply)?;
    }
    let settles = matches!(change, TaskChange::Close);
    let (kind, refused) = change_words(&change);
    let action_id = env
        .start_action(
            access,
            AgentAction::TaskChange,
            Some((ActionTargetKind::Task, task_ref)),
            device_id,
        )
        .await?;
    if let Err(err) = backend.task_mutate(&owner, task_ref, change).await {
        env.finish_action(access, action_id, backend_action_outcome(&err))
            .await;
        return Err(write_error_reply(err, "Task not found", refused));
    }
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;
    if settles {
        env.settle_task(access, task_ref, Verdict::Abandoned).await;
    }
    // Identifiers only, never the comment, note or brief.
    env.log_event(
        access,
        AGENTS_TASK_CHANGE,
        json!({ "task_ref": task_ref, "kind": kind }),
    )
    .await;
    Ok(json_reply(
        StatusCode::OK,
        json!({ "ok": true, "ref": task_ref, "kind": kind }),
    ))
}

#[cfg(test)]
pub(crate) async fn handle_chat_stop(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    key: &str,
) -> Response {
    handle_chat_stop_with_device(env, access, key, None).await
}

pub(crate) async fn handle_chat_stop_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    key: &str,
    device_id: Option<Uuid>,
) -> Response {
    match chat_stop(env, access, key, device_id).await {
        Ok(reply) | Err(reply) => reply,
    }
}

async fn chat_stop(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    key: &str,
    device_id: Option<Uuid>,
) -> Result<Response, Response> {
    let owner = OwnerId(require_owner(env, access).await?);
    let (backend, overview) = live(env, &owner).await?;
    let chat = ChatKey(key.to_owned());
    let known = overview
        .spaces
        .iter()
        .any(|s| s.coordinator.as_ref() == Some(&chat))
        || overview
            .tasks
            .iter()
            .any(|t| t.chat.as_ref() == Some(&chat));
    if !known {
        return Err(err_reply(StatusCode::NOT_FOUND, "Chat not found"));
    }
    let action_id = env
        .start_action(
            access,
            AgentAction::Stop,
            Some((ActionTargetKind::Chat, key)),
            device_id,
        )
        .await?;
    if let Err(err) = backend.stop(&owner, &chat).await {
        env.finish_action(access, action_id, backend_action_outcome(&err))
            .await;
        return Err(write_error_reply(
            err,
            "Chat not found",
            "Herdr didn't stop this agent",
        ));
    }
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;
    env.log_event(access, AGENTS_STOP, json!({ "chat": key }))
        .await;
    Ok(json_reply(StatusCode::OK, json!({ "stopped": true })))
}

#[cfg(test)]
pub(crate) async fn handle_autopilot(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    space_id: &str,
    body: &[u8],
) -> Response {
    handle_autopilot_with_device(env, access, space_id, body, None).await
}

pub(crate) async fn handle_autopilot_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    space_id: &str,
    body: &[u8],
    device_id: Option<Uuid>,
) -> Response {
    match autopilot(env, access, space_id, body, device_id).await {
        Ok(reply) | Err(reply) => reply,
    }
}

async fn autopilot(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    space_id: &str,
    body: &[u8],
    device_id: Option<Uuid>,
) -> Result<Response, Response> {
    let owner = OwnerId(require_owner(env, access).await?);
    let body: AutopilotBody = parse(body)?;
    let (backend, overview) = live(env, &owner).await?;
    if !overview.spaces.iter().any(|s| s.id.0 == space_id) {
        return Err(err_reply(StatusCode::NOT_FOUND, "Space not found"));
    }
    if body.on {
        env.check_space(access, space_id)
            .await
            .map_err(spawn_block_reply)?;
    }
    let action_id = env
        .start_action(
            access,
            AgentAction::Autopilot,
            Some((ActionTargetKind::Space, space_id)),
            device_id,
        )
        .await?;
    // The overview doesn't say which machine is local, so the backend decides that.
    if let Err(err) = backend
        .set_autopilot(&owner, &SpaceId(space_id.to_owned()), body.on)
        .await
    {
        env.finish_action(access, action_id, backend_action_outcome(&err))
            .await;
        return Err(match err {
            BackendError::Refused(why) if why == AUTOPILOT_OTHER_MACHINE => {
                conflict(AUTOPILOT_REMOTE_REPLY)
            }
            other => write_error_reply(other, "Space not found", "Herdr didn't change autopilot"),
        });
    }
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;
    env.log_event(
        access,
        AGENTS_AUTOPILOT,
        json!({ "space_id": space_id, "on": body.on }),
    )
    .await;
    Ok(json_reply(
        StatusCode::OK,
        json!({ "space": space_id, "autopilot": body.on }),
    ))
}

#[cfg(test)]
#[path = "agents_change_routes_tests.rs"]
mod tests;
