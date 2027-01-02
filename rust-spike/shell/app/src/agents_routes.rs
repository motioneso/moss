//! Stage 1 P3 & P4 agent routes and the server-only recovery unlink command:
//! - `GET /api/agents/link`                 — any signed-in account
//! - `POST /api/agents/link`                — admin, only while unlinked
//! - `GET /api/agents/overview`             — linked account only
//! - `PUT /api/agents/spaces/{id}`          — linked account only
//! - `GET /api/agents/threads/{id}/messages` — linked account only
//! - `POST /api/agents/import`              — linked admin only
//! - `POST /api/agents/import/pause`        — linked admin only
//! - `POST /api/agents/import/resume`       — linked admin only
//! - `GET /api/agents/import`               — linked account only (run state & counts)
//! - `GET /api/agents/import/exports`       — linked account only (per-space export file preview)
//! - `moss-server agents unlink`            — recovery CLI only

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{rejection::JsonRejection, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{SecondsFormat, Utc};
use moss_agent_backend::{BackendError, Health, Overview, OwnerId, Status};
use moss_chat_store::agents::{
    self, ActionOutcome, ActionTargetKind, AgentAction, AgentImportRun, AgentSpace, DispatchMode,
    ImportState, BACKEND_HERDR_SERVICE,
};
use moss_host_jobs::{agents_export_file, agents_import};
use moss_network::config::Config;
use moss_network::instance;
use moss_platform_jobs::Queue;
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use safety_core::devices::{self, Level, Talker};
use safety_core::server_log::{self, Target};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_postgres::error::SqlState;
use uuid::Uuid;

use crate::agents_backend::AgentBackendHolder;
use crate::module_ai::agent_tasks::{self, RoutingPatch};
use crate::{Accounts, HOST_JOBS};

#[derive(Clone)]
pub struct AgentsApi {
    pub database: Database,
    pub backend: AgentBackendHolder,
    pub queue: Option<Arc<Queue>>,
}

impl AgentsApi {
    pub(crate) fn from_accounts(accounts: &Accounts) -> Self {
        Self {
            database: accounts.platform.app.clone(),
            backend: accounts.agents.clone(),
            queue: HOST_JOBS.get().cloned(),
        }
    }

    /// Writes a `started` row to `app.agent_action_log` before a write runs. If this write fails,
    /// the handler must return the 503 reply and never call the backend.
    pub(crate) async fn record_action_start(
        &self,
        access: &AccessContext,
        action: AgentAction,
        target: Option<(ActionTargetKind, &str)>,
        device_id: Option<Uuid>,
    ) -> Result<Uuid, Response> {
        let unavailable = || {
            err_reply(
                StatusCode::SERVICE_UNAVAILABLE,
                "Could not record this action. Nothing was done",
            )
        };
        let Ok(cx) = DataContext::open(&self.database, access).await else {
            return Err(unavailable());
        };
        let Ok(id) = agents::start_action(cx.db(), action, target, device_id).await else {
            return Err(unavailable());
        };
        if cx.commit().await.is_err() {
            return Err(unavailable());
        }
        Ok(id)
    }

    /// Updates a `started` row to `done`, `failed`, or `unknown`. If this second write fails,
    /// the row stays `started`, which Activity displays as "Result not recorded".
    pub(crate) async fn record_action_finish(
        &self,
        access: &AccessContext,
        action_id: Uuid,
        outcome: ActionOutcome,
    ) {
        if let Ok(cx) = DataContext::open(&self.database, access).await {
            if agents::finish_action(cx.db(), action_id, outcome)
                .await
                .is_ok()
            {
                let _ = cx.commit().await;
            }
        }
    }
}

pub(crate) fn backend_action_outcome(err: &BackendError) -> ActionOutcome {
    match err {
        BackendError::Uncertain => ActionOutcome::Unknown,
        _ => ActionOutcome::Failed,
    }
}

pub(crate) fn json_reply(status: StatusCode, body: Value) -> Response {
    let mut reply = (status, Json(body)).into_response();
    reply.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("cache-control header"),
    );
    reply
}

pub(crate) fn err_reply(status: StatusCode, message: &str) -> Response {
    json_reply(status, json!({ "error": message }))
}

pub(crate) fn secs(t: Option<SystemTime>) -> Value {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| json!(d.as_secs()))
        .unwrap_or(Value::Null)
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

pub(crate) fn health_json(health: &Health) -> Value {
    match health {
        Health::Up { version } => json!({ "state": "up", "version": version }),
        Health::Down { since } => json!({ "state": "down", "since": secs(Some(*since)) }),
        Health::WrongVersion { found } => json!({ "state": "wrong_version", "found": found }),
    }
}

fn overview_payload(
    overview: &Overview,
    health: &Health,
    stored: &HashMap<String, (bool, DispatchMode)>,
) -> Value {
    json!({
        "reachable": true,
        "health": health_json(health),
        "machines": overview.machines.iter().map(|m| json!({
            "id": m.id,
            "label": m.label,
            "online": m.online,
        })).collect::<Vec<_>>(),
        "spaces": overview.spaces.iter().map(|s| {
            let (learn_facts, dispatch_mode) = stored
                .get(&s.id.0)
                .copied()
                .unwrap_or((false, DispatchMode::Off));
            json!({
                "id": s.id.0,
                "name": s.name,
                "machine": s.machine,
                "coordinator": s.coordinator.as_ref().map(|c| &c.0),
                "folder": s.folder,
                "coordinator_running": s.coordinator_running,
                "autopilot": s.autopilot,
                "learn_facts": learn_facts,
                "dispatch_mode": dispatch_mode.as_str(),
            })
        }).collect::<Vec<_>>(),
        "tasks": overview.tasks.iter().map(|t| json!({
            "ref": t.reference,
            "title": t.title,
            "space": t.space.0,
            "status": status_word(t.status),
            "status_line": t.status_line,
            "progress": t.progress,
            "needs": t.needs,
            "chat": t.chat.as_ref().map(|c| &c.0),
            "updated_at": secs(t.updated_at),
            "done_at": secs(t.done_at),
            "agent_running": t.agent_running,
            "summary": t.summary,
        })).collect::<Vec<_>>(),
        "artifacts": overview.artifacts.iter().map(|a| json!({
            "id": a.id,
            "title": a.title,
            "space": a.space.0,
            "at": secs(Some(a.at)),
            "by": a.by,
            "version": a.version,
        })).collect::<Vec<_>>(),
    })
}

fn offline_overview_payload(spaces: &[AgentSpace], health: &Health) -> Value {
    json!({
        "reachable": false,
        "health": health_json(health),
        "machines": [],
        "spaces": spaces.iter().map(|s| json!({
            "id": s.space_id,
            "name": s.name,
            "machine": Value::Null,
            "coordinator": Value::Null,
            "folder": Value::Null,
            "coordinator_running": false,
            "autopilot": false,
            "learn_facts": s.learn_facts,
            "dispatch_mode": s.dispatch_mode.as_str(),
        })).collect::<Vec<_>>(),
        "tasks": [],
        "artifacts": [],
    })
}

async fn user_display_name(cx: &DataContext, user_id: Uuid) -> Result<String, Response> {
    let row = cx
        .db()
        .query_opt("SELECT name FROM app.get_user_by_id($1::uuid)", &[&user_id])
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"))?;
    Ok(row
        .and_then(|r| r.get::<_, Option<String>>(0))
        .unwrap_or_default())
}

async fn actor_is_admin(cx: &DataContext) -> Result<bool, Response> {
    let row = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"))?;
    Ok(row.get(0))
}

pub(crate) async fn require_linked_owner(
    database: &Database,
    access: &AccessContext,
) -> Result<Uuid, Response> {
    let cx = DataContext::open(database, access)
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"))?;
    let owner = agents::link_owner(cx.db())
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"))?;
    let _ = cx.commit().await;
    match owner {
        None => Err(err_reply(StatusCode::NOT_FOUND, "herdr is not linked")),
        Some(id) if id != access.actor_user_id() => Err(err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        )),
        Some(id) => Ok(id),
    }
}

pub async fn get_link(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
) -> Response {
    let Ok(level) =
        devices::device_level(&accounts.platform, &headers, access.actor_user_id()).await
    else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    handle_get_link_for_level(&AgentsApi::from_accounts(&accounts), &access, level).await
}

pub async fn post_link(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
) -> Response {
    handle_post_link_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn get_overview(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
) -> Response {
    let Ok(level) =
        devices::device_level(&accounts.platform, &headers, access.actor_user_id()).await
    else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    handle_get_overview_for_level(&AgentsApi::from_accounts(&accounts), &access, level).await
}

#[derive(Default, Deserialize)]
pub struct UpdateSpaceBody {
    learn_facts: Option<bool>,
    #[serde(rename = "dispatchMode", alias = "dispatch_mode")]
    dispatch_mode: Option<String>,
    #[serde(flatten)]
    routing: RoutingPatch,
    /// Anything else in the body, which refuses the request.
    #[serde(flatten)]
    unknown: HashMap<String, Value>,
}

pub async fn put_space(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(id): Path<String>,
    body: Result<Json<UpdateSpaceBody>, JsonRejection>,
) -> Response {
    handle_put_space_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &id,
        body,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn get_thread_messages(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<String>,
) -> Response {
    handle_get_thread_messages(&AgentsApi::from_accounts(&accounts), &access, &id).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartImportBody {
    pub import_notes: bool,
}

pub async fn post_import(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    body: Result<Json<StartImportBody>, JsonRejection>,
) -> Response {
    handle_post_import_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        body,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn post_import_pause(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
) -> Response {
    handle_post_import_pause_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn post_import_resume(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
) -> Response {
    handle_post_import_resume_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub async fn get_import(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    handle_get_import(&AgentsApi::from_accounts(&accounts), &access).await
}

pub async fn get_import_exports(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    handle_get_import_exports(&AgentsApi::from_accounts(&accounts), &access).await
}

const IMPORT_ENQUEUE_GRACE: Duration = Duration::from_secs(10);

fn recent_import_enqueues() -> &'static Mutex<HashMap<Uuid, Instant>> {
    static MAP: OnceLock<Mutex<HashMap<Uuid, Instant>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn note_import_enqueued(run_id: Uuid) {
    let now = Instant::now();
    if let Ok(mut map) = recent_import_enqueues().lock() {
        map.retain(|_, at| now.saturating_duration_since(*at) < IMPORT_ENQUEUE_GRACE);
        map.insert(run_id, now);
    }
}

fn was_recently_enqueued(run_id: Uuid) -> bool {
    let now = Instant::now();
    recent_import_enqueues()
        .lock()
        .ok()
        .and_then(|map| map.get(&run_id).copied())
        .is_some_and(|at| now.saturating_duration_since(at) < IMPORT_ENQUEUE_GRACE)
}

/// If a run is marked `running` in `app.agent_import_runs` but its `agents.import` job is no
/// longer `pending` or `running` in `moss_queue.jobs` (for example after a lease timeout,
/// crash, or rejected payload), transition it to `failed` with a visible reason so it never
/// hangs forever at `Running` or permanently blocks new imports with `409`.
async fn reconcile_stranded_import_run(
    cx: &DataContext,
    run: AgentImportRun,
    has_queue: bool,
) -> AgentImportRun {
    if !has_queue || run.state != ImportState::Running {
        return run;
    }
    let run_id_str = run.id.to_string();
    if cx
        .db()
        .batch_execute("SAVEPOINT agents_import_reconcile")
        .await
        .is_err()
    {
        return run;
    }
    let rows = match cx
        .db()
        .query(
            "SELECT state, failure_code \
             FROM moss_queue.jobs \
             WHERE queue = $1 \
               AND payload -> 'params' ->> 'runId' = $2 \
             ORDER BY finished_at DESC NULLS FIRST, run_at DESC",
            &[&agents_import::AGENTS_IMPORT, &run_id_str],
        )
        .await
    {
        Ok(rows) => {
            let _ = cx
                .db()
                .batch_execute("RELEASE SAVEPOINT agents_import_reconcile")
                .await;
            rows
        }
        Err(_) => {
            let _ = cx
                .db()
                .batch_execute(
                    "ROLLBACK TO SAVEPOINT agents_import_reconcile; \
                     RELEASE SAVEPOINT agents_import_reconcile",
                )
                .await;
            return run;
        }
    };

    if rows.iter().any(|r| {
        let state: &str = r.get(0);
        state == "pending" || state == "running"
    }) {
        return run;
    }

    if was_recently_enqueued(run.id) {
        return run;
    }

    let failed_row = rows.iter().find(|r| {
        let state: &str = r.get(0);
        state == "failed" || state == "cancelled"
    });
    let reason = if let Some(row) = failed_row {
        let code: Option<String> = row.get(1);
        match code.as_deref() {
            Some("lease-expired") => {
                "Import timed out or was interrupted before finishing. Start a new import."
            }
            Some("invalid-payload") => "Import job payload was invalid. Start a new import.",
            _ => "Import job stopped unexpectedly. Start a new import.",
        }
    } else if Utc::now().signed_duration_since(run.started_at) >= chrono::Duration::seconds(10) {
        "Import job ended before finishing. Start a new import."
    } else {
        return run;
    };

    let mut counts = match run.counts.clone() {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    counts.insert("error".into(), json!(reason));
    let counts_value = Value::Object(counts);
    match agents::finish_import_run(cx.db(), run.id, ImportState::Failed, &counts_value).await {
        Ok(Some(updated)) => updated,
        Ok(None) => agents::get_import_run(cx.db(), run.id)
            .await
            .ok()
            .flatten()
            .unwrap_or(run),
        Err(_) => run,
    }
}

fn import_run_json(run: &AgentImportRun) -> Value {
    json!({
        "id": run.id.to_string(),
        "state": run.state.as_str(),
        "import_notes": run.import_notes,
        "counts": run.counts,
        "started_at": run.started_at.to_rfc3339_opts(SecondsFormat::Millis, true),
        "finished_at": run.finished_at.map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true)),
    })
}

pub async fn handle_get_thread_messages(
    api: &AgentsApi,
    access: &AccessContext,
    thread_id_raw: &str,
) -> Response {
    if let Err(reply) = require_linked_owner(&api.database, access).await {
        return reply;
    }
    let Ok(thread_id) = Uuid::parse_str(thread_id_raw) else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid thread id");
    };
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Ok(messages) = agents::list_thread_messages(cx.db(), thread_id).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let _ = cx.commit().await;
    let Some(messages) = messages else {
        return err_reply(StatusCode::NOT_FOUND, "Agent thread not found");
    };
    json_reply(
        StatusCode::OK,
        json!({
            "thread_id": thread_id.to_string(),
            "messages": messages.iter().map(|m| json!({
                "id": m.id.to_string(),
                "role": match m.role {
                    moss_chat_store::Role::User => "user",
                    moss_chat_store::Role::Assistant => "assistant",
                },
                "sender": m.sender.as_str(),
                "body": m.body,
                "created_at": m.created_at.to_rfc3339_opts(SecondsFormat::Millis, true),
            })).collect::<Vec<_>>(),
        }),
    )
}

#[cfg(test)]
pub async fn handle_post_import(
    api: &AgentsApi,
    access: &AccessContext,
    body: Result<Json<StartImportBody>, JsonRejection>,
) -> Response {
    handle_post_import_with_device(api, access, body, None).await
}

pub async fn handle_post_import_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    body: Result<Json<StartImportBody>, JsonRejection>,
    device_id: Option<Uuid>,
) -> Response {
    let Ok(Json(body)) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let Some(queue) = api.queue.as_ref() else {
        return err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "Background jobs unavailable",
        );
    };
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    match actor_is_admin(&cx).await {
        Ok(true) => {}
        Ok(false) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Instance admin permission is required",
            );
        }
        Err(reply) => return reply,
    }
    if let Ok(Some(existing)) = agents::latest_import_run(cx.db()).await {
        let existing = reconcile_stranded_import_run(&cx, existing, api.queue.is_some()).await;
        if matches!(existing.state, ImportState::Running | ImportState::Paused) {
            let _ = cx.commit().await;
            return json_reply(
                StatusCode::CONFLICT,
                json!({
                    "error": "An import run is already active",
                    "run": import_run_json(&existing),
                }),
            );
        }
    }
    let _ = cx.commit().await;

    let action_id = match api
        .record_action_start(access, AgentAction::ImportStart, None, device_id)
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    let Ok(cx) = DataContext::open(&api.database, access).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let run = match agents::create_import_run(cx.db(), body.import_notes).await {
        Ok(row) => row,
        Err(err) if err.code() == Some(&SqlState::UNIQUE_VIOLATION) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(StatusCode::CONFLICT, "An import run is already active");
        }
        Err(_) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
        }
    };
    if server_log::record(
        &cx,
        server_log::AGENTS_IMPORT,
        Target::Server,
        json!({
            "action": "start",
            "import_notes": body.import_notes,
        }),
    )
    .await
    .is_err()
    {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }
    note_import_enqueued(run.id);
    if cx.commit().await.is_err() {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }
    if agents_import::enqueue_import(queue, owner, run.id)
        .await
        .is_err()
    {
        if let Ok(fail_cx) = DataContext::open(&api.database, access).await {
            let _ = agents::finish_import_run(
                fail_cx.db(),
                run.id,
                ImportState::Failed,
                &json!({ "error": "Could not schedule the import. Try again." }),
            )
            .await;
            let _ = fail_cx.commit().await;
        }
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Could not schedule import");
    }
    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;
    json_reply(
        StatusCode::ACCEPTED,
        json!({ "run": import_run_json(&run) }),
    )
}

#[cfg(test)]
pub async fn handle_post_import_pause(api: &AgentsApi, access: &AccessContext) -> Response {
    handle_post_import_pause_with_device(api, access, None).await
}

pub async fn handle_post_import_pause_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    device_id: Option<Uuid>,
) -> Response {
    if let Err(reply) = require_linked_owner(&api.database, access).await {
        return reply;
    }
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    match actor_is_admin(&cx).await {
        Ok(true) => {}
        Ok(false) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Instance admin permission is required",
            );
        }
        Err(reply) => return reply,
    }
    let has_running = matches!(
        agents::latest_import_run(cx.db()).await,
        Ok(Some(ref r)) if r.state == ImportState::Running
    );
    let _ = cx.commit().await;
    if !has_running {
        return err_reply(StatusCode::CONFLICT, "No running import to pause");
    }

    let action_id = match api
        .record_action_start(access, AgentAction::ImportPause, None, device_id)
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    let Ok(cx) = DataContext::open(&api.database, access).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Ok(paused) = agents::pause_latest_import_run(cx.db()).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Some(run) = paused else {
        let _ = cx.commit().await;
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::CONFLICT, "No running import to pause");
    };
    if server_log::record(
        &cx,
        server_log::AGENTS_IMPORT,
        Target::Server,
        json!({ "action": "pause" }),
    )
    .await
    .is_err()
    {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }
    if cx.commit().await.is_err() {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }
    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;
    json_reply(StatusCode::OK, json!({ "run": import_run_json(&run) }))
}

#[cfg(test)]
pub async fn handle_post_import_resume(api: &AgentsApi, access: &AccessContext) -> Response {
    handle_post_import_resume_with_device(api, access, None).await
}

pub async fn handle_post_import_resume_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    device_id: Option<Uuid>,
) -> Response {
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let Some(queue) = api.queue.as_ref() else {
        return err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "Background jobs unavailable",
        );
    };
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    match actor_is_admin(&cx).await {
        Ok(true) => {}
        Ok(false) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Instance admin permission is required",
            );
        }
        Err(reply) => return reply,
    }
    let has_paused = matches!(
        agents::latest_import_run(cx.db()).await,
        Ok(Some(ref r)) if r.state == ImportState::Paused
    );
    let _ = cx.commit().await;
    if !has_paused {
        return err_reply(StatusCode::CONFLICT, "No paused import to resume");
    }

    let action_id = match api
        .record_action_start(access, AgentAction::ImportResume, None, device_id)
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    let Ok(cx) = DataContext::open(&api.database, access).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Ok(resumed) = agents::resume_latest_import_run(cx.db()).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Some(run) = resumed else {
        let _ = cx.commit().await;
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::CONFLICT, "No paused import to resume");
    };
    if server_log::record(
        &cx,
        server_log::AGENTS_IMPORT,
        Target::Server,
        json!({ "action": "resume" }),
    )
    .await
    .is_err()
    {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }
    note_import_enqueued(run.id);
    if cx.commit().await.is_err() {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }
    if agents_import::enqueue_import(queue, owner, run.id)
        .await
        .is_err()
    {
        if let Ok(rollback_cx) = DataContext::open(&api.database, access).await {
            let _ = agents::pause_import_run_by_id(rollback_cx.db(), run.id).await;
            let _ = rollback_cx.commit().await;
        }
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Could not schedule import");
    }
    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;
    json_reply(StatusCode::OK, json!({ "run": import_run_json(&run) }))
}

pub async fn handle_get_import(api: &AgentsApi, access: &AccessContext) -> Response {
    if let Err(reply) = require_linked_owner(&api.database, access).await {
        return reply;
    }
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Ok(run) = agents::latest_import_run(cx.db()).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let run = match run {
        Some(r) => Some(reconcile_stranded_import_run(&cx, r, api.queue.is_some()).await),
        None => None,
    };
    let _ = cx.commit().await;
    json_reply(
        StatusCode::OK,
        json!({ "run": run.as_ref().map(import_run_json) }),
    )
}

pub async fn handle_get_import_exports(api: &AgentsApi, access: &AccessContext) -> Response {
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let mut exports = Vec::new();
    if let Some(backend) = api.backend.get().await {
        if let Ok(overview) = backend.overview(&OwnerId(owner)).await {
            let spaces: Vec<(String, String, Option<PathBuf>)> = overview
                .spaces
                .into_iter()
                .map(|s| (s.id.0, s.name, s.folder))
                .collect();
            if let Ok(scanned) = tokio::task::spawn_blocking(move || {
                spaces
                    .into_iter()
                    .map(|(space_id, name, folder)| {
                        let Some(dir) = folder else {
                            return json!({
                                "space_id": space_id,
                                "name": name,
                                "status": agents_import::EXPORT_NOT_READABLE,
                                "chats": 0,
                                "turns": 0,
                                "notes": 0,
                            });
                        };
                        match agents_export_file::read_export_file_capped(&dir) {
                            Ok(None) => json!({
                                "space_id": space_id,
                                "name": name,
                                "status": agents_import::EXPORT_NOT_FOUND,
                                "chats": 0,
                                "turns": 0,
                                "notes": 0,
                            }),
                            Ok(Some(bytes)) => {
                                match agents_export_file::parse_export(&bytes, &space_id) {
                                    Ok(parsed) => json!({
                                        "space_id": space_id,
                                        "name": name,
                                        "status": "found",
                                        "chats": parsed.chats.len(),
                                        "turns": parsed.turns.len(),
                                        "notes": parsed.notes.len(),
                                    }),
                                    Err(_) => json!({
                                        "space_id": space_id,
                                        "name": name,
                                        "status": agents_import::EXPORT_INVALID,
                                        "chats": 0,
                                        "turns": 0,
                                        "notes": 0,
                                    }),
                                }
                            }
                            Err(_) => json!({
                                "space_id": space_id,
                                "name": name,
                                "status": agents_import::EXPORT_INVALID,
                                "chats": 0,
                                "turns": 0,
                                "notes": 0,
                            }),
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .await
            {
                exports = scanned;
            }
        }
    }

    json_reply(StatusCode::OK, json!({ "exports": exports }))
}

#[cfg(test)]
pub async fn handle_get_link(api: &AgentsApi, access: &AccessContext) -> Response {
    handle_get_link_for_level(api, access, Level::Talk).await
}

pub async fn handle_get_link_for_level(
    api: &AgentsApi,
    access: &AccessContext,
    level: Level,
) -> Response {
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let Ok(owner) = agents::link_owner(cx.db()).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let is_admin = match actor_is_admin(&cx).await {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let Some(owner_id) = owner else {
        let _ = cx.commit().await;
        return json_reply(
            StatusCode::OK,
            json!({
                "linked": false,
                "linked_account_name": Value::Null,
                "is_linked_account": false,
                "is_admin": is_admin,
                "can_link": is_admin,
                "level": level.as_str(),
                "health": { "state": "unlinked" },
            }),
        );
    };
    let linked_name = match user_display_name(&cx, owner_id).await {
        Ok(name) => name,
        Err(reply) => return reply,
    };
    let _ = cx.commit().await;
    let health = api.backend.health_when_linked().await;
    json_reply(
        StatusCode::OK,
        json!({
            "linked": true,
            "linked_account_name": linked_name,
            "is_linked_account": owner_id == access.actor_user_id(),
            "is_admin": is_admin,
            "can_link": false,
            "level": level.as_str(),
            "health": health_json(&health),
        }),
    )
}

#[cfg(test)]
pub async fn handle_post_link(api: &AgentsApi, access: &AccessContext) -> Response {
    handle_post_link_with_device(api, access, None).await
}

pub async fn handle_post_link_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    device_id: Option<Uuid>,
) -> Response {
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    match actor_is_admin(&cx).await {
        Ok(true) => {}
        Ok(false) => {
            return err_reply(
                StatusCode::FORBIDDEN,
                "Instance admin permission is required",
            );
        }
        Err(reply) => return reply,
    }
    match agents::link_owner(cx.db()).await {
        Ok(Some(_)) => {
            return err_reply(
                StatusCode::CONFLICT,
                "herdr is already linked to an account",
            );
        }
        Ok(None) => {}
        Err(_) => return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable"),
    }
    if cx.commit().await.is_err() {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }

    let action_id = match api
        .record_action_start(access, AgentAction::Link, None, device_id)
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    let actor = OwnerId(access.actor_user_id());
    let backend = match api.backend.connect_for(actor).await {
        Ok(b) => b,
        Err(err) => {
            api.record_action_finish(access, action_id, backend_action_outcome(&err))
                .await;
            return match err {
                BackendError::Down => err_reply(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "herdr service is not reachable",
                ),
                BackendError::WrongVersion(found) => err_reply(
                    StatusCode::BAD_GATEWAY,
                    &format!("Unsupported herdr service version {found}"),
                ),
                BackendError::Refused(_) => {
                    safety_core::diag::step("agents", "link_refused");
                    err_reply(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "herdr service refused the connection",
                    )
                }
                _ => err_reply(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Could not connect to herdr service",
                ),
            };
        }
    };

    let version = match backend.health().await {
        Health::Up { version } => version,
        Health::WrongVersion { found } => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(
                StatusCode::BAD_GATEWAY,
                &format!("Unsupported herdr service version {found}"),
            );
        }
        Health::Down { .. } => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(
                StatusCode::SERVICE_UNAVAILABLE,
                "herdr service is not reachable",
            );
        }
    };

    let initial_overview = backend.overview(&actor).await.ok();

    let Ok(cx) = DataContext::open(&api.database, access).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    match actor_is_admin(&cx).await {
        Ok(true) => {}
        Ok(false) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(
                StatusCode::FORBIDDEN,
                "Instance admin permission is required",
            );
        }
        Err(reply) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return reply;
        }
    }
    let link = match agents::link(cx.db(), BACKEND_HERDR_SERVICE, &version).await {
        Ok(row) => row,
        Err(err) if err.code() == Some(&SqlState::UNIQUE_VIOLATION) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(
                StatusCode::CONFLICT,
                "herdr is already linked to an account",
            );
        }
        Err(_) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
        }
    };

    if let Some(ov) = &initial_overview {
        for space in &ov.spaces {
            if agents::upsert_space(cx.db(), &space.id.0, &space.name)
                .await
                .is_err()
            {
                api.record_action_finish(access, action_id, ActionOutcome::Failed)
                    .await;
                return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
            }
        }
    }

    let account_name = match user_display_name(&cx, access.actor_user_id()).await {
        Ok(name) => name,
        Err(reply) => {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return reply;
        }
    };
    let Ok(main_thread) = moss_chat_store::ensure_main(cx.db()).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    };
    let notice_id = Uuid::new_v4();
    let notice_body = agents::link_notice_text(&account_name, &link);
    let notice_origin = agents::link_notice_origin(&link);
    if moss_chat_store::insert_assistant_message(
        cx.db(),
        main_thread,
        notice_id,
        &notice_body,
        Some(&notice_origin),
        None,
    )
    .await
    .is_err()
    {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }

    if server_log::record(
        &cx,
        server_log::AGENTS_LINK,
        Target::Server,
        json!({
            "backend": link.backend,
            "version": link.backend_version,
        }),
    )
    .await
    .is_err()
    {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }

    if cx.commit().await.is_err() {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");
    }

    api.backend.set(backend).await;
    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;
    safety_core::diag::step("agents", "linked");

    json_reply(
        StatusCode::OK,
        json!({
            "linked": true,
            "linked_account_name": account_name,
            "is_linked_account": true,
            "can_link": false,
            "health": { "state": "up", "version": version },
            "notice_message_id": notice_id.to_string(),
        }),
    )
}

/// Adds each space's AI rules, or `null` for a space without any.
fn with_routing(mut payload: Value, routing: &HashMap<String, Value>) -> Value {
    for space in payload["spaces"].as_array_mut().into_iter().flatten() {
        let rules = space["id"].as_str().and_then(|id| routing.get(id));
        space["routing"] = rules.cloned().unwrap_or(Value::Null);
    }
    payload
}

pub(crate) async fn load_overview_value(
    api: &AgentsApi,
    access: &AccessContext,
    owner: Uuid,
) -> Result<Value, Response> {
    if let Some(backend) = api.backend.get().await {
        match backend.overview(&OwnerId(owner)).await {
            Ok(overview) => {
                let health = backend.health().await;
                let Ok(cx) = DataContext::open(&api.database, access).await else {
                    return Err(err_reply(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "Agents unavailable",
                    ));
                };
                for space in &overview.spaces {
                    if agents::upsert_space(cx.db(), &space.id.0, &space.name)
                        .await
                        .is_err()
                    {
                        return Err(err_reply(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "Agents unavailable",
                        ));
                    }
                }
                let Ok(stored) = agents::spaces(cx.db()).await else {
                    return Err(err_reply(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "Agents unavailable",
                    ));
                };
                let Ok(routing) = agent_tasks::space_routing(cx.db()).await else {
                    return Err(err_reply(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "Agents unavailable",
                    ));
                };
                let _ = cx.commit().await;
                let stored_map: HashMap<String, (bool, DispatchMode)> = stored
                    .into_iter()
                    .map(|s| (s.space_id, (s.learn_facts, s.dispatch_mode)))
                    .collect();
                return Ok(with_routing(
                    overview_payload(&overview, &health, &stored_map),
                    &routing,
                ));
            }
            Err(BackendError::WrongOwner) => {
                return Err(err_reply(
                    StatusCode::FORBIDDEN,
                    "Only the linked account can access agents",
                ));
            }
            Err(_) => {}
        }
    }

    let health = api.backend.health_when_linked().await;
    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return Err(err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "Agents unavailable",
        ));
    };
    let Ok(stored) = agents::spaces(cx.db()).await else {
        return Err(err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "Agents unavailable",
        ));
    };
    let Ok(routing) = agent_tasks::space_routing(cx.db()).await else {
        return Err(err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "Agents unavailable",
        ));
    };
    let _ = cx.commit().await;
    Ok(with_routing(
        offline_overview_payload(&stored, &health),
        &routing,
    ))
}

#[cfg(test)]
pub async fn handle_get_overview(api: &AgentsApi, access: &AccessContext) -> Response {
    handle_get_overview_for_level(api, access, Level::Talk).await
}

pub async fn handle_get_overview_for_level(
    api: &AgentsApi,
    access: &AccessContext,
    level: Level,
) -> Response {
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    match load_overview_value(api, access, owner).await {
        Ok(mut payload) => {
            payload["level"] = json!(level.as_str());
            json_reply(StatusCode::OK, payload)
        }
        Err(reply) => reply,
    }
}

#[cfg(test)]
pub async fn handle_put_space(
    api: &AgentsApi,
    access: &AccessContext,
    space_id: &str,
    body: Result<Json<UpdateSpaceBody>, JsonRejection>,
) -> Response {
    handle_put_space_with_device(api, access, space_id, body, None).await
}

pub async fn handle_put_space_with_device(
    api: &AgentsApi,
    access: &AccessContext,
    space_id: &str,
    body: Result<Json<UpdateSpaceBody>, JsonRejection>,
    device_id: Option<Uuid>,
) -> Response {
    let Ok(Json(body)) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let dispatch_mode = match body.dispatch_mode.as_deref() {
        Some(raw) => match DispatchMode::parse(raw) {
            Some(mode) => Some(mode),
            None => return err_reply(StatusCode::BAD_REQUEST, "Invalid request body"),
        },
        None => None,
    };
    if !body.unknown.is_empty()
        || !body.routing.is_valid()
        || (body.learn_facts.is_none() && dispatch_mode.is_none() && body.routing.is_empty())
    {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    }
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let unavailable = || err_reply(StatusCode::SERVICE_UNAVAILABLE, "Agents unavailable");

    let Ok(cx) = DataContext::open(&api.database, access).await else {
        return unavailable();
    };
    let Ok(stored) = agents::spaces(cx.db()).await else {
        return unavailable();
    };
    drop(cx);
    // A space not persisted yet is saved if the live backend knows it.
    let live_name = if stored.iter().any(|s| s.space_id == space_id) {
        None
    } else {
        let found = match api.backend.get().await {
            Some(backend) => backend.overview(&OwnerId(owner)).await.ok().and_then(|ov| {
                ov.spaces
                    .into_iter()
                    .find(|s| s.id.0 == space_id)
                    .map(|s| s.name)
            }),
            None => None,
        };
        let Some(name) = found else {
            return err_reply(StatusCode::NOT_FOUND, "Space not found");
        };
        Some(name)
    };

    let action_id = match api
        .record_action_start(
            access,
            AgentAction::SpaceSettings,
            Some((ActionTargetKind::Space, space_id)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };

    let Ok(cx) = DataContext::open(&api.database, access).await else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return unavailable();
    };
    if let Some(name) = &live_name {
        if agents::upsert_space(cx.db(), space_id, name).await.is_err() {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return unavailable();
        }
    }
    if let Some(learn_facts) = body.learn_facts {
        if agents::set_learn_facts(cx.db(), space_id, learn_facts)
            .await
            .is_err()
        {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return unavailable();
        }
    }
    if let Some(mode) = dispatch_mode {
        if agents::set_dispatch_mode(cx.db(), space_id, mode)
            .await
            .is_err()
        {
            api.record_action_finish(access, action_id, ActionOutcome::Failed)
                .await;
            return unavailable();
        }
    }
    if !body.routing.is_empty()
        && agent_tasks::save_space_routing(cx.db(), space_id, &body.routing)
            .await
            .is_err()
    {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return unavailable();
    }
    let (Ok(stored), Ok(routing)) = (
        agents::spaces(cx.db()).await,
        agent_tasks::space_routing(cx.db()).await,
    ) else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return unavailable();
    };
    let Some(space) = stored.into_iter().find(|s| s.space_id == space_id) else {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return unavailable();
    };
    if cx.commit().await.is_err() {
        api.record_action_finish(access, action_id, ActionOutcome::Failed)
            .await;
        return unavailable();
    }
    api.record_action_finish(access, action_id, ActionOutcome::Done)
        .await;
    json_reply(
        StatusCode::OK,
        json!({
            "space": {
                "id": space.space_id,
                "name": space.name,
                "learn_facts": space.learn_facts,
                "dispatch_mode": space.dispatch_mode.as_str(),
                "routing": routing.get(space_id).cloned().unwrap_or(Value::Null),
            }
        }),
    )
}

/// Recovery CLI: `moss-server agents unlink --instance DIR | --network FILE`.
pub fn run_cli(raw: Vec<String>) -> Result<(), String> {
    if raw.first().map(String::as_str) != Some("unlink") {
        return Err("usage: moss-server agents unlink --instance DIR | --network FILE".into());
    }
    let mut network: Option<PathBuf> = None;
    let mut iter = raw.iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--instance" => {
                let dir = iter
                    .next()
                    .ok_or("usage: moss-server agents unlink --instance DIR | --network FILE")?;
                network = Some(PathBuf::from(dir).join(instance::NETWORK_FILE));
            }
            "--network" => {
                let file = iter
                    .next()
                    .ok_or("usage: moss-server agents unlink --instance DIR | --network FILE")?;
                network = Some(PathBuf::from(file));
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    let network_path =
        network.ok_or("usage: moss-server agents unlink --instance DIR | --network FILE")?;
    let config = Config::read(&network_path)?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let platform = config.platform().await?;
        let lookup_access = AccessContext::new(Uuid::nil(), "agents:unlink-lookup");
        let cx = DataContext::open(&platform.app, &lookup_access)
            .await
            .map_err(|_| "Cannot open database connection".to_owned())?;
        let owner = agents::link_owner(cx.db())
            .await
            .map_err(|_| "Cannot read link record".to_owned())?;
        cx.commit()
            .await
            .map_err(|_| "Cannot commit lookup".to_owned())?;
        let Some(owner_id) = owner else {
            println!("No herdr link is stored.");
            return Ok(());
        };
        let owner_access = AccessContext::new(owner_id, "agents:unlink");
        let cx = DataContext::open(&platform.app, &owner_access)
            .await
            .map_err(|_| "Cannot open database connection".to_owned())?;
        let removed = agents::unlink(cx.db())
            .await
            .map_err(|_| "Cannot remove link record".to_owned())?;
        cx.commit()
            .await
            .map_err(|_| "Cannot commit unlink".to_owned())?;
        if removed {
            server_log::note_server(&platform.app, server_log::AGENTS_UNLINK, json!({})).await;
            println!(
                "herdr has been unlinked. Existing kept chats and spaces remain stored. Restart moss-server for the change to take effect."
            );
        } else {
            println!("No herdr link is stored.");
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents_backend::BackendConnector;
    use axum::body::to_bytes;
    use moss_agent_backend::fake::FakeBackend;
    use moss_agent_backend::{
        AgentBackend, ChatKey, CoordinatorStatus, Machine, Space, SpaceId, Task,
    };
    use safety_core::db::RuntimeRole;
    use tokio_postgres::NoTls;

    struct FakeConnector {
        overview: Overview,
        down: bool,
    }

    #[async_trait::async_trait]
    impl BackendConnector for FakeConnector {
        async fn connect(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
            if self.down {
                return Err(BackendError::Down);
            }
            let fake = FakeBackend::new(owner, self.overview.clone(), vec![]);
            Ok(Arc::new(fake))
        }
    }

    fn sample_overview() -> Overview {
        Overview {
            machines: vec![Machine {
                id: "local".into(),
                label: "Local".into(),
                online: true,
            }],
            spaces: vec![Space {
                id: SpaceId("alpha".into()),
                name: "Alpha".into(),
                machine: "local".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: Some(PathBuf::from("/tmp/alpha")),
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            }],
            tasks: vec![Task {
                reference: "AL-1".into(),
                title: "First task".into(),
                space: SpaceId("alpha".into()),
                status: Status::Working,
                status_line: Some("Running checks".into()),
                progress: Some(40),
                needs: None,
                chat: Some(ChatKey("t:AL-1".into())),
                updated_at: None,
                done_at: None,
                agent_running: true,
                summary: None,
            }],
            artifacts: vec![],
        }
    }

    async fn read_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        (status, body)
    }

    #[test]
    fn overview_payload_matches_probe_fields_and_offline_fallback() {
        let ov = sample_overview();
        let health = Health::Up {
            version: "3.1.0".into(),
        };
        let mut stored_map = HashMap::new();
        stored_map.insert("alpha".into(), (true, DispatchMode::AskFirst));
        let live = overview_payload(&ov, &health, &stored_map);
        assert_eq!(live["reachable"], true);
        assert_eq!(live["health"]["state"], "up");
        assert_eq!(live["spaces"][0]["id"], "alpha");
        assert_eq!(live["spaces"][0]["learn_facts"], true);
        assert_eq!(live["spaces"][0]["dispatch_mode"], "ask_first");
        assert_eq!(live["tasks"][0]["ref"], "AL-1");
        assert_eq!(live["tasks"][0]["status"], "working");

        let down = Health::Down {
            since: UNIX_EPOCH + std::time::Duration::from_secs(100),
        };
        let stored = vec![AgentSpace {
            space_id: "alpha".into(),
            name: "Alpha".into(),
            learn_facts: true,
            dispatch_mode: DispatchMode::On,
        }];
        let offline = offline_overview_payload(&stored, &down);
        assert_eq!(offline["reachable"], false);
        assert_eq!(offline["health"]["state"], "down");
        assert_eq!(offline["spaces"][0]["id"], "alpha");
        assert_eq!(offline["spaces"][0]["learn_facts"], true);
        assert_eq!(offline["spaces"][0]["dispatch_mode"], "on");
        assert_eq!(offline["tasks"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn update_space_body_deserializes_dispatch_mode_and_flags_unknown() {
        let camel: UpdateSpaceBody =
            serde_json::from_str(r#"{"dispatchMode":"ask_first"}"#).unwrap();
        assert_eq!(camel.dispatch_mode.as_deref(), Some("ask_first"));
        assert!(camel.unknown.is_empty());

        let snake: UpdateSpaceBody = serde_json::from_str(r#"{"dispatch_mode":"on"}"#).unwrap();
        assert_eq!(snake.dispatch_mode.as_deref(), Some("on"));
        assert!(snake.unknown.is_empty());

        let bad: UpdateSpaceBody =
            serde_json::from_str(r#"{"dispatchMode":"on","extra":1}"#).unwrap();
        assert!(!bad.unknown.is_empty());
    }

    /// Real PostgreSQL P3 route + storage + link-notice + server-log gate test.
    /// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn agents_p3_routes_linking_overview_and_permissions() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        // Clean any prior link so this test owns the singleton link row.
        root.execute("DELETE FROM app.agent_links", &[])
            .await
            .unwrap();

        let admin1 = Uuid::new_v4();
        let admin2 = Uuid::new_v4();
        let member = Uuid::new_v4();
        for (id, name, is_admin) in [
            (admin1, "Admin One", true),
            (admin2, "Admin Two", true),
            (member, "Member One", false),
        ] {
            root.execute(
                "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
                 VALUES($1, $2, $3, $4, 'active')",
                &[&id, &format!("p3-{id}@example.test"), &name, &is_admin],
            )
            .await
            .unwrap();
        }

        let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        let api = AgentsApi {
            database: app_db.clone(),
            backend: AgentBackendHolder::with_connector(Arc::new(FakeConnector {
                overview: sample_overview(),
                down: false,
            })),
            queue: None,
        };

        let acc_admin1 = AccessContext::new(admin1, "p3-admin1");
        let acc_admin2 = AccessContext::new(admin2, "p3-admin2");
        let acc_member = AccessContext::new(member, "p3-member");

        // 1. Unlinked status: admin sees can_link=true, member sees can_link=false.
        let (st, body) = read_json(handle_get_link(&api, &acc_admin1).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["linked"], false);
        assert_eq!(body["can_link"], true);

        let (st, body) = read_json(handle_get_link(&api, &acc_member).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["linked"], false);
        assert_eq!(body["can_link"], false);

        // 2. Non-admin POST /api/agents/link gets 403.
        let (st, _) = read_json(handle_post_link(&api, &acc_member).await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // 3. Admin1 POST /api/agents/link succeeds, posts link notice in Main chat, records server log.
        let (st, body) = read_json(handle_post_link(&api, &acc_admin1).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["linked"], true);
        assert_eq!(body["linked_account_name"], "Admin One");
        assert!(body["notice_message_id"].as_str().is_some());

        // Verify link notice is in Admin1's Main chat.
        let cx = DataContext::open(&app_db, &acc_admin1).await.unwrap();
        let main_id = moss_chat_store::find_main(cx.db()).await.unwrap().unwrap();
        let msgs = moss_chat_store::messages(cx.db(), main_id).await.unwrap();
        cx.commit().await.unwrap();
        assert!(
            msgs.iter()
                .any(|m| m.body.contains("herdr is now linked to Admin One")),
            "expected link notice in admin main chat, got {:?}",
            msgs.iter().map(|m| &m.body).collect::<Vec<_>>()
        );

        // Verify server log has fixed sentence.
        let log = crate::activity_settings::read_server_log(&app_db, &acc_admin1)
            .await
            .unwrap();
        assert!(
            log["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["text"] == "Admin One linked herdr"),
            "expected fixed server log sentence, got {log}"
        );

        // 4. Second account (even second admin!) POST /api/agents/link gets 409; link unchanged.
        let (st, _) = read_json(handle_post_link(&api, &acc_admin2).await).await;
        assert_eq!(st, StatusCode::CONFLICT);
        let cx = DataContext::open(&app_db, &acc_admin2).await.unwrap();
        assert_eq!(agents::link_owner(cx.db()).await.unwrap(), Some(admin1));
        cx.commit().await.unwrap();

        // 5. Any signed-in account can read GET /api/agents/link.
        let (st, body) = read_json(handle_get_link(&api, &acc_member).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["linked"], true);
        assert_eq!(body["linked_account_name"], "Admin One");
        assert_eq!(body["is_linked_account"], false);

        // 6. GET /api/agents/overview works for linked owner, 403 for others.
        let (st, body) = read_json(handle_get_overview(&api, &acc_admin1).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["reachable"], true);
        assert_eq!(body["spaces"][0]["id"], "alpha");
        assert_eq!(body["spaces"][0]["learn_facts"], false);
        assert_eq!(body["spaces"][0]["dispatch_mode"], "off");
        assert_eq!(body["tasks"][0]["ref"], "AL-1");

        let (st, _) = read_json(handle_get_overview(&api, &acc_admin2).await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        let (st, _) = read_json(handle_get_overview(&api, &acc_member).await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // 7. PUT /api/agents/spaces/{id} updates learn_facts and dispatchMode for linked owner, 403 for others.
        let (st, body) = read_json(
            handle_put_space(
                &api,
                &acc_admin1,
                "alpha",
                Ok(Json(UpdateSpaceBody {
                    learn_facts: Some(true),
                    dispatch_mode: Some("ask_first".into()),
                    ..Default::default()
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["space"]["learn_facts"], true);
        assert_eq!(body["space"]["dispatch_mode"], "ask_first");

        let (st, _) = read_json(
            handle_put_space(
                &api,
                &acc_admin1,
                "alpha",
                Ok(Json(UpdateSpaceBody {
                    dispatch_mode: Some("invalid".into()),
                    ..Default::default()
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, _) = read_json(
            handle_put_space(
                &api,
                &acc_member,
                "alpha",
                Ok(Json(UpdateSpaceBody {
                    learn_facts: Some(false),
                    ..Default::default()
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // 8. When backend is down, overview returns spaces from storage with learn_facts and dispatch_mode preserved.
        let offline_api = AgentsApi {
            database: app_db.clone(),
            backend: AgentBackendHolder::with_connector(Arc::new(FakeConnector {
                overview: sample_overview(),
                down: true,
            })),
            queue: None,
        };
        let (st, body) = read_json(handle_get_overview(&offline_api, &acc_admin1).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["reachable"], false);
        assert_eq!(body["spaces"][0]["id"], "alpha");
        assert_eq!(body["spaces"][0]["learn_facts"], true);
        assert_eq!(body["spaces"][0]["dispatch_mode"], "ask_first");
        assert_eq!(body["tasks"].as_array().unwrap().len(), 0);

        // 9. Direct agents::link unique-index conflict (23505), startup auto-connect, and unlink.
        let cx = DataContext::open(&app_db, &acc_admin2).await.unwrap();
        let dup_err = agents::link(cx.db(), BACKEND_HERDR_SERVICE, "3.1.0")
            .await
            .expect_err("second link insert must hit agent_links_single");
        assert_eq!(dup_err.code(), Some(&SqlState::UNIQUE_VIOLATION));
        drop(cx);

        let startup_holder = AgentBackendHolder::with_connector(Arc::new(FakeConnector {
            overview: sample_overview(),
            down: false,
        }));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        startup_holder
            .connect_on_startup(app_db.clone(), stop)
            .await;
        assert!(
            startup_holder.get().await.is_some(),
            "connect_on_startup must connect when a link exists"
        );

        let cx = DataContext::open(&app_db, &acc_admin1).await.unwrap();
        assert!(agents::unlink(cx.db()).await.unwrap());
        assert_eq!(agents::link_owner(cx.db()).await.unwrap(), None);
        cx.commit().await.unwrap();
    }

    /// Real PostgreSQL P4 routes gate test: stored thread messages + import start/pause/resume/status.
    /// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn agents_p4_routes_messages_and_import_lifecycle() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let has_queue: bool = root
            .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
            .await
            .unwrap()
            .get(0);
        if !has_queue {
            root.batch_execute(moss_platform_jobs::MIGRATION)
                .await
                .unwrap();
        }
        root.execute("DELETE FROM app.agent_links", &[])
            .await
            .unwrap();

        let admin = Uuid::new_v4();
        let other = Uuid::new_v4();
        for (id, name, is_admin) in [(admin, "P4 Admin", true), (other, "P4 Other", false)] {
            root.execute(
                "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
                 VALUES($1, $2, $3, $4, 'active')",
                &[
                    &id,
                    &format!("p4-route-{id}@example.test"),
                    &name,
                    &is_admin,
                ],
            )
            .await
            .unwrap();
        }

        let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        let producer = Arc::new(
            Queue::connect(
                &env("JS48_APP_URL"),
                moss_platform_jobs::Role::Producer,
                moss_host_jobs::queue_specs(),
            )
            .await
            .unwrap(),
        );
        let api = AgentsApi {
            database: app_db.clone(),
            backend: AgentBackendHolder::with_connector(Arc::new(FakeConnector {
                overview: sample_overview(),
                down: false,
            })),
            queue: Some(producer),
        };
        let acc_admin = AccessContext::new(admin, "p4-admin");
        let acc_other = AccessContext::new(other, "p4-other");

        // Link as admin.
        let (st, _) = read_json(handle_post_link(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);

        // Seed an agent thread and message.
        let cx = DataContext::open(&app_db, &acc_admin).await.unwrap();
        let tid = agents::ensure_thread(
            cx.db(),
            &agents::NewAgentThread {
                chat_key: "p:alpha",
                space_id: "alpha",
                task_ref: None,
                kind: agents::ThreadKind::Coordinator,
                title: "Alpha coordinator",
            },
        )
        .await
        .unwrap();
        agents::store_message(
            cx.db(),
            &agents::NewAgentMessage {
                thread_id: tid,
                source: agents::MessageSource::Service,
                source_id: "m-1",
                sender: agents::AgentSender::Coordinator,
                body: "Hello from coordinator",
                created_at: None,
            },
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();

        // Linked owner reads messages; other account gets 403; unknown id gets 404.
        let (st, body) =
            read_json(handle_get_thread_messages(&api, &acc_admin, &tid.to_string()).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["body"], "Hello from coordinator");
        assert_eq!(body["messages"][0]["sender"], "coordinator");

        let (st, _) =
            read_json(handle_get_thread_messages(&api, &acc_other, &tid.to_string()).await).await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) = read_json(
            handle_get_thread_messages(&api, &acc_admin, &Uuid::new_v4().to_string()).await,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);

        // Import status is null initially.
        let (st, body) = read_json(handle_get_import(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);
        assert!(body["run"].is_null());

        // Non-linked account gets 403 on import routes.
        let (st, _) = read_json(
            handle_post_import(
                &api,
                &acc_other,
                Ok(Json(StartImportBody { import_notes: true })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // Linked admin starts import (202), duplicate start conflicts (409), pause (200), resume (200).
        let (st, body) = read_json(
            handle_post_import(
                &api,
                &acc_admin,
                Ok(Json(StartImportBody { import_notes: true })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::ACCEPTED);
        assert_eq!(body["run"]["state"], "running");
        assert_eq!(body["run"]["import_notes"], true);

        let (st, _) = read_json(
            handle_post_import(
                &api,
                &acc_admin,
                Ok(Json(StartImportBody {
                    import_notes: false,
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);

        let (st, body) = read_json(handle_post_import_pause(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["run"]["state"], "paused");

        // Starting a fresh import while one is paused is also refused with 409.
        let (st, _) = read_json(
            handle_post_import(
                &api,
                &acc_admin,
                Ok(Json(StartImportBody {
                    import_notes: false,
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);

        let (st, body) = read_json(handle_post_import_resume(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["run"]["state"], "running");

        let (st, body) = read_json(handle_get_import(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["run"]["state"], "running");

        // Server log recorded fixed sentences for import start/pause/resume.
        let log = crate::activity_settings::read_server_log(&app_db, &acc_admin)
            .await
            .unwrap();
        let texts: Vec<&str> = log["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["text"].as_str())
            .collect();
        assert!(texts.contains(&"P4 Admin started importing agent history"));
        assert!(texts.contains(&"P4 Admin paused importing agent history"));
        assert!(texts.contains(&"P4 Admin resumed importing agent history"));

        let cx = DataContext::open(&app_db, &acc_admin).await.unwrap();
        let _ = agents::unlink(cx.db()).await;
        cx.commit().await.unwrap();
    }

    /// Regression test for JS-801: a `running` import whose queue job failed (for example
    /// `lease-expired` after a crash) reconciles cleanly to `failed` with a visible reason
    /// and unblocks starting a fresh import.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn agents_p4_routes_messages_and_import_lifecycle_reconciles_stranded_run() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let has_queue: bool = root
            .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
            .await
            .unwrap()
            .get(0);
        if !has_queue {
            root.batch_execute(moss_platform_jobs::MIGRATION)
                .await
                .unwrap();
        }
        root.execute("DELETE FROM app.agent_links", &[])
            .await
            .unwrap();

        let admin = Uuid::new_v4();
        root.execute(
            "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
             VALUES($1, $2, 'Stranded Admin', true, 'active')",
            &[&admin, &format!("p4-stranded-{admin}@example.test")],
        )
        .await
        .unwrap();

        let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        let producer = Arc::new(
            Queue::connect(
                &env("JS48_APP_URL"),
                moss_platform_jobs::Role::Producer,
                moss_host_jobs::queue_specs(),
            )
            .await
            .unwrap(),
        );
        let api = AgentsApi {
            database: app_db.clone(),
            backend: AgentBackendHolder::with_connector(Arc::new(FakeConnector {
                overview: sample_overview(),
                down: false,
            })),
            queue: Some(producer.clone()),
        };
        let acc_admin = AccessContext::new(admin, "p4-stranded-admin");
        let (st, _) = read_json(handle_post_link(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);

        // Create a running import run directly (without touching the in-memory grace map)
        // and simulate its queue job expiring with `lease-expired`.
        let cx = DataContext::open(&app_db, &acc_admin).await.unwrap();
        let stranded = agents::create_import_run(cx.db(), false).await.unwrap();
        cx.commit().await.unwrap();
        agents_import::enqueue_import(&producer, admin, stranded.id)
            .await
            .unwrap();
        root.execute(
            "UPDATE moss_queue.jobs \
             SET state = 'failed', failure_code = 'lease-expired', lease_token = NULL, lease_until = NULL \
             WHERE queue = $1 AND payload -> 'params' ->> 'runId' = $2",
            &[&agents_import::AGENTS_IMPORT, &stranded.id.to_string()],
        )
        .await
        .unwrap();

        // GET /api/agents/import must reconcile it to failed with a plain-language reason.
        let (st, body) = read_json(handle_get_import(&api, &acc_admin).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["run"]["state"], "failed");
        assert!(
            body["run"]["counts"]["error"]
                .as_str()
                .is_some_and(|msg| msg.contains("timed out") || msg.contains("interrupted")),
            "expected visible error message on reconciled run, got {body}"
        );

        // Starting a fresh import now succeeds instead of failing with 409 forever.
        let (st, body) = read_json(
            handle_post_import(
                &api,
                &acc_admin,
                Ok(Json(StartImportBody {
                    import_notes: false,
                })),
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::ACCEPTED);
        assert_eq!(body["run"]["state"], "running");

        let cx = DataContext::open(&app_db, &acc_admin).await.unwrap();
        let _ = agents::unlink(cx.db()).await;
        cx.commit().await.unwrap();
    }
}
