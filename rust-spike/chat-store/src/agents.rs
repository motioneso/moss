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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentLink {
    pub owner_user_id: Uuid,
    pub backend: String,
    pub backend_version: String,
    pub linked_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSpace {
    pub space_id: String,
    pub name: String,
    pub learn_facts: bool,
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
            "SELECT space_id, name, learn_facts \
             FROM app.agent_spaces \
             WHERE owner_user_id = app.current_actor_user_id() \
             ORDER BY name, space_id",
            &[],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| AgentSpace {
            space_id: r.get(0),
            name: r.get(1),
            learn_facts: r.get(2),
        })
        .collect())
}

/// Records or refreshes a space's stored name while preserving its `learn_facts` setting.
pub async fn upsert_space(db: &Client, space_id: &str, name: &str) -> Result<AgentSpace, Error> {
    let row = db
        .query_one(
            "INSERT INTO app.agent_spaces (owner_user_id, space_id, name) \
             VALUES (app.current_actor_user_id(), $1, $2) \
             ON CONFLICT (owner_user_id, space_id) \
             DO UPDATE SET name = EXCLUDED.name \
             RETURNING space_id, name, learn_facts",
            &[&space_id, &name],
        )
        .await?;
    Ok(AgentSpace {
        space_id: row.get(0),
        name: row.get(1),
        learn_facts: row.get(2),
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
             RETURNING space_id, name, learn_facts",
            &[&space_id, &learn_facts],
        )
        .await?;
    Ok(row.map(|r| AgentSpace {
        space_id: r.get(0),
        name: r.get(1),
        learn_facts: r.get(2),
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
            'chat:agent-msg:' || $1::text || ':' || $2 || ':' || $3, 0))",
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
        assert_eq!(MessageSource::Service.as_str(), "service");
        assert_eq!(MessageSource::Export.as_str(), "export");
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
