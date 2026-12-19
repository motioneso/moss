//! Background keeping for agent chats (`agents.keep-chat`).
//!
//! Payloads carry the actor UUID (in the queue envelope) and `threadId` UUID only — never chat
//! keys, prompts, message text, or secrets. The worker loads `(chat_key, space_id, kind)` from
//! `app.agent_threads` under owner RLS, reads the chat from `AgentBackend`, redacts settled
//! messages, and persists them idempotently through `moss_chat_store::agents::store_message`.
//!
//! P7 (memory) hooks into `AgentMessageHook` to enqueue `agents.embed-message` and per-space
//! fact extraction for newly inserted messages.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use access_context::AccessContext;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use moss_agent_backend::{AgentBackend, BackendError, ChatKey, OwnerId, Sender};
use moss_chat_store::agents::{self, AgentSender, MessageSource, NewAgentMessage};
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use safety_core::db::{DataContext, Database};
use safety_core::redact::redact_text;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::HostJobs;

pub const AGENTS_KEEP_CHAT: &str = "agents.keep-chat";

/// Server-side accessor for the single live `AgentBackend`.
#[async_trait]
pub trait AgentsBackendPort: Send + Sync {
    async fn backend(&self) -> Option<Arc<dyn AgentBackend>>;
}

/// Extension point for P7 (memory): invoked after newly settled messages are stored so P7 can
/// enqueue `agents.embed-message` and per-space fact extraction without empty placeholder jobs
/// in P4.
#[async_trait]
pub trait AgentMessageHook: Send + Sync {
    async fn on_messages_stored(
        &self,
        owner: Uuid,
        thread_id: Uuid,
        space_id: &str,
        inserted_message_ids: &[Uuid],
    );
}

/// Runtime dependencies for `agents.keep-chat` and `agents.import`.
#[derive(Clone)]
pub struct AgentsEnv {
    pub backend: Arc<dyn AgentsBackendPort>,
    pub vaults_dir: Option<PathBuf>,
    pub on_stored: Option<Arc<dyn AgentMessageHook>>,
}

static AGENTS_ENV: RwLock<Option<AgentsEnv>> = RwLock::new(None);

/// Registers the server's agent backend and vault root for host jobs.
pub fn set_agents_env(env: AgentsEnv) {
    if let Ok(mut slot) = AGENTS_ENV.write() {
        *slot = Some(env);
    }
}

pub(crate) fn agents_env() -> Option<AgentsEnv> {
    AGENTS_ENV.read().ok().and_then(|slot| slot.clone())
}

pub fn map_sender(sender: Sender) -> AgentSender {
    match sender {
        Sender::Person => AgentSender::Person,
        Sender::Agent => AgentSender::Agent,
        Sender::Coordinator => AgentSender::Coordinator,
        Sender::Moss => AgentSender::Moss,
        Sender::Schedule => AgentSender::Schedule,
        Sender::Unmarked => AgentSender::Unmarked,
    }
}

/// Builds and validates a strictly UUID-only payload for `agents.keep-chat`.
pub fn build_keep_chat_payload(actor: Uuid, thread_id: Uuid) -> Result<Value, Error> {
    let payload = crate::payload_with(actor, AGENTS_KEEP_CHAT, json!({ "threadId": thread_id }));
    validate_payload(AGENTS_KEEP_CHAT, &payload)?;
    Ok(payload)
}

pub(crate) fn validate_payload(queue: &str, payload: &Value) -> Result<(), Error> {
    let spec = crate::queue_specs()
        .into_iter()
        .find(|s| s.name == queue)
        .ok_or(Error::InvalidDeclaration)?;
    spec.parse_payload(payload.clone())?;
    Ok(())
}

/// Enqueues one `agents.keep-chat` job for `thread_id` under `actor`.
pub async fn enqueue_keep_chat(queue: &Queue, actor: Uuid, thread_id: Uuid) -> Result<(), Error> {
    let payload = build_keep_chat_payload(actor, thread_id)?;
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            AGENTS_KEEP_CHAT,
            payload,
            Uuid::new_v4(),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeepChatOutcome {
    pub inserted: Vec<Uuid>,
    pub skipped_unsettled: u64,
    pub skipped_duplicate: u64,
}

/// Reads the chat for `thread_id` from `backend`, redacts settled messages, and stores each once.
pub async fn keep_chat_for_thread(
    db: &Database,
    backend: &dyn AgentBackend,
    owner: Uuid,
    thread_id: Uuid,
    on_stored: Option<&dyn AgentMessageHook>,
) -> Result<KeepChatOutcome, Error> {
    let thread = {
        let access = AccessContext::new(owner, Uuid::new_v4());
        let cx = DataContext::open(db, &access)
            .await
            .map_err(|_| Error::Database)?;
        let found = agents::find_thread_by_id(cx.db(), thread_id)
            .await
            .map_err(|_| Error::Database)?;
        cx.commit().await.map_err(|_| Error::Database)?;
        found
    };
    let Some(thread) = thread else {
        return Ok(KeepChatOutcome::default());
    };

    let chat = match backend
        .chat(&OwnerId(owner), &ChatKey(thread.chat_key.clone()))
        .await
    {
        Ok(c) => c,
        Err(BackendError::NotFound) => return Ok(KeepChatOutcome::default()),
        Err(BackendError::Down) => return Err(Error::Unavailable),
        Err(BackendError::WrongOwner) => return Err(Error::InvalidPayload),
        Err(_) => return Err(Error::Unavailable),
    };

    let mut outcome = KeepChatOutcome::default();
    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(db, &access)
        .await
        .map_err(|_| Error::Database)?;

    for msg in &chat.messages {
        if !msg.settled {
            outcome.skipped_unsettled += 1;
            continue;
        }
        let redacted = redact_text(&msg.text);
        if redacted.trim().is_empty() {
            continue;
        }
        let stored = agents::store_message(
            cx.db(),
            &NewAgentMessage {
                thread_id,
                source: MessageSource::Service,
                source_id: &msg.id,
                sender: map_sender(msg.sender),
                body: &redacted,
                created_at: msg.at.map(DateTime::<Utc>::from),
            },
        )
        .await
        .map_err(|_| Error::Database)?;
        if stored.inserted {
            outcome.inserted.push(stored.message_id);
        } else {
            outcome.skipped_duplicate += 1;
        }
    }

    cx.commit().await.map_err(|_| Error::Database)?;

    if !outcome.inserted.is_empty() {
        if let Some(hook) = on_stored {
            hook.on_messages_stored(owner, thread_id, &thread.space_id, &outcome.inserted)
                .await;
        }
    }

    Ok(outcome)
}

impl HostJobs {
    pub(crate) async fn agents_keep_chat(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let thread_id = params
            .get("threadId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(Error::InvalidPayload)?;
        let Some(env) = agents_env() else {
            return Err(Error::Unavailable);
        };
        let Some(backend) = env.backend.backend().await else {
            return Err(Error::Unavailable);
        };
        keep_chat_for_thread(
            &self.db,
            backend.as_ref(),
            actor,
            thread_id,
            env.on_stored.as_deref(),
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn keep_chat_payload_carries_ids_only() {
        let actor = Uuid::new_v4();
        let thread_id = Uuid::new_v4();
        let payload = build_keep_chat_payload(actor, thread_id).unwrap();
        let obj = payload.as_object().unwrap();
        let top_keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
        assert_eq!(
            top_keys,
            BTreeSet::from([
                "actorUserId",
                "jobKind",
                "manifestHash",
                "moduleId",
                "params"
            ])
        );
        let param_obj = obj["params"].as_object().unwrap();
        let param_keys: BTreeSet<&str> = param_obj.keys().map(String::as_str).collect();
        assert_eq!(param_keys, BTreeSet::from(["threadId"]));
        assert_eq!(param_obj["threadId"].as_str(), Some(thread_id.to_string().as_str()));
    }

    #[test]
    fn keep_chat_payload_rejects_free_text_and_extra_keys() {
        let actor = Uuid::new_v4();
        let bad = crate::payload_with(
            actor,
            AGENTS_KEEP_CHAT,
            json!({ "chat_key": "p:alpha" }),
        );
        assert_eq!(
            validate_payload(AGENTS_KEEP_CHAT, &bad),
            Err(Error::InvalidPayload)
        );
    }
}
