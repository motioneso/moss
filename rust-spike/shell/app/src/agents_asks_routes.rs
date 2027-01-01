//! Daily work Phase 5 (Stage 2A-1) request routes:
//! - `GET /api/agents/asks`              — linked account only, outside-content read
//! - `POST /api/agents/asks/{id}/answer` — linked account only, live request and overview check,
//!   blocked (`SelfAuthority`)

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Extension;
use moss_agent_backend::{
    validate_ask_answer, Ask, AskAnswer, AskKind, BackendError, CoordinatorStatus, Overview,
    OwnerId, QuestionAnswer, Space, SpaceId, Status, Task,
};
use moss_chat_store::agents::{ActionOutcome, ActionTargetKind, AgentAction};
use safety_core::access::AccessContext;
use safety_core::devices::Talker;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::agents_routes::{backend_action_outcome, err_reply, json_reply, secs, AgentsApi};
use crate::agents_task_routes::{overview_error_reply, require_owner, TaskRouteEnv};
use crate::Accounts;

pub(crate) const AGENTS_ASK_ANSWER: &str = "agents.ask_answer";

const UNCERTAIN_REPLY: &str = "No reply from Herdr. Check before you try again.";
const ANSWERED_REPLY: &str = "Already answered.";
const REFUSED_REPLY: &str = "Herdr did not take the answer. Answer it in the Herdr window.";

/// One decision. `AlwaysAllow` parses so the Drive check below can refuse it explicitly.
#[derive(Debug, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnswerBody {
    Allow {},
    AlwaysAllow {},
    Deny {},
    ApprovePlan {},
    KeepPlanning { note: String },
    Answers { answers: Vec<OneAnswer> },
}

/// The answer to one question on a card: offered positions or typed text.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneAnswer {
    #[serde(default)]
    picked: Vec<usize>,
    #[serde(default)]
    typed: Option<String>,
}

impl AnswerBody {
    fn into_answer(self) -> Result<AskAnswer, &'static str> {
        Ok(match self {
            AnswerBody::Allow {} => AskAnswer::Allow,
            AnswerBody::AlwaysAllow {} => AskAnswer::AlwaysAllow,
            AnswerBody::Deny {} => AskAnswer::Deny,
            AnswerBody::ApprovePlan {} => AskAnswer::ApprovePlan,
            AnswerBody::KeepPlanning { note } => AskAnswer::KeepPlanning(note),
            AnswerBody::Answers { answers } => AskAnswer::Answers(
                answers
                    .into_iter()
                    .map(|one| match (one.picked.is_empty(), one.typed) {
                        (false, Some(_)) => Err("Pick a choice or type an answer, not both."),
                        (true, Some(typed)) => Ok(QuestionAnswer::Typed(typed)),
                        (_, None) => Ok(QuestionAnswer::Picked(one.picked)),
                    })
                    .collect::<Result<_, _>>()?,
            ),
        })
    }

    fn word(&self) -> &'static str {
        match self {
            AnswerBody::Allow {} => "allow",
            AnswerBody::AlwaysAllow {} => "always_allow",
            AnswerBody::Deny {} => "deny",
            AnswerBody::ApprovePlan {} => "approve_plan",
            AnswerBody::KeepPlanning { .. } => "keep_planning",
            AnswerBody::Answers { .. } => "answers",
        }
    }
}

fn kind_word(kind: AskKind) -> &'static str {
    match kind {
        AskKind::Permission => "permission",
        AskKind::Question => "question",
        AskKind::Plan => "plan",
        AskKind::Secret => "secret",
    }
}

/// The live space a request belongs to, and its task when a task agent asks.
fn place<'a>(overview: &'a Overview, ask: &Ask) -> Option<(&'a Space, Option<&'a Task>)> {
    if let Some(space) = overview
        .spaces
        .iter()
        .find(|s| s.coordinator.as_ref() == Some(&ask.chat))
    {
        return Some((space, None));
    }
    let task = overview
        .tasks
        .iter()
        .find(|t| ask.task.as_deref() == Some(t.reference.as_str()))
        .or_else(|| {
            overview
                .tasks
                .iter()
                .find(|t| t.chat.as_ref() == Some(&ask.chat))
        })?;
    let space = overview.spaces.iter().find(|s| s.id == task.space)?;
    Some((space, Some(task)))
}

fn ask_json(overview: &Overview, ask: &Ask) -> Option<Value> {
    let (space, task) = place(overview, ask)?;
    Some(json!({
        "id": ask.id,
        "chat": ask.chat.0,
        "space": space.id.0,
        "space_name": space.name,
        "coordinator": space.coordinator.as_ref().map(|c| &c.0),
        "task": task.map(|t| &t.reference),
        "task_title": task.map(|t| &t.title),
        "at": secs(ask.at),
        "kind": kind_word(ask.kind),
        "text": ask.text,
        "questions": ask.questions.iter().map(|q| json!({
            "text": q.text,
            "choices": q.choices,
            "notes": q.notes.iter().map(|n| json!({
                "description": n.description,
                "recommended": n.recommended,
            })).collect::<Vec<_>>(),
            "many": q.many,
        })).collect::<Vec<_>>(),
        "cut": ask.cut,
        "answerable": ask.kind != AskKind::Secret && !ask.window_only,
    }))
}

/// Agents that wait in their terminal with no request to show.
fn waiting_json(overview: &Overview, asks: &[Ask]) -> Vec<Value> {
    let tasks = overview.tasks.iter().filter(|t| {
        t.status == Status::NeedsYou
            && !asks.iter().any(|a| {
                a.task.as_deref() == Some(t.reference.as_str()) || t.chat.as_ref() == Some(&a.chat)
            })
    });
    let coordinators = overview.spaces.iter().filter(|s| {
        s.status == CoordinatorStatus::NeedsYou
            && s.coordinator
                .as_ref()
                .is_some_and(|chat| !asks.iter().any(|a| &a.chat == chat))
    });
    let chat_of = |space: &SpaceId| {
        overview
            .spaces
            .iter()
            .find(|s| &s.id == space)
            .and_then(|s| s.coordinator.as_ref())
            .map(|c| &c.0)
    };
    tasks
        .map(|t| json!({ "coordinator": chat_of(&t.space), "task": t.reference }))
        .chain(coordinators.map(|s| json!({ "coordinator": chat_of(&s.id), "task": null })))
        .collect()
}

pub async fn get_asks(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    handle_get_asks_with(&AgentsApi::from_accounts(&accounts), &access).await
}

pub async fn post_ask_answer(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    handle_post_ask_answer_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &id,
        &body,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub(crate) async fn handle_get_asks_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
) -> Response {
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let asks = match backend.asks(&owner).await {
        Ok(asks) => asks,
        Err(err) => return overview_error_reply(err),
    };
    let overview = match backend.overview(&owner).await {
        Ok(overview) => overview,
        Err(err) => return overview_error_reply(err),
    };
    json_reply(
        StatusCode::OK,
        json!({
            "asks": asks.iter().filter_map(|a| ask_json(&overview, a)).collect::<Vec<_>>(),
            "waiting": waiting_json(&overview, &asks),
        }),
    )
}

#[cfg(test)]
pub(crate) async fn handle_post_ask_answer_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    ask_id: &str,
    body: &[u8],
) -> Response {
    handle_post_ask_answer_with_device(env, access, ask_id, body, None).await
}

pub(crate) async fn handle_post_ask_answer_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    ask_id: &str,
    body: &[u8],
    device_id: Option<Uuid>,
) -> Response {
    // Ownership comes first, so another account gets 403 whatever it sends.
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    let Ok(body) = serde_json::from_slice::<AnswerBody>(body) else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let decision = body.word();
    let answer = match body.into_answer() {
        Ok(answer) => answer,
        Err(why) => return err_reply(StatusCode::BAD_REQUEST, why),
    };
    // Always allow needs Drive access (Phase E). Refused before calling the backend.
    if matches!(answer, AskAnswer::AlwaysAllow) {
        return json_reply(
            StatusCode::FORBIDDEN,
            json!({
                "error": "Always allow is not available from Moss yet",
                "code": "drive_required",
                "level": "talk",
            }),
        );
    }
    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let asks = match backend.asks(&owner).await {
        Ok(asks) => asks,
        Err(err) => return overview_error_reply(err),
    };
    let Some(ask) = asks.iter().find(|a| a.id == ask_id) else {
        return err_reply(StatusCode::CONFLICT, ANSWERED_REPLY);
    };
    let overview = match backend.overview(&owner).await {
        Ok(overview) => overview,
        Err(err) => return overview_error_reply(err),
    };
    if place(&overview, ask).is_none() {
        return err_reply(
            StatusCode::NOT_FOUND,
            "The agent that asked is no longer listed",
        );
    }
    if let Err(err) = validate_ask_answer(ask, &answer) {
        return answer_error_reply(err, true);
    }
    let action_id = match env
        .start_action(
            access,
            AgentAction::AnswerAsk,
            Some((ActionTargetKind::Card, ask_id)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    if let Err(err) = backend.answer_ask(&owner, ask_id, answer).await {
        env.finish_action(access, action_id, backend_action_outcome(&err))
            .await;
        return answer_error_reply(err, false);
    }
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;

    // Fixed server log entry: the request id and the kind of decision, never any text.
    env.log_event(
        access,
        AGENTS_ASK_ANSWER,
        json!({ "ask_id": ask_id, "decision": decision }),
    )
    .await;

    json_reply(StatusCode::OK, json!({ "answered": true }))
}

/// `ours` marks a refusal from Moss's own checks, whose reason is safe to show.
fn answer_error_reply(err: BackendError, ours: bool) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can answer requests",
        ),
        BackendError::NotFound => err_reply(StatusCode::CONFLICT, ANSWERED_REPLY),
        BackendError::NotLinked => err_reply(StatusCode::NOT_FOUND, "herdr is not linked"),
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(why) if ours => {
            err_reply(StatusCode::UNPROCESSABLE_ENTITY, &sentence(&why))
        }
        BackendError::Refused(_) => err_reply(StatusCode::UNPROCESSABLE_ENTITY, REFUSED_REPLY),
    }
}

fn sentence(why: &str) -> String {
    let mut chars = why.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => REFUSED_REPLY.to_owned(),
    }
}

#[cfg(test)]
#[path = "agents_asks_routes_tests.rs"]
mod tests;
