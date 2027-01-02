//! Owner-only storage for linked agent backends, spaces, threads and messages
//! (`app.agent_links`, `app.agent_spaces`, `app.agent_threads`, `app.agent_message_sources`).
//!
//! Every function runs inside the caller's open `DataContext` transaction so row-level
//! security applies for both `jarvis_app_runtime` and `jarvis_worker_runtime`. Nothing here
//! updates `app.chat_threads`, because the worker role holds `UPDATE(id)` only.

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use tokio_postgres::{Client, Error};
use uuid::Uuid;

use crate::{insert_message, NewMessage, Role, Status};

/// Surface name for all agent chat threads in `app.chat_threads`.
pub const AGENT_SURFACE: &str = "agent";

/// Stage-1 backend identifier stored in `app.agent_links.backend`.
pub const BACKEND_HERDR_SERVICE: &str = "herdr-service";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadKind {
    Coordinator,
    Task,
    Export,
}

impl ThreadKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ThreadKind::Coordinator => "coordinator",
            ThreadKind::Task => "task",
            ThreadKind::Export => "export",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "coordinator" => Some(ThreadKind::Coordinator),
            "task" => Some(ThreadKind::Task),
            "export" => Some(ThreadKind::Export),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageSource {
    Service,
    Export,
}

impl MessageSource {
    pub fn as_str(self) -> &'static str {
        match self {
            MessageSource::Service => "service",
            MessageSource::Export => "export",
        }
    }
}

/// Sender kind recorded in `app.chat_messages.model_metadata -> 'origin' ->> 'kind'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentSender {
    Person,
    Agent,
    Coordinator,
    Moss,
    Schedule,
    Unmarked,
}

impl AgentSender {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentSender::Person => "person",
            AgentSender::Agent => "agent",
            AgentSender::Coordinator => "coordinator",
            AgentSender::Moss => "moss",
            AgentSender::Schedule => "schedule",
            AgentSender::Unmarked => "unmarked",
        }
    }

    pub fn role(self) -> Role {
        match self {
            AgentSender::Person => Role::User,
            AgentSender::Agent
            | AgentSender::Coordinator
            | AgentSender::Moss
            | AgentSender::Schedule
            | AgentSender::Unmarked => Role::Assistant,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "person" => Some(AgentSender::Person),
            "agent" => Some(AgentSender::Agent),
            "coordinator" => Some(AgentSender::Coordinator),
            "moss" => Some(AgentSender::Moss),
            "schedule" => Some(AgentSender::Schedule),
            "unmarked" => Some(AgentSender::Unmarked),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentLink {
    pub owner_user_id: Uuid,
    pub backend: String,
    pub backend_version: String,
    pub linked_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DispatchMode {
    #[default]
    Off,
    AskFirst,
    On,
}

impl DispatchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DispatchMode::Off => "off",
            DispatchMode::AskFirst => "ask_first",
            DispatchMode::On => "on",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(DispatchMode::Off),
            "ask_first" => Some(DispatchMode::AskFirst),
            "on" => Some(DispatchMode::On),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSpace {
    pub space_id: String,
    pub name: String,
    pub learn_facts: bool,
    pub dispatch_mode: DispatchMode,
}

pub struct NewAgentThread<'a> {
    pub chat_key: &'a str,
    pub space_id: &'a str,
    pub task_ref: Option<&'a str>,
    pub kind: ThreadKind,
    pub title: &'a str,
}

/// A settled agent message ready to persist. Callers must pass text that has already passed
/// `safety_core::redact::redact_text`.
pub struct NewAgentMessage<'a> {
    pub thread_id: Uuid,
    pub source: MessageSource,
    pub source_id: &'a str,
    pub sender: AgentSender,
    pub body: &'a str,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredAgentMessage {
    pub message_id: Uuid,
    pub inserted: bool,
}

/// Origin block placed in `app.chat_messages.model_metadata` for an agent chat message.
pub fn agent_message_origin(sender: AgentSender) -> Value {
    json!({
        "origin": {
            "version": 1,
            "kind": sender.as_str(),
        }
    })
}

/// Deterministic Main-chat link notice rendered solely from the stored link record and account
/// display name.
pub fn link_notice_text(account_name: &str, link: &AgentLink) -> String {
    let trimmed = account_name.trim();
    if trimmed.is_empty() {
        format!(
            "herdr is now linked to your account ({} {}).",
            link.backend, link.backend_version
        )
    } else {
        format!(
            "herdr is now linked to {} ({} {}).",
            trimmed, link.backend, link.backend_version
        )
    }
}

/// Origin metadata recorded on the Main-chat link notice message.
pub fn link_notice_origin(link: &AgentLink) -> Value {
    json!({
        "origin": {
            "version": 1,
            "kind": "agent_link",
            "backend": link.backend,
            "backendVersion": link.backend_version,
        }
    })
}

/// Returns the linked owner UUID via `app.agent_link_owner()`, or `None` when unlinked.
/// Callable only as `jarvis_app_runtime`.
pub async fn link_owner(db: &Client) -> Result<Option<Uuid>, Error> {
    let row = db.query_one("SELECT app.agent_link_owner()", &[]).await?;
    Ok(row.get(0))
}

/// Returns the signed-in actor's own link record, if they are the linked account.
pub async fn current_link(db: &Client) -> Result<Option<AgentLink>, Error> {
    let row = db
        .query_opt(
            "SELECT owner_user_id, backend, backend_version, linked_at \
             FROM app.agent_links \
             WHERE owner_user_id = app.current_actor_user_id()",
            &[],
        )
        .await?;
    Ok(row.map(|r| AgentLink {
        owner_user_id: r.get(0),
        backend: r.get(1),
        backend_version: r.get(2),
        linked_at: r.get(3),
    }))
}

/// Stores the single instance link for the signed-in actor. Fails with `UNIQUE_VIOLATION`
/// (`23505`) if any account is already linked.
pub async fn link(db: &Client, backend: &str, backend_version: &str) -> Result<AgentLink, Error> {
    let row = db
        .query_one(
            "INSERT INTO app.agent_links (owner_user_id, backend, backend_version) \
             VALUES (app.current_actor_user_id(), $1, $2) \
             RETURNING owner_user_id, backend, backend_version, linked_at",
            &[&backend, &backend_version],
        )
        .await?;
    Ok(AgentLink {
        owner_user_id: row.get(0),
        backend: row.get(1),
        backend_version: row.get(2),
        linked_at: row.get(3),
    })
}

/// Removes the signed-in actor's link record. Recovery CLI only; never exposed on HTTP.
pub async fn unlink(db: &Client) -> Result<bool, Error> {
    let n = db
        .execute(
            "DELETE FROM app.agent_links WHERE owner_user_id = app.current_actor_user_id()",
            &[],
        )
        .await?;
    Ok(n > 0)
}

/// Lists the signed-in actor's stored spaces.
pub async fn spaces(db: &Client) -> Result<Vec<AgentSpace>, Error> {
    let rows = db
        .query(
            "SELECT space_id, name, learn_facts, dispatch_mode \
             FROM app.agent_spaces \
             WHERE owner_user_id = app.current_actor_user_id() \
             ORDER BY name, space_id",
            &[],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let mode_raw: String = r.get(3);
            AgentSpace {
                space_id: r.get(0),
                name: r.get(1),
                learn_facts: r.get(2),
                dispatch_mode: DispatchMode::parse(&mode_raw).unwrap_or(DispatchMode::Off),
            }
        })
        .collect())
}

/// Records or refreshes a space's stored name while preserving its `learn_facts` and
/// `dispatch_mode` settings.
pub async fn upsert_space(db: &Client, space_id: &str, name: &str) -> Result<AgentSpace, Error> {
    let row = db
        .query_one(
            "INSERT INTO app.agent_spaces (owner_user_id, space_id, name) \
             VALUES (app.current_actor_user_id(), $1, $2) \
             ON CONFLICT (owner_user_id, space_id) \
             DO UPDATE SET name = EXCLUDED.name \
             RETURNING space_id, name, learn_facts, dispatch_mode",
            &[&space_id, &name],
        )
        .await?;
    let mode_raw: String = row.get(3);
    Ok(AgentSpace {
        space_id: row.get(0),
        name: row.get(1),
        learn_facts: row.get(2),
        dispatch_mode: DispatchMode::parse(&mode_raw).unwrap_or(DispatchMode::Off),
    })
}

/// Updates the `learn_facts` switch on an existing stored space. Returns `None` if no such
/// space is stored for the actor.
pub async fn set_learn_facts(
    db: &Client,
    space_id: &str,
    learn_facts: bool,
) -> Result<Option<AgentSpace>, Error> {
    let row = db
        .query_opt(
            "UPDATE app.agent_spaces \
             SET learn_facts = $2 \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id = $1 \
             RETURNING space_id, name, learn_facts, dispatch_mode",
            &[&space_id, &learn_facts],
        )
        .await?;
    Ok(row.map(|r| {
        let mode_raw: String = r.get(3);
        AgentSpace {
            space_id: r.get(0),
            name: r.get(1),
            learn_facts: r.get(2),
            dispatch_mode: DispatchMode::parse(&mode_raw).unwrap_or(DispatchMode::Off),
        }
    }))
}

/// Updates the `dispatch_mode` switch on an existing stored space. Returns `None` if no such
/// space is stored for the actor.
pub async fn set_dispatch_mode(
    db: &Client,
    space_id: &str,
    dispatch_mode: DispatchMode,
) -> Result<Option<AgentSpace>, Error> {
    let mode = dispatch_mode.as_str();
    let row = db
        .query_opt(
            "UPDATE app.agent_spaces \
             SET dispatch_mode = $2 \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id = $1 \
             RETURNING space_id, name, learn_facts, dispatch_mode",
            &[&space_id, &mode],
        )
        .await?;
    Ok(row.map(|r| {
        let mode_raw: String = r.get(3);
        AgentSpace {
            space_id: r.get(0),
            name: r.get(1),
            learn_facts: r.get(2),
            dispatch_mode: DispatchMode::parse(&mode_raw).unwrap_or(DispatchMode::Off),
        }
    }))
}

/// Returns the thread id for `(actor, kind, chat_key)`, creating the `app.chat_threads` row
/// (on `surface = 'agent'`) and `app.agent_threads` side row when missing.
pub async fn ensure_thread(db: &Client, thread: &NewAgentThread<'_>) -> Result<Uuid, Error> {
    let kind = thread.kind.as_str();
    db.execute(
        "SELECT pg_advisory_xact_lock(hashtextextended(\
            'chat:agent-thread:' || app.current_actor_user_id()::text || ':' || $1 || ':' || $2, 0))",
        &[&kind, &thread.chat_key],
    )
    .await?;

    if let Some(row) = db
        .query_opt(
            "SELECT thread_id \
             FROM app.agent_threads \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND kind = $1 \
               AND chat_key = $2",
            &[&kind, &thread.chat_key],
        )
        .await?
    {
        return Ok(row.get(0));
    }

    let thread_id = Uuid::new_v4();
    let title = {
        let trimmed = thread.title.trim();
        if trimmed.is_empty() {
            "Agent chat"
        } else {
            trimmed
        }
    };
    db.execute(
        "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) \
         VALUES ($1, app.current_actor_user_id(), $2, false, $3, false, now())",
        &[&thread_id, &title, &AGENT_SURFACE],
    )
    .await?;
    db.execute(
        "INSERT INTO app.agent_threads (thread_id, owner_user_id, chat_key, space_id, task_ref, kind) \
         VALUES ($1, app.current_actor_user_id(), $2, $3, $4, $5)",
        &[&thread_id, &thread.chat_key, &thread.space_id, &thread.task_ref, &kind],
    )
    .await?;
    Ok(thread_id)
}

/// Idempotently stores one settled agent message keyed by `(thread_id, source, source_id)`.
/// Returns the existing `message_id` with `inserted: false` on a duplicate source key.
pub async fn store_message(
    db: &Client,
    message: &NewAgentMessage<'_>,
) -> Result<StoredAgentMessage, Error> {
    let source = message.source.as_str();
    db.execute(
        "SELECT pg_advisory_xact_lock(hashtextextended(\
            'chat:agent-msg:' || $1::uuid::text || ':' || $2 || ':' || $3, 0))",
        &[&message.thread_id, &source, &message.source_id],
    )
    .await?;

    if let Some(row) = db
        .query_opt(
            "SELECT message_id \
             FROM app.agent_message_sources \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND thread_id = $1 \
               AND source = $2 \
               AND source_id = $3",
            &[&message.thread_id, &source, &message.source_id],
        )
        .await?
    {
        return Ok(StoredAgentMessage {
            message_id: row.get(0),
            inserted: false,
        });
    }

    let message_id = Uuid::new_v4();
    let origin = agent_message_origin(message.sender);
    insert_message(
        db,
        &NewMessage {
            id: message_id,
            thread: message.thread_id,
            role: message.sender.role(),
            status: Status::Stored,
            body: message.body,
            origin: Some(&origin),
            tool_metadata: None,
            created_at: message.created_at,
        },
    )
    .await?;

    db.execute(
        "INSERT INTO app.agent_message_sources (owner_user_id, thread_id, source, source_id, message_id) \
         VALUES (app.current_actor_user_id(), $1, $2, $3, $4)",
        &[&message.thread_id, &source, &message.source_id, &message_id],
    )
    .await?;

    Ok(StoredAgentMessage {
        message_id,
        inserted: true,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentThread {
    pub thread_id: Uuid,
    pub chat_key: String,
    pub space_id: String,
    pub task_ref: Option<String>,
    pub kind: ThreadKind,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentStoredMessage {
    pub id: Uuid,
    pub role: Role,
    pub sender: AgentSender,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportState {
    Running,
    Paused,
    Done,
    Failed,
}

impl ImportState {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportState::Running => "running",
            ImportState::Paused => "paused",
            ImportState::Done => "done",
            ImportState::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(ImportState::Running),
            "paused" => Some(ImportState::Paused),
            "done" => Some(ImportState::Done),
            "failed" => Some(ImportState::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentImportRun {
    pub id: Uuid,
    pub state: ImportState,
    pub import_notes: bool,
    pub counts: Value,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

fn row_to_agent_thread(r: &tokio_postgres::Row) -> Option<AgentThread> {
    let kind_str: String = r.get(4);
    let kind = ThreadKind::parse(&kind_str)?;
    Some(AgentThread {
        thread_id: r.get(0),
        chat_key: r.get(1),
        space_id: r.get(2),
        task_ref: r.get(3),
        kind,
        title: r.get(5),
    })
}

fn row_to_import_run(r: &tokio_postgres::Row) -> Option<AgentImportRun> {
    let state_str: String = r.get(1);
    let state = ImportState::parse(&state_str)?;
    Some(AgentImportRun {
        id: r.get(0),
        state,
        import_notes: r.get(2),
        counts: r.get(3),
        started_at: r.get(4),
        finished_at: r.get(5),
    })
}

/// Loads one agent thread owned by the signed-in actor by its `thread_id`.
pub async fn find_thread_by_id(db: &Client, thread_id: Uuid) -> Result<Option<AgentThread>, Error> {
    let row = db
        .query_opt(
            "SELECT t.thread_id, t.chat_key, t.space_id, t.task_ref, t.kind, ct.title \
             FROM app.agent_threads t \
             JOIN app.chat_threads ct ON ct.id = t.thread_id \
             WHERE t.owner_user_id = app.current_actor_user_id() \
               AND t.thread_id = $1 \
               AND ct.surface = $2",
            &[&thread_id, &AGENT_SURFACE],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_agent_thread))
}

/// Loads one agent thread owned by the signed-in actor by its backend `chat_key`, preferring
/// live-backed (`coordinator` / `task`) rows over `export` rows.
pub async fn find_thread_by_key(db: &Client, chat_key: &str) -> Result<Option<AgentThread>, Error> {
    let row = db
        .query_opt(
            "SELECT t.thread_id, t.chat_key, t.space_id, t.task_ref, t.kind, ct.title \
             FROM app.agent_threads t \
             JOIN app.chat_threads ct ON ct.id = t.thread_id \
             WHERE t.owner_user_id = app.current_actor_user_id() \
               AND t.chat_key = $1 \
               AND ct.surface = $2 \
             ORDER BY CASE t.kind WHEN 'coordinator' THEN 0 WHEN 'task' THEN 1 ELSE 2 END \
             LIMIT 1",
            &[&chat_key, &AGENT_SURFACE],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_agent_thread))
}

/// Finds an existing `task` thread for `(actor, space_id, task_ref)` so export chats carrying a
/// task ref can join that task's thread.
pub async fn find_task_thread(
    db: &Client,
    space_id: &str,
    task_ref: &str,
) -> Result<Option<AgentThread>, Error> {
    let row = db
        .query_opt(
            "SELECT t.thread_id, t.chat_key, t.space_id, t.task_ref, t.kind, ct.title \
             FROM app.agent_threads t \
             JOIN app.chat_threads ct ON ct.id = t.thread_id \
             WHERE t.owner_user_id = app.current_actor_user_id() \
               AND t.space_id = $1 \
               AND t.task_ref = $2 \
               AND t.kind = 'task' \
               AND ct.surface = $3 \
             LIMIT 1",
            &[&space_id, &task_ref, &AGENT_SURFACE],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_agent_thread))
}

/// Lists all stored messages in one agent thread owned by the signed-in actor, ordered
/// chronologically. Returns `Ok(None)` if `thread_id` is not an agent thread owned by the actor.
pub async fn list_thread_messages(
    db: &Client,
    thread_id: Uuid,
) -> Result<Option<Vec<AgentStoredMessage>>, Error> {
    let exists = db
        .query_opt(
            "SELECT 1 \
             FROM app.agent_threads t \
             JOIN app.chat_threads ct ON ct.id = t.thread_id \
             WHERE t.owner_user_id = app.current_actor_user_id() \
               AND t.thread_id = $1 \
               AND ct.surface = $2",
            &[&thread_id, &AGENT_SURFACE],
        )
        .await?;
    if exists.is_none() {
        return Ok(None);
    }
    let rows = db
        .query(
            "SELECT id, role::text, body, model_metadata, created_at \
             FROM app.chat_messages \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND thread_id = $1 \
               AND status = 'stored' \
             ORDER BY created_at ASC, id ASC",
            &[&thread_id],
        )
        .await?;
    let messages = rows
        .iter()
        .map(|r| {
            let role_str: String = r.get(1);
            let role = if role_str == "user" {
                Role::User
            } else {
                Role::Assistant
            };
            let meta: Value = r.get(3);
            let sender = meta
                .pointer("/origin/kind")
                .and_then(Value::as_str)
                .and_then(AgentSender::parse)
                .unwrap_or(AgentSender::Unmarked);
            AgentStoredMessage {
                id: r.get(0),
                role,
                sender,
                body: r.get(2),
                created_at: r.get(4),
            }
        })
        .collect();
    Ok(Some(messages))
}

/// Starts a new `running` import run for the signed-in actor.
pub async fn create_import_run(db: &Client, import_notes: bool) -> Result<AgentImportRun, Error> {
    let row = db
        .query_one(
            "INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes, counts) \
             VALUES (app.current_actor_user_id(), 'running', $1, '{}'::jsonb) \
             RETURNING id, state, import_notes, counts, started_at, finished_at",
            &[&import_notes],
        )
        .await?;
    Ok(row_to_import_run(&row).expect("valid import state"))
}

/// Loads one import run owned by the signed-in actor.
pub async fn get_import_run(db: &Client, run_id: Uuid) -> Result<Option<AgentImportRun>, Error> {
    let row = db
        .query_opt(
            "SELECT id, state, import_notes, counts, started_at, finished_at \
             FROM app.agent_import_runs \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND id = $1",
            &[&run_id],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_import_run))
}

/// Returns the signed-in actor's most recent import run, if any.
pub async fn latest_import_run(db: &Client) -> Result<Option<AgentImportRun>, Error> {
    let row = db
        .query_opt(
            "SELECT id, state, import_notes, counts, started_at, finished_at \
             FROM app.agent_import_runs \
             WHERE owner_user_id = app.current_actor_user_id() \
             ORDER BY started_at DESC, id DESC \
             LIMIT 1",
            &[],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_import_run))
}

/// Updates progress counts on an import run without changing its state.
pub async fn update_import_run_counts(
    db: &Client,
    run_id: Uuid,
    counts: &Value,
) -> Result<(), Error> {
    db.execute(
        "UPDATE app.agent_import_runs \
         SET counts = $2 \
         WHERE owner_user_id = app.current_actor_user_id() \
           AND id = $1",
        &[&run_id, counts],
    )
    .await?;
    Ok(())
}

/// Transitions a `running` import run to a terminal state (`done` or `failed`) with final counts.
/// Leaves a concurrently `paused` run untouched.
pub async fn finish_import_run(
    db: &Client,
    run_id: Uuid,
    state: ImportState,
    counts: &Value,
) -> Result<Option<AgentImportRun>, Error> {
    let state_str = state.as_str();
    let row = db
        .query_opt(
            "UPDATE app.agent_import_runs \
             SET state = $2, counts = $3, finished_at = now() \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND id = $1 \
               AND state = 'running' \
             RETURNING id, state, import_notes, counts, started_at, finished_at",
            &[&run_id, &state_str, counts],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_import_run))
}

/// Pauses one specific running import run (used to roll back a failed resume enqueue).
pub async fn pause_import_run_by_id(
    db: &Client,
    run_id: Uuid,
) -> Result<Option<AgentImportRun>, Error> {
    let row = db
        .query_opt(
            "UPDATE app.agent_import_runs \
             SET state = 'paused' \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND id = $1 \
               AND state = 'running' \
             RETURNING id, state, import_notes, counts, started_at, finished_at",
            &[&run_id],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_import_run))
}

/// Pauses the signed-in actor's latest running import run, if any.
pub async fn pause_latest_import_run(db: &Client) -> Result<Option<AgentImportRun>, Error> {
    let row = db
        .query_opt(
            "UPDATE app.agent_import_runs \
             SET state = 'paused' \
             WHERE id = ( \
               SELECT id FROM app.agent_import_runs \
               WHERE owner_user_id = app.current_actor_user_id() \
                 AND state = 'running' \
               ORDER BY started_at DESC, id DESC \
               LIMIT 1 \
             ) \
             RETURNING id, state, import_notes, counts, started_at, finished_at",
            &[],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_import_run))
}

/// Resumes the signed-in actor's latest paused import run, if any.
pub async fn resume_latest_import_run(db: &Client) -> Result<Option<AgentImportRun>, Error> {
    let row = db
        .query_opt(
            "UPDATE app.agent_import_runs \
             SET state = 'running', finished_at = NULL \
             WHERE id = ( \
               SELECT id FROM app.agent_import_runs \
               WHERE owner_user_id = app.current_actor_user_id() \
                 AND state = 'paused' \
               ORDER BY started_at DESC, id DESC \
               LIMIT 1 \
             ) \
             RETURNING id, state, import_notes, counts, started_at, finished_at",
            &[],
        )
        .await?;
    Ok(row.as_ref().and_then(row_to_import_run))
}

/// Returns whether `(actor, space_id, note_id)` is already recorded in `app.agent_imported_notes`.
pub async fn has_imported_note(db: &Client, space_id: &str, note_id: &str) -> Result<bool, Error> {
    let row = db
        .query_opt(
            "SELECT 1 \
             FROM app.agent_imported_notes \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id = $1 \
               AND note_id = $2",
            &[&space_id, &note_id],
        )
        .await?;
    Ok(row.is_some())
}

/// Records one imported note. Returns `true` if inserted, `false` if already present.
pub async fn record_imported_note(
    db: &Client,
    space_id: &str,
    note_id: &str,
    vault_path: &str,
) -> Result<bool, Error> {
    let n = db
        .execute(
            "INSERT INTO app.agent_imported_notes (owner_user_id, space_id, note_id, vault_path) \
             VALUES (app.current_actor_user_id(), $1, $2, $3) \
             ON CONFLICT (owner_user_id, space_id, note_id) DO NOTHING",
            &[&space_id, &note_id, &vault_path],
        )
        .await?;
    Ok(n > 0)
}

// ----- Owner's agent action log (`app.agent_action_log`) -----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentAction {
    Send,
    Stop,
    AnswerAsk,
    TaskAdd,
    TaskAccept,
    TaskSendBack,
    TaskChange,
    TaskDelete,
    ArtifactReply,
    ArtifactDelete,
    SpaceSettings,
    Autopilot,
    Link,
    ImportStart,
    ImportPause,
    ImportResume,
    DeviceApprove,
    DeviceDeny,
    DeviceRemove,
    DeviceRename,
}

impl AgentAction {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentAction::Send => "send",
            AgentAction::Stop => "stop",
            AgentAction::AnswerAsk => "answer_ask",
            AgentAction::TaskAdd => "task_add",
            AgentAction::TaskAccept => "task_accept",
            AgentAction::TaskSendBack => "task_send_back",
            AgentAction::TaskChange => "task_change",
            AgentAction::TaskDelete => "task_delete",
            AgentAction::ArtifactReply => "artifact_reply",
            AgentAction::ArtifactDelete => "artifact_delete",
            AgentAction::SpaceSettings => "space_settings",
            AgentAction::Autopilot => "autopilot",
            AgentAction::Link => "link",
            AgentAction::ImportStart => "import_start",
            AgentAction::ImportPause => "import_pause",
            AgentAction::ImportResume => "import_resume",
            AgentAction::DeviceApprove => "device_approve",
            AgentAction::DeviceDeny => "device_deny",
            AgentAction::DeviceRemove => "device_remove",
            AgentAction::DeviceRename => "device_rename",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTargetKind {
    Chat,
    Task,
    Artifact,
    Space,
    Device,
    Card,
}

impl ActionTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActionTargetKind::Chat => "chat",
            ActionTargetKind::Task => "task",
            ActionTargetKind::Artifact => "artifact",
            ActionTargetKind::Space => "space",
            ActionTargetKind::Device => "device",
            ActionTargetKind::Card => "card",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionOutcome {
    Started,
    Done,
    Failed,
    Unknown,
}

impl ActionOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            ActionOutcome::Started => "started",
            ActionOutcome::Done => "done",
            ActionOutcome::Failed => "failed",
            ActionOutcome::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentActionEntry {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub action: String,
    pub target_kind: Option<String>,
    pub target_ref: Option<String>,
    pub device_id: Option<Uuid>,
    pub outcome: String,
}

/// Checks that an id fits `app.agent_action_log.target_ref` (`^[^[:space:]]{1,200}$`).
fn clean_target_ref(raw: &str) -> Option<&str> {
    if raw.is_empty() || raw.chars().count() > 200 || raw.chars().any(char::is_whitespace) {
        return None;
    }
    Some(raw)
}

/// Writes a `started` action row before the backend call runs.
pub async fn start_action(
    db: &Client,
    action: AgentAction,
    target: Option<(ActionTargetKind, &str)>,
    device_id: Option<Uuid>,
) -> Result<Uuid, Error> {
    let (target_kind, target_ref) =
        match target.and_then(|(k, r)| Some((k.as_str(), clean_target_ref(r)?))) {
            Some((k, r)) => (Some(k), Some(r)),
            None => (None, None),
        };
    let row = db
        .query_one(
            "INSERT INTO app.agent_action_log \
               (owner_user_id, action, target_kind, target_ref, device_id, outcome) \
             VALUES (app.current_actor_user_id(), $1, $2, $3, $4, 'started') \
             RETURNING id",
            &[&action.as_str(), &target_kind, &target_ref, &device_id],
        )
        .await?;
    Ok(row.get(0))
}

/// Records the final outcome (`done`, `failed`, or `unknown`) on an existing action row.
pub async fn finish_action(db: &Client, id: Uuid, outcome: ActionOutcome) -> Result<(), Error> {
    db.execute(
        "UPDATE app.agent_action_log \
         SET outcome = $2 \
         WHERE owner_user_id = app.current_actor_user_id() \
           AND id = $1",
        &[&id, &outcome.as_str()],
    )
    .await?;
    Ok(())
}

/// Lists the signed-in actor's most recent agent actions, newest first.
pub async fn list_actions(db: &Client, limit: i64) -> Result<Vec<AgentActionEntry>, Error> {
    let rows = db
        .query(
            "SELECT id, at, action, target_kind, target_ref, device_id, outcome \
             FROM app.agent_action_log \
             WHERE owner_user_id = app.current_actor_user_id() \
             ORDER BY at DESC, id DESC \
             LIMIT $1",
            &[&limit],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| AgentActionEntry {
            id: r.get(0),
            at: r.get(1),
            action: r.get(2),
            target_kind: r.get(3),
            target_ref: r.get(4),
            device_id: r.get(5),
            outcome: r.get(6),
        })
        .collect())
}

/// Lists the signed-in actor's stored agent thread titles keyed by `chat_key`, preferring
/// live-backed (`coordinator` / `task`) rows over `export` rows.
pub async fn thread_titles_by_key(db: &Client) -> Result<Vec<(String, String)>, Error> {
    let rows = db
        .query(
            "SELECT DISTINCT ON (t.chat_key) t.chat_key, ct.title \
             FROM app.agent_threads t \
             JOIN app.chat_threads ct ON ct.id = t.thread_id \
             WHERE t.owner_user_id = app.current_actor_user_id() \
               AND ct.surface = $1 \
             ORDER BY t.chat_key, \
               CASE t.kind WHEN 'coordinator' THEN 0 WHEN 'task' THEN 1 ELSE 2 END",
            &[&AGENT_SURFACE],
        )
        .await?;
    Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_message_origin_encodes_version_and_sender_kind() {
        let cases = [
            (AgentSender::Person, "person", Role::User),
            (AgentSender::Agent, "agent", Role::Assistant),
            (AgentSender::Coordinator, "coordinator", Role::Assistant),
            (AgentSender::Moss, "moss", Role::Assistant),
            (AgentSender::Schedule, "schedule", Role::Assistant),
            (AgentSender::Unmarked, "unmarked", Role::Assistant),
        ];
        for (sender, kind, role) in cases {
            assert_eq!(sender.as_str(), kind);
            assert_eq!(sender.role(), role);
            assert_eq!(
                agent_message_origin(sender),
                json!({ "origin": { "version": 1, "kind": kind } })
            );
        }
    }

    #[test]
    fn thread_kind_and_source_strings_match_sql_checks() {
        assert_eq!(ThreadKind::Coordinator.as_str(), "coordinator");
        assert_eq!(ThreadKind::Task.as_str(), "task");
        assert_eq!(ThreadKind::Export.as_str(), "export");
        assert_eq!(
            ThreadKind::parse("coordinator"),
            Some(ThreadKind::Coordinator)
        );
        assert_eq!(ThreadKind::parse("task"), Some(ThreadKind::Task));
        assert_eq!(ThreadKind::parse("export"), Some(ThreadKind::Export));
        assert_eq!(ThreadKind::parse("other"), None);
        assert_eq!(MessageSource::Service.as_str(), "service");
        assert_eq!(MessageSource::Export.as_str(), "export");
        assert_eq!(ImportState::Running.as_str(), "running");
        assert_eq!(ImportState::Paused.as_str(), "paused");
        assert_eq!(ImportState::Done.as_str(), "done");
        assert_eq!(ImportState::Failed.as_str(), "failed");
        assert_eq!(ImportState::parse("running"), Some(ImportState::Running));
        assert_eq!(ImportState::parse("paused"), Some(ImportState::Paused));
        assert_eq!(ImportState::parse("done"), Some(ImportState::Done));
        assert_eq!(ImportState::parse("failed"), Some(ImportState::Failed));
        assert_eq!(ImportState::parse("unknown"), None);
    }

    #[test]
    fn link_notice_renders_deterministically_from_link_record() {
        let link = AgentLink {
            owner_user_id: Uuid::nil(),
            backend: BACKEND_HERDR_SERVICE.to_owned(),
            backend_version: "3.1.0".to_owned(),
            linked_at: Utc::now(),
        };
        assert_eq!(
            link_notice_text("Alice", &link),
            "herdr is now linked to Alice (herdr-service 3.1.0)."
        );
        assert_eq!(
            link_notice_text("   ", &link),
            "herdr is now linked to your account (herdr-service 3.1.0)."
        );
        assert_eq!(
            link_notice_origin(&link),
            json!({
                "origin": {
                    "version": 1,
                    "kind": "agent_link",
                    "backend": "herdr-service",
                    "backendVersion": "3.1.0",
                }
            })
        );
    }
}
