//! Per-message embedding for agent chats (`agents.embed-message`) and the `AgentMessageHook`
//! implementation that wires `agents.keep-chat` and `agents.import` into P7 memory.
//!
//! Unlike `chat.embed-turn` (which keeps one chunk per drawer thread under `source_kind = 'chat'`),
//! agent chat embedding writes one chunk per message under `source_kind = 'agent_chat'` and
//! `source_path = '<thread_id>/<message_id>'`. It never deletes another message's chunk, and
//! automatic main-chat recall (`source_kind = 'chat'`) never reads it.

use std::sync::{Arc, OnceLock};

use access_context::AccessContext;
use async_trait::async_trait;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use safety_core::db::{DataContext, Database};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::agents_keep::{validate_payload, AgentMessageHook};
use crate::chat_jobs::db;
use crate::extract_facts::enqueue_extract_facts;
use crate::model_jobs::ModelPort;
use crate::HostJobs;

pub const AGENTS_EMBED_MESSAGE: &str = "agents.embed-message";
pub const AGENT_CHAT_SOURCE_KIND: &str = "agent_chat";

/// Chunk source path for a single agent chat message: `<thread_id>/<message_id>`.
pub fn chunk_source_path(thread_id: Uuid, message_id: Uuid) -> String {
    format!("{thread_id}/{message_id}")
}

fn strip_control(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect()
}

/// Builds and validates a strictly UUID-only payload for `agents.embed-message`.
pub fn build_embed_message_payload(
    actor: Uuid,
    thread_id: Uuid,
    message_id: Uuid,
) -> Result<Value, Error> {
    let payload = crate::payload_with(
        actor,
        AGENTS_EMBED_MESSAGE,
        json!({ "threadId": thread_id, "messageId": message_id }),
    );
    validate_payload(AGENTS_EMBED_MESSAGE, &payload)?;
    Ok(payload)
}

/// Enqueues one `agents.embed-message` job for `(thread_id, message_id)` under `actor`.
pub async fn enqueue_embed_message(
    queue: &Queue,
    actor: Uuid,
    thread_id: Uuid,
    message_id: Uuid,
) -> Result<(), Error> {
    let payload = build_embed_message_payload(actor, thread_id, message_id)?;
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            AGENTS_EMBED_MESSAGE,
            payload,
            Uuid::new_v5(&message_id, b"agents.embed-message"),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// Embeds one stored agent chat message into `app.memory_chunks` under `source_kind = 'agent_chat'`
/// and `source_path = '<thread_id>/<message_id>'`. Never deletes another message's chunk.
/// Returns `Ok(true)` when a chunk was written, `Ok(false)` when skipped (missing, empty, or
/// unchanged hash).
pub async fn embed_agent_message(
    database: &Database,
    model: &dyn ModelPort,
    actor: Uuid,
    thread_id: Uuid,
    message_id: Uuid,
) -> Result<bool, Error> {
    let path = chunk_source_path(thread_id, message_id);
    let (body, hash) = {
        let access = AccessContext::new(actor, Uuid::new_v4());
        let cx = DataContext::open(database, &access).await.map_err(db)?;
        let row = cx
            .db()
            .query_opt(
                "SELECT m.body
                   FROM app.chat_messages m
                   JOIN app.chat_threads t ON t.id = m.thread_id
                  WHERE m.id = $1
                    AND m.thread_id = $2
                    AND m.owner_user_id = app.current_actor_user_id()
                    AND t.owner_user_id = app.current_actor_user_id()
                    AND t.surface = 'agent'
                    AND m.status = 'stored'",
                &[&message_id, &thread_id],
            )
            .await
            .map_err(db)?;
        let Some(row) = row else {
            cx.commit().await.map_err(db)?;
            return Ok(false);
        };
        let body: String = row.get(0);
        if body.trim().is_empty() {
            cx.commit().await.map_err(db)?;
            return Ok(false);
        }
        let hash = format!("{:x}", Sha256::digest(body.as_bytes()));
        let seen = cx
            .db()
            .query_opt(
                "SELECT file_hash
                   FROM app.memory_file_index
                  WHERE owner_user_id = app.current_actor_user_id()
                    AND source_kind = $1
                    AND source_path = $2",
                &[&AGENT_CHAT_SOURCE_KIND, &path],
            )
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)?;
        if seen.is_some_and(|r| r.get::<_, String>(0) == hash) {
            return Ok(false);
        }
        (body, hash)
    };

    let embedded = model.embed_document(actor, &body).await?;
    let stored_text = strip_control(&body);
    let vector = format!(
        "[{}]",
        embedded
            .vector
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );

    let access = AccessContext::new(actor, Uuid::new_v4());
    let cx = DataContext::open(database, &access).await.map_err(db)?;
    cx.db()
        .execute(
            "DELETE FROM app.memory_chunks
              WHERE owner_user_id = app.current_actor_user_id()
                AND source_kind = $1
                AND source_path = $2",
            &[&AGENT_CHAT_SOURCE_KIND, &path],
        )
        .await
        .map_err(db)?;
    cx.db()
        .execute(
            "INSERT INTO app.memory_chunks(
                owner_user_id, source_kind, source_path, line_start, line_end,
                content_hash, text, embedding, embed_model_name, embed_model_version,
                managed_snapshot
             )
             VALUES(
                app.current_actor_user_id(), $1, $2, 0, 0,
                $3, $4, $5::text::vector, $6, $7, NULL
             )",
            &[
                &AGENT_CHAT_SOURCE_KIND,
                &path,
                &hash,
                &stored_text,
                &vector,
                &embedded.model,
                &embedded.version,
            ],
        )
        .await
        .map_err(db)?;
    cx.db()
        .execute(
            "INSERT INTO app.memory_file_index(
                owner_user_id, source_kind, source_path, file_hash, chunk_count,
                embed_model_name, embed_model_version, ingested_at
             )
             VALUES(
                app.current_actor_user_id(), $1, $2, $3, 1, $4, $5, now()
             )
             ON CONFLICT(owner_user_id, source_kind, source_path) DO UPDATE
                SET file_hash = excluded.file_hash,
                    chunk_count = 1,
                    embed_model_name = excluded.embed_model_name,
                    embed_model_version = excluded.embed_model_version,
                    ingested_at = now()",
            &[
                &AGENT_CHAT_SOURCE_KIND,
                &path,
                &hash,
                &embedded.model,
                &embedded.version,
            ],
        )
        .await
        .map_err(db)?;
    cx.commit().await.map_err(db)?;
    Ok(true)
}

/// P7 `AgentMessageHook` implementation: enqueues `agents.embed-message` for every newly stored
/// message, and enqueues `chat.extract-facts` for the thread when the space's `learn_facts` switch
/// is on.
pub struct AgentMemoryHook {
    db: Database,
    queue: Arc<OnceLock<Arc<Queue>>>,
}

impl AgentMemoryHook {
    pub fn new(db: Database, queue: Arc<Queue>) -> Self {
        let slot = Arc::new(OnceLock::new());
        let _ = slot.set(queue);
        Self { db, queue: slot }
    }

    /// Creates a hook whose queue is populated once `moss_host_jobs::start` returns.
    pub fn deferred(db: Database) -> (Self, Arc<OnceLock<Arc<Queue>>>) {
        let slot = Arc::new(OnceLock::new());
        (
            Self {
                db,
                queue: slot.clone(),
            },
            slot,
        )
    }
}

#[async_trait]
impl AgentMessageHook for AgentMemoryHook {
    async fn on_messages_stored(
        &self,
        owner: Uuid,
        thread_id: Uuid,
        space_id: &str,
        inserted_message_ids: &[Uuid],
    ) {
        if inserted_message_ids.is_empty() {
            return;
        }
        let Some(queue) = self.queue.get() else {
            return;
        };

        for &message_id in inserted_message_ids {
            let _ = enqueue_embed_message(queue, owner, thread_id, message_id).await;
        }

        // Enqueue fact extraction only when this space's learn_facts switch is on.
        // Pair each newly inserted assistant message with the most recent user message at or
        // before it in the thread (falling back to the reply itself when none precedes it), so
        // multi-turn batches and history imports extract every turn in chronological order.
        let pairs: Vec<(Uuid, Uuid)> = {
            let access = AccessContext::new(owner, Uuid::new_v4());
            let Ok(cx) = DataContext::open(&self.db, &access).await else {
                return;
            };
            let learn_facts: bool = cx
                .db()
                .query_opt(
                    "SELECT learn_facts
                       FROM app.agent_spaces
                      WHERE owner_user_id = app.current_actor_user_id()
                        AND space_id = $1",
                    &[&space_id],
                )
                .await
                .ok()
                .flatten()
                .map(|r| r.get(0))
                .unwrap_or(false);
            if !learn_facts {
                let _ = cx.commit().await;
                return;
            }

            let assistant_rows = cx
                .db()
                .query(
                    "SELECT id, created_at
                       FROM app.chat_messages
                      WHERE thread_id = $1
                        AND owner_user_id = app.current_actor_user_id()
                        AND status = 'stored'
                        AND role = 'assistant'
                        AND id = ANY($2)
                      ORDER BY created_at ASC, id ASC",
                    &[&thread_id, &inserted_message_ids],
                )
                .await
                .unwrap_or_default();

            let mut out = Vec::with_capacity(assistant_rows.len());
            for row in assistant_rows {
                let assistant_id: Uuid = row.get(0);
                let created_at: chrono::DateTime<Utc> = row.get(1);
                let preceding_user: Option<Uuid> = cx
                    .db()
                    .query_opt(
                        "SELECT id
                           FROM app.chat_messages
                          WHERE thread_id = $1
                            AND owner_user_id = app.current_actor_user_id()
                            AND status = 'stored'
                            AND role = 'user'
                            AND (created_at < $2 OR (created_at = $2 AND id < $3))
                          ORDER BY created_at DESC, id DESC
                          LIMIT 1",
                        &[&thread_id, &created_at, &assistant_id],
                    )
                    .await
                    .ok()
                    .flatten()
                    .map(|r| r.get(0));
                out.push((preceding_user.unwrap_or(assistant_id), assistant_id));
            }
            let _ = cx.commit().await;
            out
        };

        for (user_id, assistant_id) in pairs {
            let _ = enqueue_extract_facts(queue, owner, thread_id, user_id, assistant_id).await;
        }
    }
}

impl HostJobs {
    pub(crate) async fn agents_embed_message(
        &self,
        actor: Uuid,
        params: &Value,
    ) -> Result<(), Error> {
        let thread_id = params
            .get("threadId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(Error::InvalidPayload)?;
        let message_id = params
            .get("messageId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(Error::InvalidPayload)?;
        let model = self.model.as_deref().ok_or(Error::Unavailable)?;
        embed_agent_message(&self.db, model, actor, thread_id, message_id)
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn embed_message_payload_carries_ids_only() {
        let actor = Uuid::new_v4();
        let thread_id = Uuid::new_v4();
        let message_id = Uuid::new_v4();
        let payload = build_embed_message_payload(actor, thread_id, message_id).unwrap();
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
        assert_eq!(param_keys, BTreeSet::from(["messageId", "threadId"]));
    }

    #[test]
    fn embed_message_payload_rejects_text_fields() {
        let actor = Uuid::new_v4();
        let bad = crate::payload_with(
            actor,
            AGENTS_EMBED_MESSAGE,
            json!({ "threadId": Uuid::new_v4(), "messageId": Uuid::new_v4(), "body": "secret" }),
        );
        assert_eq!(
            validate_payload(AGENTS_EMBED_MESSAGE, &bad),
            Err(Error::InvalidPayload)
        );
    }

    #[test]
    fn chunk_source_path_is_thread_slash_message() {
        let t = Uuid::nil();
        let m = Uuid::from_u128(1);
        assert_eq!(chunk_source_path(t, m), format!("{t}/{m}"));
    }
}
