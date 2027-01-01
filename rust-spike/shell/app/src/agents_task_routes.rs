//! Daily work Phase 3 (Stage 2A-1) agent task detail, new task, and send-back routes:
//! - `GET /api/agents/tasks/{task_ref}`        — linked account only, outside-content read
//! - `POST /api/agents/spaces/{id}/tasks`      — linked account only, live-overview space check, blocked (`SelfAuthority`)
//! - `POST /api/agents/tasks/{task_ref}/send-back` — linked account only, live-overview Ready check, blocked (`SelfAuthority`)

use crate::module_ai::agent_tasks::{self, Retry, SpawnBlock, Verdict};
use moss_agent_backend::SpawnRoutingPlan;
use moss_platform_routing::router::RetryReason;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{rejection::JsonRejection, Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use moss_agent_backend::{
    AgentBackend, BackendError, NewTask, OwnerId, SpaceId, Status, TaskChange, MAX_TEXT_CHARS,
    MAX_TITLE_CHARS,
};
use moss_chat_store::agents::{self, ActionOutcome, ActionTargetKind, AgentAction};
use safety_core::access::AccessContext;
use safety_core::db::DataContext;
use safety_core::devices::Talker;
use safety_core::server_log::{self, Target};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::agents_routes::{backend_action_outcome, err_reply, json_reply, secs, AgentsApi};
use crate::Accounts;

pub(crate) const AGENTS_TASK_ADD: &str = "agents.task_add";
pub(crate) const AGENTS_SEND_BACK: &str = "agents.send_back";
pub(crate) const AGENTS_TASK_DELETE: &str = "agents.task_delete";

pub(crate) const UNCERTAIN_REPLY: &str = "No reply from Herdr. Check before you try again.";
pub(crate) const DELETE_UNCERTAIN_REPLY: &str = "Moss doesn't know if this worked";

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct DeleteAgentItemBody {
    #[serde(default)]
    pub confirmed: bool,
}

pub(crate) fn parse_delete_body(body: &[u8]) -> Result<DeleteAgentItemBody, ()> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        Ok(DeleteAgentItemBody::default())
    } else {
        serde_json::from_slice::<DeleteAgentItemBody>(body).map_err(|_| ())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAgentTaskBody {
    pub title: String,
    #[serde(default)]
    pub brief: String,
    /// An earlier task this one tries again, with why the last attempt failed.
    #[serde(default)]
    pub retry_of: Option<String>,
    #[serde(default)]
    pub retry_reason: Option<RetryReason>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct SendBackTaskBody {
    #[serde(default, alias = "text")]
    pub comment: Option<String>,
}

fn status_word(status: Status) -> &'static str {
    match status {
        Status::ToDo => "todo",
        Status::Queued => "queued",
        Status::OnHold => "hold",
        Status::Working => "working",
        Status::NeedsYou => "needs",
        Status::Ready => "ready",
        Status::Merging => "merging",
        Status::Done => "done",
    }
}

fn task_show_error_reply(err: BackendError) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, "Task not found")
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => err_reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "herdr refused to read the task",
        ),
    }
}

fn task_add_error_reply(err: BackendError) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can add tasks",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, "Space not found")
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => err_reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "herdr refused the new task",
        ),
    }
}

fn send_back_error_reply(err: BackendError) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can send tasks back",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, "Task not found")
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => err_reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "herdr refused the send-back",
        ),
    }
}

pub(crate) fn overview_error_reply(err: BackendError) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        ),
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        _ => err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"),
    }
}

#[async_trait::async_trait]
pub(crate) trait TaskRouteEnv: Send + Sync {
    async fn linked_owner(&self, access: &AccessContext) -> Result<Option<Uuid>, Response>;
    async fn backend(&self) -> Option<Arc<dyn AgentBackend>>;
    async fn log_event(&self, access: &AccessContext, action: &str, metadata: Value);

    // Model routing. The defaults fit a server with no AI rules and no database.

    async fn check_space(
        &self,
        _access: &AccessContext,
        _space_id: &str,
    ) -> Result<(), SpawnBlock> {
        Ok(())
    }
    async fn plan_task(
        &self,
        _access: &AccessContext,
        _space_id: &str,
        _applies: bool,
        _retry: Option<&Retry>,
    ) -> Result<Option<SpawnRoutingPlan>, SpawnBlock> {
        Ok(None)
    }
    async fn link_task(
        &self,
        _access: &AccessContext,
        _space_id: &str,
        _task_ref: &str,
        _plan: &SpawnRoutingPlan,
        _retry: Option<&Retry>,
    ) {
    }
    async fn count_send_back(&self, _access: &AccessContext, _task_ref: &str) {}
    async fn settle_task(&self, _access: &AccessContext, _task_ref: &str, _verdict: Verdict) {}

    // Action log (`app.agent_action_log`). Defaults fit in-memory unit tests without a database.
    async fn start_action(
        &self,
        _access: &AccessContext,
        _action: AgentAction,
        _target: Option<(ActionTargetKind, &str)>,
        _device_id: Option<Uuid>,
    ) -> Result<Option<Uuid>, Response> {
        Ok(None)
    }

    async fn finish_action(
        &self,
        _access: &AccessContext,
        _action_id: Option<Uuid>,
        _outcome: ActionOutcome,
    ) {
    }

    /// Reads the person's "Ask before deleting" switch. Counts as on when unreadable.
    async fn ask_before_delete(&self, _access: &AccessContext) -> bool {
        true
    }
}

/// Route environment for delete handlers that also reads the account's `ask_before` switch.
pub(crate) struct AccountsDeleteEnv {
    api: AgentsApi,
    modules: crate::modules::Slot,
}

impl AccountsDeleteEnv {
    pub(crate) fn from_accounts(accounts: &Accounts) -> Self {
        Self {
            api: AgentsApi::from_accounts(accounts),
            modules: accounts.modules.clone(),
        }
    }
}

#[async_trait::async_trait]
impl TaskRouteEnv for AccountsDeleteEnv {
    async fn linked_owner(&self, access: &AccessContext) -> Result<Option<Uuid>, Response> {
        self.api.linked_owner(access).await
    }

    async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
        self.api.backend().await
    }

    async fn log_event(&self, access: &AccessContext, action: &str, metadata: Value) {
        self.api.log_event(access, action, metadata).await
    }

    async fn start_action(
        &self,
        access: &AccessContext,
        action: AgentAction,
        target: Option<(ActionTargetKind, &str)>,
        device_id: Option<Uuid>,
    ) -> Result<Option<Uuid>, Response> {
        self.api
            .start_action(access, action, target, device_id)
            .await
    }

    async fn finish_action(
        &self,
        access: &AccessContext,
        action_id: Option<Uuid>,
        outcome: ActionOutcome,
    ) {
        self.api.finish_action(access, action_id, outcome).await
    }

    async fn ask_before_delete(&self, access: &AccessContext) -> bool {
        let app = self
            .modules
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.application.clone()));
        let Some(app) = app else {
            return true;
        };
        let access = access.clone();
        tokio::task::spawn_blocking(move || app.installer.ask_before(&access).delete)
            .await
            .unwrap_or(true)
    }
}

#[async_trait::async_trait]
impl TaskRouteEnv for AgentsApi {
    async fn linked_owner(&self, access: &AccessContext) -> Result<Option<Uuid>, Response> {
        let cx = DataContext::open(&self.database, access)
            .await
            .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"))?;
        let owner = agents::link_owner(cx.db())
            .await
            .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"))?;
        let _ = cx.commit().await;
        Ok(owner)
    }

    async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
        self.backend.get().await
    }

    async fn log_event(&self, access: &AccessContext, action: &str, metadata: Value) {
        server_log::note(&self.database, access, action, Target::Server, metadata).await;
    }

    async fn check_space(&self, access: &AccessContext, space_id: &str) -> Result<(), SpawnBlock> {
        agent_tasks::check_space(&self.database, access, space_id).await
    }

    async fn plan_task(
        &self,
        access: &AccessContext,
        space_id: &str,
        applies: bool,
        retry: Option<&Retry>,
    ) -> Result<Option<SpawnRoutingPlan>, SpawnBlock> {
        agent_tasks::plan_task(&self.database, access, space_id, applies, retry).await
    }

    async fn link_task(
        &self,
        access: &AccessContext,
        space_id: &str,
        task_ref: &str,
        plan: &SpawnRoutingPlan,
        retry: Option<&Retry>,
    ) {
        // The task already exists, so a failed record is reported and does not undo it.
        if let Err(error) =
            agent_tasks::link_task(&self.database, access, space_id, task_ref, plan, retry).await
        {
            eprintln!("moss-server: agent task model record failed: {error}");
        }
    }

    async fn count_send_back(&self, access: &AccessContext, task_ref: &str) {
        if let Err(error) = agent_tasks::count_send_back(&self.database, access, task_ref).await {
            eprintln!("moss-server: agent task send-back record failed: {error}");
        }
    }

    async fn settle_task(&self, access: &AccessContext, task_ref: &str, verdict: Verdict) {
        if let Err(error) =
            agent_tasks::settle_task(&self.database, access, task_ref, verdict).await
        {
            eprintln!("moss-server: agent task outcome record failed: {error}");
        }
    }

    async fn start_action(
        &self,
        access: &AccessContext,
        action: AgentAction,
        target: Option<(ActionTargetKind, &str)>,
        device_id: Option<Uuid>,
    ) -> Result<Option<Uuid>, Response> {
        self.record_action_start(access, action, target, device_id)
            .await
            .map(Some)
    }

    async fn finish_action(
        &self,
        access: &AccessContext,
        action_id: Option<Uuid>,
        outcome: ActionOutcome,
    ) {
        if let Some(id) = action_id {
            self.record_action_finish(access, id, outcome).await;
        }
    }
}

pub(crate) fn spawn_block_reply(block: SpawnBlock) -> Response {
    let status = match block {
        SpawnBlock::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::CONFLICT,
    };
    err_reply(status, block.message())
}

pub(crate) async fn require_owner(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
) -> Result<Uuid, Response> {
    match env.linked_owner(access).await? {
        None => Err(err_reply(StatusCode::NOT_FOUND, "herdr is not linked")),
        Some(id) if id != access.actor_user_id() => Err(err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        )),
        Some(id) => Ok(id),
    }
}

pub async fn get_task(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path(task_ref): Path<String>,
) -> Response {
    handle_get_task(&AgentsApi::from_accounts(&accounts), &access, &task_ref).await
}

pub async fn delete_task(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(task_ref): Path<String>,
    body: Bytes,
) -> Response {
    handle_delete_task_with_device(
        &AccountsDeleteEnv::from_accounts(&accounts),
        &access,
        &task_ref,
        parse_delete_body(&body),
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub(crate) async fn handle_delete_task_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
    body: Result<DeleteAgentItemBody, ()>,
    device_id: Option<Uuid>,
) -> Response {
    let owner = match require_owner(env, access).await {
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
    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(err) => return overview_error_reply(err),
    };
    let Some(task) = overview.tasks.iter().find(|t| t.reference == task_ref) else {
        return err_reply(StatusCode::NOT_FOUND, "Task not found");
    };
    if task.status == Status::Working || task.agent_running {
        return json_reply(
            StatusCode::CONFLICT,
            json!({
                "error": "Stop this task's agent before deleting it",
                "code": "stop_first",
            }),
        );
    }
    if env.ask_before_delete(access).await && !body.confirmed {
        return json_reply(
            StatusCode::CONFLICT,
            json!({
                "error": "Confirm before deleting this task",
                "code": "confirm_first",
            }),
        );
    }
    let action_id = match env
        .start_action(
            access,
            AgentAction::TaskDelete,
            Some((ActionTargetKind::Task, task_ref)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let result = backend.task_delete(&OwnerId(owner), task_ref).await;
    let outcome = match &result {
        Ok(()) => ActionOutcome::Done,
        Err(err) => backend_action_outcome(err),
    };
    env.finish_action(access, action_id, outcome).await;
    match result {
        Ok(()) => {
            env.log_event(
                access,
                AGENTS_TASK_DELETE,
                json!({ "space_id": task.space.0 }),
            )
            .await;
            json_reply(StatusCode::OK, json!({ "ok": true }))
        }
        Err(BackendError::WrongOwner) => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        ),
        Err(BackendError::NotLinked | BackendError::NotFound) => {
            err_reply(StatusCode::NOT_FOUND, "Task not found")
        }
        Err(BackendError::Down | BackendError::WrongVersion(_)) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        Err(BackendError::Uncertain) => {
            err_reply(StatusCode::GATEWAY_TIMEOUT, DELETE_UNCERTAIN_REPLY)
        }
        Err(BackendError::Refused(_)) => err_reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "herdr could not delete this task",
        ),
    }
}

pub async fn post_space_task(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(id): Path<String>,
    body: Result<Json<CreateAgentTaskBody>, JsonRejection>,
) -> Response {
    handle_post_space_task_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &id,
        body.map(|Json(b)| b).map_err(|_| ()),
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn post_task_send_back(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(task_ref): Path<String>,
    body: Bytes,
) -> Response {
    let parsed: Result<SendBackTaskBody, ()> = if body.iter().all(|b| b.is_ascii_whitespace()) {
        Ok(SendBackTaskBody::default())
    } else {
        serde_json::from_slice::<SendBackTaskBody>(&body).map_err(|_| ())
    };
    handle_post_task_send_back_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &task_ref,
        parsed,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn handle_get_task(api: &AgentsApi, access: &AccessContext, task_ref: &str) -> Response {
    handle_get_task_with(api, access, task_ref).await
}

#[cfg(test)]
pub async fn handle_post_space_task(
    api: &AgentsApi,
    access: &AccessContext,
    space_id: &str,
    body: Result<Json<CreateAgentTaskBody>, JsonRejection>,
) -> Response {
    handle_post_space_task_with(api, access, space_id, body.map(|Json(b)| b).map_err(|_| ())).await
}

#[cfg(test)]
pub async fn handle_post_task_send_back(
    api: &AgentsApi,
    access: &AccessContext,
    task_ref: &str,
    body: Result<SendBackTaskBody, ()>,
) -> Response {
    handle_post_task_send_back_with(api, access, task_ref, body).await
}

pub(crate) async fn handle_get_task_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
) -> Response {
    let owner = match require_owner(env, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let task_ref = task_ref.trim();
    if task_ref.is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Task reference is required");
    }
    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(err) => return overview_error_reply(err),
    };
    if !overview.tasks.iter().any(|t| t.reference == task_ref) {
        return err_reply(StatusCode::NOT_FOUND, "Task not found");
    }

    let detail = match backend.task_show(&OwnerId(owner), task_ref).await {
        Ok(d) => d,
        Err(err) => return task_show_error_reply(err),
    };

    json_reply(
        StatusCode::OK,
        json!({
            "task": {
                "ref": detail.task.reference,
                "title": detail.task.title,
                "space": detail.task.space.0,
                "status": status_word(detail.task.status),
                "status_line": detail.task.status_line,
                "progress": detail.task.progress,
                "needs": detail.task.needs,
                "chat": detail.task.chat.as_ref().map(|c| &c.0),
                "agent_running": detail.task.agent_running,
                "updated_at": secs(detail.task.updated_at),
                "done_at": secs(detail.task.done_at),
                "summary": detail.task.summary,
            },
            "brief": detail.brief,
            "held": detail.held,
            "notes": detail.notes.iter().map(|n| json!({
                "at": secs(n.at),
                "author": n.author,
                "text": n.text,
            })).collect::<Vec<_>>(),
        }),
    )
}

#[cfg(test)]
pub(crate) async fn handle_post_space_task_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    space_id: &str,
    body: Result<CreateAgentTaskBody, ()>,
) -> Response {
    handle_post_space_task_with_device(env, access, space_id, body, None).await
}

pub(crate) async fn handle_post_space_task_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    space_id: &str,
    body: Result<CreateAgentTaskBody, ()>,
    device_id: Option<Uuid>,
) -> Response {
    // Verify linked-account ownership before inspecting the request body so other accounts
    // always receive 403 rather than 400.
    let owner = match require_owner(env, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let Ok(body) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let space_id = space_id.trim();
    if space_id.is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Space id is required");
    }
    let title = body.title.trim();
    if title.is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Task title is required");
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return err_reply(
            StatusCode::BAD_REQUEST,
            &format!("Task title must be at most {MAX_TITLE_CHARS} characters"),
        );
    }
    let brief = body.brief.trim().to_owned();
    if brief.chars().count() > MAX_TEXT_CHARS {
        return err_reply(
            StatusCode::BAD_REQUEST,
            &format!("Task brief must be at most {MAX_TEXT_CHARS} characters"),
        );
    }

    let retry = match (body.retry_of.as_deref().map(str::trim), body.retry_reason) {
        (None, None) => None,
        (Some(task_ref), Some(reason)) if !task_ref.is_empty() => Some(Retry {
            task_ref: task_ref.to_owned(),
            reason,
        }),
        _ => {
            return err_reply(
                StatusCode::BAD_REQUEST,
                "A retry needs both the earlier task and why it failed",
            )
        }
    };

    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(err) => return overview_error_reply(err),
    };
    // Spec §5.2: every write route checks its target against the live overview before calling backend.
    if !overview.spaces.iter().any(|s| s.id.0 == space_id) {
        return err_reply(StatusCode::NOT_FOUND, "Space not found");
    }

    let applies = backend.applies_routing_plan().await;
    let plan = match env
        .plan_task(access, space_id, applies, retry.as_ref())
        .await
    {
        Ok(plan) => plan,
        Err(block) => return spawn_block_reply(block),
    };

    let action_id = match env
        .start_action(
            access,
            AgentAction::TaskAdd,
            Some((ActionTargetKind::Space, space_id)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    let created_ref = match backend
        .task_add(
            &OwnerId(owner),
            &SpaceId(space_id.to_owned()),
            NewTask {
                title: title.to_owned(),
                brief,
                routing: plan.clone(),
            },
        )
        .await
    {
        Ok(r) => r,
        Err(err) => {
            env.finish_action(access, action_id, backend_action_outcome(&err))
                .await;
            return task_add_error_reply(err);
        }
    };
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;
    if let Some(plan) = &plan {
        env.link_task(access, space_id, &created_ref, plan, retry.as_ref())
            .await;
    }

    // Fixed server log entry: short identifiers only, never private title or brief text.
    env.log_event(
        access,
        AGENTS_TASK_ADD,
        json!({ "space_id": space_id, "task_ref": created_ref }),
    )
    .await;

    json_reply(
        StatusCode::OK,
        json!({
            "created": true,
            "ref": created_ref,
            "space": space_id,
        }),
    )
}

#[cfg(test)]
pub(crate) async fn handle_post_task_send_back_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
    body: Result<SendBackTaskBody, ()>,
) -> Response {
    handle_post_task_send_back_with_device(env, access, task_ref, body, None).await
}

pub(crate) async fn handle_post_task_send_back_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
    body: Result<SendBackTaskBody, ()>,
    device_id: Option<Uuid>,
) -> Response {
    // Verify linked-account ownership before inspecting the request body so other accounts
    // always receive 403 rather than 400.
    let owner = match require_owner(env, access).await {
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
        .unwrap_or("")
        .to_owned();
    if comment.chars().count() > MAX_TEXT_CHARS {
        return err_reply(
            StatusCode::BAD_REQUEST,
            &format!("Comment must be at most {MAX_TEXT_CHARS} characters"),
        );
    }

    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(err) => return overview_error_reply(err),
    };
    // Spec §5.2 & §3.1: check target strictly against live overview; Send back is Ready tasks only.
    let Some(task) = overview.tasks.iter().find(|t| t.reference == task_ref) else {
        return err_reply(StatusCode::NOT_FOUND, "Task not found");
    };
    if task.status != Status::Ready {
        return err_reply(StatusCode::CONFLICT, "Only ready tasks can be sent back");
    }
    // Send back puts an agent to work again.
    if let Err(block) = env.check_space(access, &task.space.0).await {
        return spawn_block_reply(block);
    }

    let action_id = match env
        .start_action(
            access,
            AgentAction::TaskSendBack,
            Some((ActionTargetKind::Task, task_ref)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    if let Err(err) = backend
        .task_mutate(&OwnerId(owner), task_ref, TaskChange::SendBack(comment))
        .await
    {
        env.finish_action(access, action_id, backend_action_outcome(&err))
            .await;
        return send_back_error_reply(err);
    }
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;

    // Fixed server log entry: short identifiers only, never private comment text.
    env.count_send_back(access, task_ref).await;
    env.log_event(access, AGENTS_SEND_BACK, json!({ "task_ref": task_ref }))
        .await;

    json_reply(
        StatusCode::OK,
        json!({
            "sent_back": true,
            "ref": task_ref,
        }),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::SystemTime;

    use axum::body::to_bytes;
    use axum::http::Method;
    use axum::routing::{get, post};
    use axum::Router;
    use moss_agent_backend::fake::FakeBackend;
    use moss_agent_backend::{
        ArtifactFile, Ask, AskAnswer, Change, ChatKey, CoordinatorStatus, Health, Machine,
        Overview, Recipe, SendOptions, SendOutcome, Space, Task, TaskDetail, TaskEvidence,
        TaskNote,
    };
    use moss_module_host::manifest::{BlockedReason, RouteChatClass, RouteContentOrigin};
    use portability::secrets::Env;
    use safety_core::auth::SessionCookies;
    use safety_core::db::{Database, RuntimeRole};
    use safety_core::http::Platform;
    use safety_core::origin::TrustedOrigins;
    use safety_core::secret::SecretCipher;
    use tokio_postgres::NoTls;

    use super::*;
    use crate::agents_backend::{AgentBackendHolder, BackendConnector};
    use crate::agents_routes::handle_post_link;
    use crate::app_actions::{execute_call_action, AppActionCaller};
    use crate::route_catalog_shell::build_shipping_catalog;

    pub(crate) struct MemoryTaskEnv {
        owner: Option<Uuid>,
        backend: Option<Arc<dyn AgentBackend>>,
        pub(crate) logs: Mutex<Vec<(String, Value)>>,
    }

    impl MemoryTaskEnv {
        pub(crate) fn linked(owner: Uuid, backend: Arc<dyn AgentBackend>) -> Self {
            Self {
                owner: Some(owner),
                backend: Some(backend),
                logs: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait::async_trait]
    impl TaskRouteEnv for MemoryTaskEnv {
        async fn linked_owner(&self, _access: &AccessContext) -> Result<Option<Uuid>, Response> {
            Ok(self.owner)
        }

        async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
            self.backend.clone()
        }

        async fn log_event(&self, _access: &AccessContext, action: &str, metadata: Value) {
            self.logs
                .lock()
                .unwrap()
                .push((action.to_owned(), metadata));
        }
    }

    /// Wraps `FakeBackend` but hides one space and one task from `overview()` while keeping them
    /// reachable in `task_show`, `task_add`, and `task_mutate`. Proves the route handlers enforce
    /// the live-overview guard themselves before calling the backend.
    pub(crate) struct HiddenFromOverviewBackend {
        pub(crate) inner: Arc<FakeBackend>,
        pub(crate) hidden_space: String,
        pub(crate) hidden_task: String,
        pub(crate) backend_calls: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl AgentBackend for HiddenFromOverviewBackend {
        async fn health(&self) -> Health {
            self.inner.health().await
        }

        async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError> {
            let mut ov = self.inner.overview(owner).await?;
            ov.spaces.retain(|s| s.id.0 != self.hidden_space);
            ov.tasks.retain(|t| t.reference != self.hidden_task);
            Ok(ov)
        }

        async fn chat(
            &self,
            owner: &OwnerId,
            key: &ChatKey,
        ) -> Result<moss_agent_backend::Chat, BackendError> {
            self.inner.chat(owner, key).await
        }

        async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError> {
            self.inner.watch(owner, keys).await
        }

        fn changes(&self) -> tokio::sync::broadcast::Receiver<Change> {
            self.inner.changes()
        }

        async fn send(
            &self,
            owner: &OwnerId,
            key: &ChatKey,
            text: &str,
        ) -> Result<(), BackendError> {
            self.inner.send(owner, key, text).await
        }

        async fn accept(
            &self,
            owner: &OwnerId,
            task: &str,
            comment: Option<&str>,
        ) -> Result<(), BackendError> {
            self.inner.accept(owner, task, comment).await
        }

        async fn task_show(&self, owner: &OwnerId, task: &str) -> Result<TaskDetail, BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.task_show(owner, task).await
        }

        async fn task_add(
            &self,
            owner: &OwnerId,
            space: &SpaceId,
            new: NewTask,
        ) -> Result<String, BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.task_add(owner, space, new).await
        }

        async fn task_mutate(
            &self,
            owner: &OwnerId,
            task: &str,
            change: TaskChange,
        ) -> Result<(), BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.task_mutate(owner, task, change).await
        }

        async fn task_evidence(
            &self,
            owner: &OwnerId,
            task: &str,
        ) -> Result<TaskEvidence, BackendError> {
            self.inner.task_evidence(owner, task).await
        }

        async fn stop(&self, owner: &OwnerId, chat: &ChatKey) -> Result<(), BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.stop(owner, chat).await
        }

        async fn send_with_options(
            &self,
            owner: &OwnerId,
            chat: &ChatKey,
            text: &str,
            options: SendOptions,
        ) -> Result<SendOutcome, BackendError> {
            self.inner
                .send_with_options(owner, chat, text, options)
                .await
        }

        async fn asks(&self, owner: &OwnerId) -> Result<Vec<Ask>, BackendError> {
            self.inner.asks(owner).await
        }

        async fn answer_ask(
            &self,
            owner: &OwnerId,
            ask: &str,
            answer: AskAnswer,
        ) -> Result<(), BackendError> {
            self.inner.answer_ask(owner, ask, answer).await
        }

        async fn set_autopilot(
            &self,
            owner: &OwnerId,
            space: &SpaceId,
            on: bool,
        ) -> Result<(), BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.set_autopilot(owner, space, on).await
        }

        async fn artifact_get(
            &self,
            owner: &OwnerId,
            id: &str,
            version: u32,
        ) -> Result<Recipe, BackendError> {
            self.inner.artifact_get(owner, id, version).await
        }

        async fn artifact_file(
            &self,
            owner: &OwnerId,
            id: &str,
            version: u32,
            name: &str,
        ) -> Result<ArtifactFile, BackendError> {
            self.inner.artifact_file(owner, id, version, name).await
        }

        async fn artifact_reply(
            &self,
            owner: &OwnerId,
            id: &str,
            version: u32,
            text: &str,
            block: Option<&str>,
        ) -> Result<(), BackendError> {
            self.inner
                .artifact_reply(owner, id, version, text, block)
                .await
        }

        async fn task_delete(&self, owner: &OwnerId, task: &str) -> Result<(), BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.task_delete(owner, task).await
        }

        async fn artifact_delete(&self, owner: &OwnerId, id: &str) -> Result<(), BackendError> {
            self.backend_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.artifact_delete(owner, id).await
        }
    }

    pub(crate) async fn read_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    pub(crate) fn sample_overview() -> Overview {
        Overview {
            machines: vec![Machine {
                id: "m:local".into(),
                label: "This server".into(),
                online: true,
            }],
            spaces: vec![
                Space {
                    id: SpaceId("alpha".into()),
                    name: "Alpha".into(),
                    machine: "m:local".into(),
                    coordinator: Some(ChatKey("p:alpha".into())),
                    folder: Some(PathBuf::from("/tmp/alpha")),
                    coordinator_running: true,
                    autopilot: false,
                    status: CoordinatorStatus::Idle,
                },
                Space {
                    id: SpaceId("archived-space".into()),
                    name: "Archived".into(),
                    machine: "m:local".into(),
                    coordinator: None,
                    folder: None,
                    coordinator_running: false,
                    autopilot: false,
                    status: CoordinatorStatus::Offline,
                },
            ],
            tasks: vec![
                Task {
                    reference: "AL-1".into(),
                    title: "Working task".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Working,
                    status_line: Some("Running checks".into()),
                    progress: Some(60),
                    needs: None,
                    chat: Some(ChatKey("AL-1/worker".into())),
                    updated_at: Some(SystemTime::now()),
                    done_at: None,
                    agent_running: true,
                    summary: None,
                },
                Task {
                    reference: "AL-2".into(),
                    title: "Ready task".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Ready,
                    status_line: Some("Reviewed · proof attached".into()),
                    progress: Some(100),
                    needs: None,
                    chat: Some(ChatKey("AL-2/worker".into())),
                    updated_at: Some(SystemTime::now()),
                    done_at: None,
                    agent_running: true,
                    summary: Some("Fixed watering reminder time zone.".into()),
                },
                Task {
                    reference: "GHOST-99".into(),
                    title: "Dropped from live overview".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Ready,
                    status_line: None,
                    progress: Some(100),
                    needs: None,
                    chat: None,
                    updated_at: None,
                    done_at: None,
                    agent_running: false,
                    summary: None,
                },
            ],
            artifacts: vec![],
        }
    }

    #[tokio::test]
    async fn control_1_other_account_gets_403_on_task_read_add_and_send_back() {
        let owner_id = Uuid::new_v4();
        let other_id = Uuid::new_v4();
        let fake = Arc::new(FakeBackend::new(
            OwnerId(owner_id),
            sample_overview(),
            vec![],
        ));
        let env = MemoryTaskEnv::linked(owner_id, fake);
        let acc_other = AccessContext::new(other_id, "phase3-other");

        let (st, _) = read_json(handle_get_task_with(&env, &acc_other, "AL-2").await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // Even an invalid/empty body returns 403 for a non-linked account, never 400.
        let (st, _) =
            read_json(handle_post_space_task_with(&env, &acc_other, "alpha", Err(())).await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_other,
                "alpha",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Unauthorized task".into(),
                    brief: "Must be refused".into(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) =
            read_json(handle_post_task_send_back_with(&env, &acc_other, "AL-2", Err(())).await)
                .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) = read_json(
            handle_post_task_send_back_with(
                &env,
                &acc_other,
                "AL-2",
                Ok(SendBackTaskBody {
                    comment: Some("Unauthorized send back".into()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn control_2_targets_outside_live_overview_are_refused_before_reaching_backend() {
        let owner_id = Uuid::new_v4();
        let inner = Arc::new(FakeBackend::new(
            OwnerId(owner_id),
            sample_overview(),
            vec![],
        ));
        let hidden = Arc::new(HiddenFromOverviewBackend {
            inner,
            hidden_space: "archived-space".into(),
            hidden_task: "GHOST-99".into(),
            backend_calls: AtomicUsize::new(0),
        });
        let env = MemoryTaskEnv::linked(owner_id, hidden.clone());
        let acc_owner = AccessContext::new(owner_id, "phase3-owner");

        // Task GHOST-99 exists in the underlying store as Ready, so without the live-overview
        // guard on the route handler it would succeed. With the guard, it gets 404 and 0 calls.
        let (st, _) = read_json(handle_get_task_with(&env, &acc_owner, "GHOST-99").await).await;
        assert_eq!(st, StatusCode::NOT_FOUND);

        let (st, _) = read_json(
            handle_post_task_send_back_with(
                &env,
                &acc_owner,
                "GHOST-99",
                Ok(SendBackTaskBody {
                    comment: Some("Must not reach backend".into()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);

        // Space `archived-space` exists in the underlying store, so without the live-overview
        // guard `task_add` would create a task in it. With the guard, it gets 404 and 0 calls.
        let (st, _) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_owner,
                "archived-space",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Outside live overview".into(),
                    brief: String::new(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);

        assert_eq!(
            hidden.backend_calls.load(Ordering::SeqCst),
            0,
            "targets outside live overview must never reach backend task_show/task_add/task_mutate"
        );
    }

    #[tokio::test]
    async fn control_3_app_call_action_cannot_reach_new_task_or_send_back_writes() {
        let catalog = build_shipping_catalog().expect("shipping catalog");

        // GET /api/agents/tasks/{task_ref} is a callable outside-content Read.
        let (read_entry, _) = catalog
            .match_request(&Method::GET, "/api/agents/tasks/AL-2")
            .expect("GET /api/agents/tasks/{task_ref} in catalog");
        assert_eq!(read_entry.class, RouteChatClass::Read);
        assert_eq!(read_entry.content, RouteContentOrigin::Outside);

        // Both Phase 3 writes are Blocked with SelfAuthority.
        for path in [
            "/api/agents/spaces/alpha/tasks",
            "/api/agents/tasks/AL-2/send-back",
        ] {
            let (entry, _) = catalog
                .match_request(&Method::POST, path)
                .unwrap_or_else(|| panic!("POST {path} missing from catalog"));
            assert_eq!(entry.class, RouteChatClass::Blocked, "{path}");
            assert_eq!(
                entry.blocked_because,
                Some(BlockedReason::SelfAuthority),
                "{path}"
            );
        }

        let phase6 = [
            (
                Method::POST,
                "/api/agents/tasks/AL-2/change",
                json!({ "kind": "close" }),
            ),
            (Method::POST, "/api/agents/chats/p:alpha/stop", json!({})),
            (
                Method::PUT,
                "/api/agents/spaces/alpha/autopilot",
                json!({ "on": true }),
            ),
        ];
        for (method, path, _) in &phase6 {
            let (entry, _) = catalog
                .match_request(method, path)
                .unwrap_or_else(|| panic!("{method} {path} missing from catalog"));
            assert_eq!(entry.class, RouteChatClass::Blocked, "{path}");
            assert_eq!(
                entry.blocked_because,
                Some(BlockedReason::SelfAuthority),
                "{path}"
            );
        }

        // Execute `app_callAction` against a front-door router carrying live handlers that count
        // hits; neither write may ever reach the front door.
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_add = hits.clone();
        let hits_sb = hits.clone();
        let [hits_change, hits_stop, hits_auto] = [hits.clone(), hits.clone(), hits.clone()];
        let front_door = Router::new()
            .route(
                "/api/agents/spaces/{id}/tasks",
                post(move || {
                    let hits_add = hits_add.clone();
                    async move {
                        hits_add.fetch_add(1, Ordering::SeqCst);
                        Json(json!({ "created": true }))
                    }
                }),
            )
            .route(
                "/api/agents/tasks/{task_ref}/send-back",
                post(move || {
                    let hits_sb = hits_sb.clone();
                    async move {
                        hits_sb.fetch_add(1, Ordering::SeqCst);
                        Json(json!({ "sent_back": true }))
                    }
                }),
            )
            .route(
                "/api/agents/tasks/{task_ref}",
                get(|| async { Json(json!({ "brief": "ok" })) }),
            )
            .route(
                "/api/agents/tasks/{task_ref}/change",
                post(move || async move {
                    hits_change.fetch_add(1, Ordering::SeqCst);
                }),
            )
            .route(
                "/api/agents/chats/{key}/stop",
                post(move || async move {
                    hits_stop.fetch_add(1, Ordering::SeqCst);
                }),
            )
            .route(
                "/api/agents/spaces/{id}/autopilot",
                axum::routing::put(move || async move {
                    hits_auto.fetch_add(1, Ordering::SeqCst);
                }),
            );

        let pool = |role| Database::unconnected("postgres://nobody@127.0.0.1:1/none", role);
        let mut raw_env = Env::new();
        raw_env.insert("NODE_ENV".into(), "test".into());
        let platform = Arc::new(Platform {
            app: pool(RuntimeRole::App),
            auth: pool(RuntimeRole::Auth),
            sessions: SessionCookies::from_env(&raw_env).unwrap(),
            connectors: SecretCipher::connectors(&Env::new()).unwrap(),
            origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
            act_as: Default::default(),
        });
        let lock = Arc::new(std::sync::OnceLock::new());
        let _ = lock.set(front_door);
        let caller = AppActionCaller {
            catalog: Arc::new(std::sync::RwLock::new(catalog)),
            source_pack: None,
            front_door: lock,
            local_origin: "https://localhost:4466".to_owned(),
            local_authority: "localhost:4466".to_owned(),
            platform,
            modules: Arc::new(Mutex::new(None)),
        };

        let actor = AccessContext::new(Uuid::new_v4(), "phase3-call-action");
        let phase3 = [
            (
                Method::POST,
                "/api/agents/spaces/alpha/tasks",
                json!({ "title": "Injected task", "brief": "Should be blocked" }),
            ),
            (
                Method::POST,
                "/api/agents/tasks/AL-2/send-back",
                json!({ "comment": "Injected send-back" }),
            ),
        ];
        for (method, path, payload) in phase3.into_iter().chain(phase6) {
            let outcome = execute_call_action(
                &caller,
                &actor,
                Uuid::new_v4(),
                "turn-phase3",
                &json!({
                    "method": method.as_str(),
                    "path": path,
                    "body": payload,
                }),
                false,
            )
            .await
            .expect_err("app_callAction must refuse a SelfAuthority-blocked write");
            assert_eq!(outcome["ok"], false, "{path}");
            assert_eq!(outcome["error"], "blocked_action", "{path}");
            assert_eq!(outcome["reason"], "self_authority", "{path}");
        }
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "front-door handlers must never be reached via app_callAction"
        );
    }

    #[tokio::test]
    async fn task_add_detail_send_back_validation_and_uncertain_504_behaviour() {
        let owner_id = Uuid::new_v4();
        let fake = Arc::new(FakeBackend::new(
            OwnerId(owner_id),
            sample_overview(),
            vec![],
        ));
        fake.set_task_detail(
            "AL-2",
            "Check reminder timezone math in Perth.",
            false,
            vec![TaskNote {
                at: Some(SystemTime::now()),
                author: Some("builder".into()),
                text: "Added Perth regression test.".into(),
            }],
        );
        let env = MemoryTaskEnv::linked(owner_id, fake.clone());
        let acc_owner = AccessContext::new(owner_id, "phase3-owner");

        // 1. Read task detail.
        let (st, body) = read_json(handle_get_task_with(&env, &acc_owner, "AL-2").await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["task"]["ref"], "AL-2");
        assert_eq!(body["task"]["status"], "ready");
        assert_eq!(body["brief"], "Check reminder timezone math in Perth.");
        assert_eq!(body["held"], false);
        assert_eq!(body["notes"][0]["text"], "Added Perth regression test.");

        // 2. Create a new task: validation limits enforced, valid task lands in To do.
        let (st, _) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_owner,
                "alpha",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "   ".into(),
                    brief: "Missing title".into(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, _) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_owner,
                "alpha",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "x".repeat(MAX_TITLE_CHARS + 1),
                    brief: String::new(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, _) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_owner,
                "alpha",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Valid title".into(),
                    brief: "x".repeat(MAX_TEXT_CHARS + 1),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, created) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_owner,
                "alpha",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Add frost dates to planting calendar".into(),
                    brief: "Cover spring and autumn frost dates.".into(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(created["created"], true);
        let new_ref = created["ref"].as_str().unwrap().to_owned();
        let (st, new_detail) =
            read_json(handle_get_task_with(&env, &acc_owner, &new_ref).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(new_detail["task"]["status"], "todo");
        assert_eq!(
            new_detail["task"]["title"],
            "Add frost dates to planting calendar"
        );
        assert_eq!(new_detail["brief"], "Cover spring and autumn frost dates.");

        // 3. Send back: refused with 409 on non-Ready tasks, succeeds on Ready task and records note.
        let (st, _) = read_json(
            handle_post_task_send_back_with(
                &env,
                &acc_owner,
                "AL-1",
                Ok(SendBackTaskBody {
                    comment: Some("Not ready yet".into()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);

        let (st, sb) = read_json(
            handle_post_task_send_back_with(
                &env,
                &acc_owner,
                "AL-2",
                Ok(SendBackTaskBody {
                    comment: Some("Also verify Lord Howe Island half-hour offset.".into()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(sb["sent_back"], true);

        let (st, after_sb) = read_json(handle_get_task_with(&env, &acc_owner, "AL-2").await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(after_sb["task"]["status"], "working");
        assert!(after_sb["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["text"] == "Also verify Lord Howe Island half-hour offset."));

        // 4. Uncertain replies 504 with exact spec wording.
        fake.fail_next(BackendError::Uncertain);
        let (st, uncertain_body) = read_json(
            handle_post_space_task_with(
                &env,
                &acc_owner,
                "alpha",
                Ok(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Dropped reply".into(),
                    brief: String::new(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(uncertain_body["error"], UNCERTAIN_REPLY);

        // 5. Server log metadata never contains private titles, briefs, or comments.
        let logs = env.logs.lock().unwrap();
        let serialized_logs = serde_json::to_string(&*logs).unwrap();
        assert!(!serialized_logs.contains("frost dates"));
        assert!(!serialized_logs.contains("Lord Howe"));
    }

    struct StaticConnector(Arc<FakeBackend>);

    #[async_trait::async_trait]
    impl BackendConnector for StaticConnector {
        async fn connect(&self, _owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
            Ok(self.0.clone())
        }
    }

    /// Real PostgreSQL Phase 3 route + RLS owner check + server-log verification.
    /// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn agents_phase3_task_routes_postgres_owner_and_audit_checks() {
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
            (owner_id, "Phase3 Owner", true),
            (other_id, "Phase3 Other", false),
        ] {
            root.execute(
                "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
                 VALUES($1, $2, $3, $4, 'active')",
                &[&id, &format!("b1p3-{id}@example.test"), &name, &is_admin],
            )
            .await
            .unwrap();
        }

        let fake = Arc::new(FakeBackend::new(
            OwnerId(owner_id),
            sample_overview(),
            vec![],
        ));
        let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        let api = AgentsApi {
            database: app_db.clone(),
            backend: AgentBackendHolder::with_connector(Arc::new(StaticConnector(fake))),
            queue: None,
        };
        let acc_owner = AccessContext::new(owner_id, "b1p3-owner");
        let acc_other = AccessContext::new(other_id, "b1p3-other");

        let (st, _) = read_json(handle_post_link(&api, &acc_owner).await).await;
        assert_eq!(st, StatusCode::OK);

        // Other account receives 403 through real PostgreSQL RLS link check.
        let (st, _) = read_json(handle_get_task(&api, &acc_other, "AL-2").await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        let (st, _) = read_json(
            handle_post_space_task(
                &api,
                &acc_other,
                "alpha",
                Ok(Json(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Blocked".into(),
                    brief: String::new(),
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        let (st, _) = read_json(
            handle_post_task_send_back(&api, &acc_other, "AL-2", Ok(SendBackTaskBody::default()))
                .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // Linked owner adds a task and sends AL-2 back; server log records fixed sentences only.
        let (st, added) = read_json(
            handle_post_space_task(
                &api,
                &acc_owner,
                "alpha",
                Ok(Json(CreateAgentTaskBody {
                    retry_of: None,
                    retry_reason: None,
                    title: "Secret task title".into(),
                    brief: "Secret brief body".into(),
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(added["ref"].as_str().is_some());

        let (st, _) = read_json(
            handle_post_task_send_back(
                &api,
                &acc_owner,
                "AL-2",
                Ok(SendBackTaskBody {
                    comment: Some("Secret send-back note".into()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let log = crate::activity_settings::read_server_log(&app_db, &acc_owner)
            .await
            .unwrap();
        let texts: Vec<&str> = log["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["text"].as_str())
            .collect();
        assert!(texts.contains(&"Phase3 Owner added an agent task"));
        assert!(texts.contains(&"Phase3 Owner sent an agent task back"));
        let raw_log = serde_json::to_string(&log).unwrap();
        assert!(!raw_log.contains("Secret task title"));
        assert!(!raw_log.contains("Secret brief body"));
        assert!(!raw_log.contains("Secret send-back note"));
    }

    struct DeleteTestEnv {
        owner: Uuid,
        backend: Arc<FakeBackend>,
        ask_before: bool,
    }

    #[async_trait::async_trait]
    impl TaskRouteEnv for DeleteTestEnv {
        async fn linked_owner(&self, _access: &AccessContext) -> Result<Option<Uuid>, Response> {
            Ok(Some(self.owner))
        }
        async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
            Some(self.backend.clone())
        }
        async fn log_event(&self, _access: &AccessContext, _action: &str, _metadata: Value) {}
        async fn ask_before_delete(&self, _access: &AccessContext) -> bool {
            self.ask_before
        }
    }

    /// Spec §9.2 Test 18: delete without `confirmed` deletes nothing while the switch is on,
    /// succeeds when confirmed or when the switch is off, and refuses working tasks with stop_first.
    #[tokio::test]
    async fn test_18_task_delete_respects_ask_before_switch_stop_first_and_uncertain() {
        let owner = Uuid::new_v4();
        let access = AccessContext::new(owner, "del-owner");
        let other = AccessContext::new(Uuid::new_v4(), "del-other");
        let mut overview = Overview {
            machines: vec![],
            spaces: vec![Space {
                id: SpaceId("alpha".into()),
                name: "Alpha".into(),
                machine: "m1".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: None,
                coordinator_running: false,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            }],
            tasks: vec![
                Task {
                    reference: "AL-1".into(),
                    title: "Idle task".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::ToDo,
                    status_line: None,
                    progress: None,
                    needs: None,
                    chat: Some(ChatKey("AL-1/worker".into())),
                    agent_running: false,
                    updated_at: None,
                    done_at: None,
                    summary: None,
                },
                Task {
                    reference: "AL-2".into(),
                    title: "Working task".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Working,
                    status_line: None,
                    progress: None,
                    needs: None,
                    chat: Some(ChatKey("AL-2/worker".into())),
                    agent_running: true,
                    updated_at: None,
                    done_at: None,
                    summary: None,
                },
                Task {
                    reference: "AL-3".into(),
                    title: "Second idle task".into(),
                    space: SpaceId("alpha".into()),
                    status: Status::Done,
                    status_line: None,
                    progress: None,
                    needs: None,
                    chat: None,
                    agent_running: false,
                    updated_at: None,
                    done_at: None,
                    summary: None,
                },
            ],
            artifacts: vec![],
        };
        let fake = Arc::new(FakeBackend::new(OwnerId(owner), overview.clone(), vec![]));
        let env_on = DeleteTestEnv {
            owner,
            backend: fake.clone(),
            ask_before: true,
        };

        // Other account gets 403.
        let (st, _) = read_json(
            handle_delete_task_with_device(
                &env_on,
                &other,
                "AL-1",
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert!(fake.deleted_tasks().is_empty());

        // Working task gets 409 stop_first even with confirmed: true.
        let (st, body) = read_json(
            handle_delete_task_with_device(
                &env_on,
                &access,
                "AL-2",
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(body["code"], "stop_first");
        assert!(fake.deleted_tasks().is_empty());

        // Switch on + unconfirmed -> 409 confirm_first, nothing deleted.
        let (st, body) = read_json(
            handle_delete_task_with_device(
                &env_on,
                &access,
                "AL-1",
                Ok(DeleteAgentItemBody { confirmed: false }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(body["code"], "confirm_first");
        assert!(fake.deleted_tasks().is_empty());

        // Uncertain -> 504 with exact spec message, never repeated.
        fake.fail_next(BackendError::Uncertain);
        let (st, body) = read_json(
            handle_delete_task_with_device(
                &env_on,
                &access,
                "AL-1",
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(body["error"], DELETE_UNCERTAIN_REPLY);
        assert!(fake.deleted_tasks().is_empty());

        // Switch on + confirmed -> 200 and deleted.
        let (st, _) = read_json(
            handle_delete_task_with_device(
                &env_on,
                &access,
                "AL-1",
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(fake.deleted_tasks(), vec!["AL-1"]);

        // Switch off + unconfirmed -> 200 and deleted without confirmation.
        let env_off = DeleteTestEnv {
            owner,
            backend: fake.clone(),
            ask_before: false,
        };
        let (st, _) = read_json(
            handle_delete_task_with_device(
                &env_off,
                &access,
                "AL-3",
                Ok(DeleteAgentItemBody { confirmed: false }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(fake.deleted_tasks(), vec!["AL-1", "AL-3"]);
        let _ = &mut overview;
    }
}
