//! Stage 1 P5 & P6 agent chat read, send, and task accept routes:
//! - `GET /api/agents/chats/{key}`       — linked account only (live from backend, stored fallback when down)
//! - `POST /api/agents/chats/{key}/send` — linked account only, coordinator keys only (verified against overview)
//! - `POST /api/agents/tasks/{ref}/accept` — linked account only, Ready tasks only (verified against overview)

use crate::agents_task_routes::spawn_block_reply;
use crate::agents_task_routes::TaskRouteEnv as _;
use crate::module_ai::agent_tasks::Verdict;
use std::sync::Arc;

use axum::extract::{rejection::JsonRejection, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Extension, Json};
use moss_agent_backend::{BackendError, ChatKey, MessageKind, OwnerId, Sender, Status};
use moss_chat_store::agents::{
    self, ActionOutcome, ActionTargetKind, AgentAction, AgentSender, ThreadKind,
};
use moss_shell_contract::is_herdr_coordinator_setup;
use safety_core::access::AccessContext;
use safety_core::db::DataContext;
use safety_core::devices::{self, Level, Talker};
use safety_core::server_log::{self, Target};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::agents_routes::{
    backend_action_outcome, err_reply, json_reply, require_linked_owner, secs, AgentsApi,
};
use crate::Accounts;

const UNCERTAIN_REPLY: &str = "No reply from Herdr. Check before you try again.";

fn send_backend_error_reply(err: BackendError) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can send to agents",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, "Coordinator chat not found")
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => err_reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "herdr refused the message",
        ),
    }
}

fn accept_backend_error_reply(err: BackendError) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can accept tasks",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, "Task not found")
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => {
            err_reply(StatusCode::UNPROCESSABLE_ENTITY, "herdr refused the accept")
        }
    }
}

const MAX_AGENT_SEND_BYTES: usize = 32 * 1024;
const MAX_ACCEPT_COMMENT_BYTES: usize = 4 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendAgentChatBody {
    pub text: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct AcceptTaskBody {
    #[serde(default)]
    pub comment: Option<String>,
}

fn sender_str(sender: Sender) -> &'static str {
    match sender {
        Sender::Person => "person",
        Sender::Agent => "agent",
        Sender::Coordinator => "coordinator",
        Sender::Moss => "moss",
        Sender::Schedule => "schedule",
        Sender::Unmarked => "unmarked",
    }
}

fn kind_str(kind: MessageKind) -> &'static str {
    match kind {
        MessageKind::Text => "text",
        MessageKind::Card => "card",
        MessageKind::Question => "question",
        MessageKind::File => "file",
        MessageKind::Other => "other",
    }
}

pub async fn get_chat(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> Response {
    let Ok(level) =
        devices::device_level(&accounts.platform, &headers, access.actor_user_id()).await
    else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    handle_get_chat_for_level(&AgentsApi::from_accounts(&accounts), &access, &key, level).await
}

pub async fn post_send(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(key): Path<String>,
    body: Result<Json<SendAgentChatBody>, JsonRejection>,
) -> Response {
    handle_post_send_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &key,
        body,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn post_accept(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(task_ref): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let parsed: Result<AcceptTaskBody, ()> = if body.iter().all(|b| b.is_ascii_whitespace()) {
        Ok(AcceptTaskBody::default())
    } else {
        serde_json::from_slice::<AcceptTaskBody>(&body).map_err(|_| ())
    };
    handle_post_accept_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &task_ref,
        parsed,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

async fn stored_chat_fallback(
    api: &AgentsApi,
    access: &AccessContext,
    key: &str,
    backend_down: bool,
    level: Level,
) -> Response {
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Ok(thread) = agents::find_thread_by_key(cx.db(), key).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Some(thread) = thread else {
        let _ = cx.commit().await;
        return if backend_down {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        } else {
            err_reply(StatusCode::NOT_FOUND, "Agent chat not found")
        };
    };
    let Ok(Some(messages)) = agents::list_thread_messages(cx.db(), thread.thread_id).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let space_name = agents::spaces(cx.db()).await.ok().and_then(|list| {
        list.into_iter()
            .find(|s| s.space_id == thread.space_id)
            .map(|s| s.name)
    });
    let _ = cx.commit().await;
    let is_coordinator = thread.kind == ThreadKind::Coordinator;
    let unmarked_senders = thread.kind == ThreadKind::Export
        || messages.iter().enumerate().any(|(idx, m)| {
            !(is_coordinator && idx == 0 && is_herdr_coordinator_setup(&m.body))
                && m.sender == AgentSender::Unmarked
        });
    json_reply(
        StatusCode::OK,
        json!({
            "key": key,
            "source": "stored",
            "reachable": false,
            "level": level.as_str(),
            "is_coordinator": is_coordinator,
            "can_send": false,
            "space_name": space_name,
            "task_ref": thread.task_ref,
            "task_title": Value::Null,
            "program": Value::Null,
            "working": false,
            "finished": false,
            "unmarked_senders": unmarked_senders,
            "messages": messages.iter().map(|m| json!({
                "id": m.id.to_string(),
                "sender": m.sender.as_str(),
                "kind": "text",
                "text": m.body,
                "at": m.created_at.timestamp(),
                "settled": true,
            })).collect::<Vec<_>>(),
        }),
    )
}

#[cfg(test)]
pub async fn handle_get_chat(api: &AgentsApi, access: &AccessContext, key: &str) -> Response {
    handle_get_chat_for_level(api, access, key, Level::Talk).await
}

pub async fn handle_get_chat_for_level(
    api: &AgentsApi,
    access: &AccessContext,
    key: &str,
    level: Level,
) -> Response {
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    if key.trim().is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Chat key is required");
    }
    let Some(backend) = api.backend.get().await else {
        return stored_chat_fallback(api, access, key, true, level).await;
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(BackendError::WrongOwner) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Only the linked account can access agents",
            );
        }
        Err(BackendError::Down | BackendError::WrongVersion(_)) => {
            return stored_chat_fallback(api, access, key, true, level).await;
        }
        Err(_) => return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"),
    };

    // Determine coordinator vs task chat strictly from overview, never by parsing key text.
    // Refuse keys not present in the live overview (spaces' coordinators or tasks' chats).
    let coordinator_space = overview
        .spaces
        .iter()
        .find(|s| s.coordinator.as_ref().is_some_and(|c| c.0 == key));
    let task_match = overview
        .tasks
        .iter()
        .find(|t| t.chat.as_ref().is_some_and(|c| c.0 == key));
    if coordinator_space.is_none() && task_match.is_none() {
        return err_reply(StatusCode::NOT_FOUND, "Agent chat not found");
    }
    let is_coordinator = coordinator_space.is_some();

    let chat_key = ChatKey(key.to_string());
    // Do NOT call `backend.watch(&[chat_key])` here: in `HerdrService`, `watch` replaces the
    // entire background watch set maintained by the P4 keeper. The keeper already watches
    // coordinator and open-task chats.
    let chat = match backend.chat(&OwnerId(owner), &chat_key).await {
        Ok(c) => c,
        Err(BackendError::WrongOwner) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Only the linked account can access agents",
            );
        }
        Err(BackendError::Down | BackendError::WrongVersion(_)) => {
            return stored_chat_fallback(api, access, key, true, level).await;
        }
        Err(BackendError::NotFound) => {
            return stored_chat_fallback(api, access, key, false, level).await;
        }
        Err(_) => return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"),
    };

    let space_name = coordinator_space.map(|s| s.name.clone()).or_else(|| {
        task_match.and_then(|t| {
            overview
                .spaces
                .iter()
                .find(|s| s.id == t.space)
                .map(|s| s.name.clone())
        })
    });
    let unmarked_senders = chat.messages.iter().enumerate().any(|(idx, m)| {
        !(is_coordinator && idx == 0 && is_herdr_coordinator_setup(&m.text))
            && m.sender == Sender::Unmarked
    }) || chat
        .program
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case("opencode"));

    json_reply(
        StatusCode::OK,
        json!({
            "key": key,
            "source": "live",
            "reachable": true,
            "level": level.as_str(),
            "is_coordinator": is_coordinator,
            "can_send": is_coordinator && level == Level::Talk,
            "space_name": space_name,
            "task_ref": task_match.map(|t| t.reference.as_str()),
            "task_title": task_match.map(|t| t.title.as_str()),
            "program": chat.program,
            "working": chat.working,
            "finished": chat.finished,
            "unmarked_senders": unmarked_senders,
            "messages": chat.messages.iter().map(|m| {
                let text = if !m.settled && m.sender != Sender::Person {
                    safety_core::redact::redact_text(&m.text)
                } else {
                    m.text.clone()
                };
                json!({
                    "id": m.id,
                    "sender": sender_str(m.sender),
                    "kind": kind_str(m.kind),
                    "text": text,
                    "at": secs(m.at),
                    "settled": m.settled,
                })
            }).collect::<Vec<_>>(),
        }),
    )
}

#[cfg(test)]
pub async fn handle_post_send(
    api: &AgentsApi,
    access: &AccessContext,
    key: &str,
    body: Result<Json<SendAgentChatBody>, JsonRejection>,
) -> Response {
    handle_post_send_with_device(api, access, key, body, None).await
}

pub async fn handle_post_send_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    key: &str,
    body: Result<Json<SendAgentChatBody>, JsonRejection>,
    device_id: Option<Uuid>,
) -> Response {
    // Check linked-account ownership before inspecting the request body so non-linked accounts
    // always receive 403 rather than 400.
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let Ok(Json(body)) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    if body.text.trim().is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Message text is required");
    }
    if body.text.len() > MAX_AGENT_SEND_BYTES {
        return err_reply(StatusCode::BAD_REQUEST, "Message is too long");
    }
    let Some(backend) = api.backend.get().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(BackendError::WrongOwner) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Only the linked account can access agents",
            );
        }
        Err(BackendError::Down | BackendError::WrongVersion(_)) => {
            return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
        }
        Err(_) => return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"),
    };

    // P5 invariant: validate `key` strictly against overview's space coordinators, never by parsing
    // key text. A task chat key or unknown key returns 403.
    let Some(space) = overview
        .spaces
        .iter()
        .find(|s| s.coordinator.as_ref().is_some_and(|c| c.0 == key))
    else {
        return err_reply(
            StatusCode::FORBIDDEN,
            "Only coordinator chats can receive messages",
        );
    };
    // A message to a stopped coordinator starts it.
    if !space.coordinator_running {
        if let Err(block) = api.check_space(access, &space.id.0).await {
            return spawn_block_reply(block);
        }
    }

    let action_id = match api
        .record_action_start(
            access,
            AgentAction::Send,
            Some((ActionTargetKind::Chat, key)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    if let Err(err) = backend
        .send(&OwnerId(owner), &ChatKey(key.to_string()), &body.text)
        .await
    {
        api.record_action_finish(access, action_id, backend_action_outcome(&err))
            .await;
        return send_backend_error_reply(err);
    }

    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;

    // Fixed server log entry: never includes message text or private content.
    server_log::note(
        &api.database,
        access,
        server_log::AGENTS_SEND,
        Target::Server,
        json!({}),
    )
    .await;

    json_reply(StatusCode::OK, json!({ "sent": true }))
}

#[cfg(test)]
pub async fn handle_post_accept(
    api: &AgentsApi,
    access: &AccessContext,
    task_ref: &str,
    body: Result<AcceptTaskBody, ()>,
) -> Response {
    handle_post_accept_with_device(api, access, task_ref, body, None).await
}

pub async fn handle_post_accept_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    task_ref: &str,
    body: Result<AcceptTaskBody, ()>,
    device_id: Option<Uuid>,
) -> Response {
    // Check linked-account ownership first so non-linked accounts always get 403.
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let Ok(body) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let task_ref = task_ref.trim();
    if task_ref.is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Task reference is required");
    }
    let comment = body
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(text) = comment {
        if text.len() > MAX_ACCEPT_COMMENT_BYTES {
            return err_reply(StatusCode::BAD_REQUEST, "Comment is too long");
        }
    }
    let Some(backend) = api.backend.get().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(BackendError::WrongOwner) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Only the linked account can access agents",
            );
        }
        Err(BackendError::Down | BackendError::WrongVersion(_)) => {
            return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
        }
        Err(_) => return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"),
    };

    // P6 invariant: Accept only Ready tasks, verified strictly against live overview.
    let Some(task) = overview.tasks.iter().find(|t| t.reference == task_ref) else {
        return err_reply(StatusCode::NOT_FOUND, "Task not found");
    };
    if task.status != Status::Ready {
        return err_reply(StatusCode::CONFLICT, "Only ready tasks can be accepted");
    }

    let action_id = match api
        .record_action_start(
            access,
            AgentAction::TaskAccept,
            Some((ActionTargetKind::Task, task_ref)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    if let Err(err) = backend.accept(&OwnerId(owner), task_ref, comment).await {
        api.record_action_finish(access, action_id, backend_action_outcome(&err))
            .await;
        return accept_backend_error_reply(err);
    }
    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;
    api.settle_task(access, task_ref, Verdict::Accepted).await;

    // Fixed server log entry: never includes free-text comment.
    server_log::note(
        &api.database,
        access,
        server_log::AGENTS_ACCEPT,
        Target::Server,
        json!({ "task_ref": task_ref }),
    )
    .await;

    json_reply(StatusCode::OK, json!({ "accepted": true, "ref": task_ref }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::SystemTime;

    use axum::body::to_bytes;
    use moss_agent_backend::fake::FakeBackend;
    use moss_agent_backend::{
        AgentBackend, Chat, CoordinatorStatus, Health, Machine, Message, Overview, Space, SpaceId,
        Status, Task,
    };
    use moss_chat_store::agents::{MessageSource, NewAgentMessage, NewAgentThread};
    use safety_core::db::{Database, RuntimeRole};
    use tokio_postgres::NoTls;
    use uuid::Uuid;

    use super::*;
    use crate::agents_backend::{AgentBackendHolder, BackendConnector};
    use crate::agents_routes::handle_post_link;

    struct StaticConnector(Arc<FakeBackend>);

    #[async_trait::async_trait]
    impl BackendConnector for StaticConnector {
        async fn connect(&self, _owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
            Ok(self.0.clone())
        }
    }

    async fn read_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    /// Real PostgreSQL P5 route + owner check + coordinator-only send + offline fallback test.
    /// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn agents_p5_chat_read_send_owner_and_coordinator_checks() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        root.execute("DELETE FROM app.agent_links", &[])
            .await
            .unwrap();

        let owner_id = Uuid::new_v4();
        let other_id = Uuid::new_v4();
        for (id, name, is_admin) in [
            (owner_id, "Linked Owner", true),
            (other_id, "Other User", false),
        ] {
            root.execute(
                "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
                 VALUES($1, $2, $3, $4, 'active')",
                &[&id, &format!("p5-{id}@example.test"), &name, &is_admin],
            )
            .await
            .unwrap();
        }

        let overview = Overview {
            machines: vec![Machine {
                id: "m:local".into(),
                label: "This computer".into(),
                online: true,
            }],
            spaces: vec![Space {
                id: SpaceId("alpha".into()),
                name: "Alpha Space".into(),
                machine: "m:local".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: Some(PathBuf::from("/tmp/alpha")),
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            }],
            tasks: vec![Task {
                reference: "AL-1".into(),
                title: "Build drawer".into(),
                space: SpaceId("alpha".into()),
                status: Status::Working,
                status_line: Some("Writing tests".into()),
                progress: Some(50),
                needs: None,
                chat: Some(ChatKey("AL-1/worker".into())),
                updated_at: Some(SystemTime::now()),
                done_at: None,
                agent_running: true,
                summary: None,
            }],
            artifacts: vec![],
        };
        let chats = vec![
            Chat {
                key: ChatKey("p:alpha".into()),
                program: Some("claude".into()),
                messages: vec![Message {
                    id: "m1".into(),
                    sender: Sender::Coordinator,
                    kind: MessageKind::Text,
                    text: "Ready.".into(),
                    at: Some(SystemTime::now()),
                    settled: true,
                }],
                working: false,
                finished: false,
            },
            Chat {
                key: ChatKey("AL-1/worker".into()),
                program: Some("codex".into()),
                messages: vec![Message {
                    id: "t1".into(),
                    sender: Sender::Agent,
                    kind: MessageKind::Text,
                    text: "Working on tests.".into(),
                    at: Some(SystemTime::now()),
                    settled: true,
                }],
                working: false,
                finished: false,
            },
        ];
        let fake = Arc::new(FakeBackend::new(OwnerId(owner_id), overview, chats));

        let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        let api = AgentsApi {
            database: app_db.clone(),
            backend: AgentBackendHolder::with_connector(Arc::new(StaticConnector(fake.clone()))),
            queue: None,
        };
        let acc_owner = AccessContext::new(owner_id, "p5-owner");
        let acc_other = AccessContext::new(other_id, "p5-other");

        // Link as owner.
        let (st, _) = read_json(handle_post_link(&api, &acc_owner).await).await;
        assert_eq!(st, StatusCode::OK);

        // 1. Other signed-in account gets 403 from both GET and POST send (even with empty body).
        let (st, _) = read_json(handle_get_chat(&api, &acc_other, "p:alpha").await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        let (st, _) = read_json(
            handle_post_send(
                &api,
                &acc_other,
                "p:alpha",
                Ok(Json(SendAgentChatBody { text: "   ".into() })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // Seed a keeper watch list and prove reading one chat never overwrites it (Review #1).
        let initial_watch = vec![ChatKey("p:alpha".into()), ChatKey("AL-1/worker".into())];
        fake.watch(&OwnerId(owner_id), &initial_watch)
            .await
            .unwrap();

        // 2. Linked owner reads coordinator chat (can_send=true), task chat (can_send=false),
        //    and gets 404 for a forged key not in live overview (Review #2).
        let (st, body) = read_json(handle_get_chat(&api, &acc_owner, "p:alpha").await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["source"], "live");
        assert_eq!(body["is_coordinator"], true);
        assert_eq!(body["can_send"], true);
        assert_eq!(body["space_name"], "Alpha Space");
        assert_eq!(fake.watched(), initial_watch);

        let (st, body) = read_json(handle_get_chat(&api, &acc_owner, "AL-1/worker").await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["is_coordinator"], false);
        assert_eq!(body["can_send"], false);

        let (st, _) =
            read_json(handle_get_chat(&api, &acc_owner, "p:not-a-real-space").await).await;
        assert_eq!(st, StatusCode::NOT_FOUND);

        // 3. Linked owner gets 403 sending to a task chat key AND to a forged `p:` key not in overview.
        let (st, _) = read_json(
            handle_post_send(
                &api,
                &acc_owner,
                "AL-1/worker",
                Ok(Json(SendAgentChatBody {
                    text: "task send refused".into(),
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) = read_json(
            handle_post_send(
                &api,
                &acc_owner,
                "p:not-a-real-space",
                Ok(Json(SendAgentChatBody {
                    text: "forged prefix refused".into(),
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // 4. Linked owner sends verbatim message to real coordinator key -> 200 OK.
        let verbatim = "  Keep exact wording: check AL-1!  ";
        let (st, body) = read_json(
            handle_post_send(
                &api,
                &acc_owner,
                "p:alpha",
                Ok(Json(SendAgentChatBody {
                    text: verbatim.into(),
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["sent"], true);
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, ChatKey("p:alpha".into()));
        assert_eq!(sent[0].1, verbatim);

        // 5. Offline fallback: seed stored message, mark backend down, GET returns stored chat with can_send=false.
        let cx = DataContext::open(&app_db, &acc_owner).await.unwrap();
        let tid = agents::ensure_thread(
            cx.db(),
            &NewAgentThread {
                chat_key: "p:alpha",
                space_id: "alpha",
                task_ref: None,
                kind: ThreadKind::Coordinator,
                title: "Alpha Space",
            },
        )
        .await
        .unwrap();
        agents::store_message(
            cx.db(),
            &NewAgentMessage {
                thread_id: tid,
                source: MessageSource::Service,
                source_id: "stored-1",
                sender: AgentSender::Coordinator,
                body: "Saved offline reply.",
                created_at: None,
            },
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();

        fake.set_health(Health::Down {
            since: SystemTime::now(),
        });
        let (st, body) = read_json(handle_get_chat(&api, &acc_owner, "p:alpha").await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["source"], "stored");
        assert_eq!(body["reachable"], false);
        assert_eq!(body["can_send"], false);
        assert_eq!(body["messages"][0]["text"], "Saved offline reply.");
    }

    /// Real PostgreSQL P6 Accept route test: Ready-only + linked-owner-only + server log.
    /// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn agents_p6_accept_ready_only_and_owner_checks() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        root.execute("DELETE FROM app.agent_links", &[])
            .await
            .unwrap();

        let owner_id = Uuid::new_v4();
        let other_id = Uuid::new_v4();
        for (id, name, is_admin) in [
            (owner_id, "Linked Owner", true),
            (other_id, "Other User", false),
        ] {
            root.execute(
                "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
                 VALUES($1, $2, $3, $4, 'active')",
                &[&id, &format!("p6-{id}@example.test"), &name, &is_admin],
            )
            .await
            .unwrap();
        }

        let overview = Overview {
            machines: vec![Machine {
                id: "m:local".into(),
                label: "This computer".into(),
                online: true,
            }],
            spaces: vec![Space {
                id: SpaceId("alpha".into()),
                name: "Alpha Space".into(),
                machine: "m:local".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: Some(PathBuf::from("/tmp/alpha")),
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            }],
            tasks: vec![
                Task {
                    reference: "AL-1".into(),
                    title: "Still working".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Working,
                    status_line: Some("Coding".into()),
                    progress: Some(40),
                    needs: None,
                    chat: Some(ChatKey("AL-1/worker".into())),
                    updated_at: Some(SystemTime::now()),
                    done_at: None,
                    agent_running: true,
                    summary: None,
                },
                Task {
                    reference: "AL-2".into(),
                    title: "Ready to accept".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Ready,
                    status_line: Some("Proof ready".into()),
                    progress: Some(100),
                    needs: None,
                    chat: Some(ChatKey("AL-2/worker".into())),
                    updated_at: Some(SystemTime::now()),
                    done_at: None,
                    agent_running: true,
                    summary: Some("All tests passed.".into()),
                },
            ],
            artifacts: vec![],
        };
        let fake = Arc::new(FakeBackend::new(OwnerId(owner_id), overview, vec![]));
        let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        let holder = AgentBackendHolder::with_connector(Arc::new(StaticConnector(fake.clone())));
        let api = AgentsApi {
            database: app_db.clone(),
            backend: holder,
            queue: None,
        };

        let acc_owner = AccessContext::new(owner_id, "p6-owner");
        let acc_other = AccessContext::new(other_id, "p6-other");

        let (st, _) = read_json(handle_post_link(&api, &acc_owner).await).await;
        assert_eq!(st, StatusCode::OK);

        // 1. Non-linked account gets 403 on Ready task; backend.accept is never called.
        let (st, _) = read_json(
            handle_post_accept(
                &api,
                &acc_other,
                "AL-2",
                Ok(AcceptTaskBody { comment: None }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert!(fake.accepted().is_empty());

        // 2. Linked owner cannot accept a non-Ready task (Working -> 409).
        let (st, _) = read_json(
            handle_post_accept(
                &api,
                &acc_owner,
                "AL-1",
                Ok(AcceptTaskBody { comment: None }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert!(fake.accepted().is_empty());

        // 3. Unknown task ref returns 404.
        let (st, _) = read_json(
            handle_post_accept(
                &api,
                &acc_owner,
                "AL-999",
                Ok(AcceptTaskBody { comment: None }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);

        // 4. Linked owner accepts Ready task -> 200 OK, backend records task + comment.
        let (st, body) = read_json(
            handle_post_accept(
                &api,
                &acc_owner,
                "AL-2",
                Ok(AcceptTaskBody {
                    comment: Some("Looks good".into()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["accepted"], true);
        assert_eq!(body["ref"], "AL-2");
        let accepted = fake.accepted();
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].0, "AL-2");
        assert_eq!(accepted[0].1.as_deref(), Some("Looks good"));

        let logged: i64 = root
            .query_one(
                "SELECT count(*) FROM app.admin_audit_events WHERE action = $1 AND actor_user_id = $2",
                &[&server_log::AGENTS_ACCEPT, &owner_id],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(logged, 1);
    }

    #[tokio::test]
    async fn uncertain_send_and_accept_return_504_with_plain_message() {
        let (st_send, body_send) =
            read_json(send_backend_error_reply(BackendError::Uncertain)).await;
        assert_eq!(st_send, StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(
            body_send["error"],
            "No reply from Herdr. Check before you try again."
        );

        let (st_accept, body_accept) =
            read_json(accept_backend_error_reply(BackendError::Uncertain)).await;
        assert_eq!(st_accept, StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(
            body_accept["error"],
            "No reply from Herdr. Check before you try again."
        );
    }
}
