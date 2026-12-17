//! Metadata-only background jobs for long chat turns (`chat.job-notify`) and queued follow-up
//! turns (`chat.queued-turn`).
//!
//! Payloads carry actor/resource UUIDs and a fixed enum only — never prompts, message text, tool
//! output, private content, or secrets.

use std::sync::{Arc, RwLock};

use access_context::AccessContext;
use async_trait::async_trait;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error};
use safety_core::db::DataContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::chat_jobs::{self, NewNotice};
use crate::HostJobs;

pub const CHAT_JOB_NOTIFY: &str = "chat.job-notify";
pub const CHAT_QUEUED_TURN: &str = "chat.queued-turn";

pub const NOTICE_KINDS: [&str; 4] = ["finished", "stopped", "failed", "approval_needed"];

/// Callback into the shell server's per-account chat runner for starting a queued turn.
#[async_trait]
pub trait QueuedTurnPort: Send + Sync {
    /// Attempts to start queued `message_id` in `thread_id` for `owner`.
    /// Returns `Ok(true)` if started or already dismissed/promoted, `Ok(false)` if a job is still
    /// running for this account.
    async fn dispatch_queued(
        &self,
        owner: Uuid,
        thread_id: Uuid,
        message_id: Uuid,
    ) -> Result<bool, String>;
}

static QUEUED_TURN_PORT: RwLock<Option<Arc<dyn QueuedTurnPort>>> = RwLock::new(None);

/// Registers the server's queued-turn runner so `chat.queued-turn` jobs can start waiting messages.
pub fn set_queued_turn_port(port: Arc<dyn QueuedTurnPort>) {
    if let Ok(mut slot) = QUEUED_TURN_PORT.write() {
        *slot = Some(port);
    }
}

/// Builds a strictly metadata-only payload for `chat.job-notify`.
pub fn build_job_notify_payload(
    actor: Uuid,
    thread_id: Uuid,
    turn_id: Uuid,
    notice_kind: &str,
) -> Result<Value, Error> {
    if !NOTICE_KINDS.contains(&notice_kind) {
        return Err(Error::InvalidPayload);
    }
    let payload = crate::payload_with(
        actor,
        CHAT_JOB_NOTIFY,
        json!({
            "threadId": thread_id,
            "turnId": turn_id,
            "noticeKind": notice_kind,
        }),
    );
    validate_ids_only_payload(CHAT_JOB_NOTIFY, &payload)?;
    Ok(payload)
}

/// Builds a strictly metadata-only payload for `chat.queued-turn`.
pub fn build_queued_turn_payload(
    actor: Uuid,
    thread_id: Uuid,
    message_id: Uuid,
) -> Result<Value, Error> {
    let payload = crate::payload_with(
        actor,
        CHAT_QUEUED_TURN,
        json!({
            "threadId": thread_id,
            "messageId": message_id,
        }),
    );
    validate_ids_only_payload(CHAT_QUEUED_TURN, &payload)?;
    Ok(payload)
}

/// Verifies a chat background job payload carries only declared IDs and fixed enum values.
/// Any free text, prompt, tool output, private content, or extra key is rejected.
pub fn validate_ids_only_payload(queue: &str, payload: &Value) -> Result<(), Error> {
    let spec = crate::queue_specs()
        .into_iter()
        .find(|s| s.name == queue)
        .ok_or(Error::InvalidDeclaration)?;
    spec.parse_payload(payload.clone())?;
    Ok(())
}

/// Enqueues a notification job for a background chat job event (IDs + fixed enum only).
pub async fn enqueue_job_notify(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    thread_id: Uuid,
    turn_id: Uuid,
    notice_kind: &str,
) -> Result<(), Error> {
    let payload = build_job_notify_payload(actor, thread_id, turn_id, notice_kind)?;
    let key_input = format!("{CHAT_JOB_NOTIFY}:{turn_id}:{notice_kind}");
    let key = Uuid::new_v5(&actor, key_input.as_bytes());
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            CHAT_JOB_NOTIFY,
            payload,
            key,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// Enqueues a queued-turn dispatch job (IDs only; message text stays in Postgres under RLS).
pub async fn enqueue_queued_turn(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    thread_id: Uuid,
    message_id: Uuid,
) -> Result<(), Error> {
    let payload = build_queued_turn_payload(actor, thread_id, message_id)?;
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            CHAT_QUEUED_TURN,
            payload,
            message_id,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

fn uuid_param(params: &Value, key: &str) -> Result<Uuid, Error> {
    params[key]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or(Error::InvalidPayload)
}

impl HostJobs {
    pub(crate) async fn chat_job_notify(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let thread_id = uuid_param(params, "threadId")?;
        let turn_id = uuid_param(params, "turnId")?;
        let notice_kind = params["noticeKind"].as_str().ok_or(Error::InvalidPayload)?;
        if !NOTICE_KINDS.contains(&notice_kind) {
            return Err(Error::InvalidPayload);
        }
        let access = AccessContext::new(actor, Uuid::new_v4());
        let cx = DataContext::open(&self.db, &access)
            .await
            .map_err(chat_jobs::db)?;
        if !moss_chat_store::owns_thread(cx.db(), thread_id)
            .await
            .map_err(chat_jobs::db)?
        {
            cx.commit().await.map_err(chat_jobs::db)?;
            return Ok(());
        }
        let (title, body) = match notice_kind {
            "finished" => (
                "Moss finished your job",
                "Open chat to review what Moss completed.",
            ),
            "approval_needed" => (
                "Moss needs your approval",
                "A background chat job is waiting for your approval to continue.",
            ),
            "failed" => (
                "Moss job couldn't finish",
                "Open chat to see where the job stopped.",
            ),
            "stopped" => (
                "Moss job stopped",
                "Open chat to see what completed before it stopped.",
            ),
            _ => return Err(Error::InvalidPayload),
        };
        let reply_msg: Option<Uuid> = cx
            .db()
            .query_opt(
                "SELECT id FROM app.chat_messages
                  WHERE thread_id = $1 AND owner_user_id = $2
                    AND role = 'assistant' AND tool_metadata->>'turnId' = $3
                  ORDER BY created_at DESC LIMIT 1",
                &[&thread_id, &actor, &turn_id.to_string()],
            )
            .await
            .map_err(chat_jobs::db)?
            .map(|r| r.get(0));
        let href = Some(match reply_msg {
            Some(msg_id) => format!("/chat/messages/{msg_id}"),
            None => "/today".to_owned(),
        });
        let event_key = format!("chat:job:{turn_id}:{notice_kind}");
        chat_jobs::notify(
            self,
            cx,
            actor,
            NewNotice {
                module: "chat",
                title,
                body,
                event_key,
                href,
                metadata: json!({
                    "kind": "chat_background_job",
                    "noticeKind": notice_kind,
                    "threadId": thread_id,
                    "turnId": turn_id,
                }),
                quiet_ok: notice_kind == "approval_needed",
            },
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn chat_queued_turn(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let thread_id = uuid_param(params, "threadId")?;
        let message_id = uuid_param(params, "messageId")?;
        let port = QUEUED_TURN_PORT
            .read()
            .ok()
            .and_then(|slot| slot.clone());
        let Some(port) = port else {
            return Ok(());
        };
        let started = port
            .dispatch_queued(actor, thread_id, message_id)
            .await
            .map_err(|_| Error::Unavailable)?;
        if !started {
            // The account's job is still running; return retryable Unavailable so the queue
            // retries until the account is free instead of marking the job done prematurely.
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_notify_payload_holds_ids_and_fixed_enum_only() {
        let actor = Uuid::new_v4();
        let thread = Uuid::new_v4();
        let turn = Uuid::new_v4();
        let payload = build_job_notify_payload(actor, thread, turn, "finished").unwrap();
        assert_eq!(payload["actorUserId"].as_str(), Some(actor.to_string().as_str()));
        let params = payload["params"].as_object().unwrap();
        let mut keys: Vec<&str> = params.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["noticeKind", "threadId", "turnId"]);
        assert!(validate_ids_only_payload(CHAT_JOB_NOTIFY, &payload).is_ok());

        // Injecting prompt text, tool output, private content, or a secret MUST be rejected.
        let fake_secret = format!("secret-prompt-text-{}", "X".repeat(16));
        for forbidden_key in ["prompt", "text", "output", "secret", "summary"] {
            let mut leaked = payload.clone();
            leaked["params"][forbidden_key] = json!(fake_secret);
            assert_eq!(
                validate_ids_only_payload(CHAT_JOB_NOTIFY, &leaked),
                Err(Error::InvalidPayload),
                "payload with {forbidden_key} must be rejected"
            );
        }

        // Replacing an ID or enum with free text MUST be rejected.
        let mut bad_enum = payload.clone();
        bad_enum["params"]["noticeKind"] = json!("User asked about private tax return");
        assert_eq!(
            validate_ids_only_payload(CHAT_JOB_NOTIFY, &bad_enum),
            Err(Error::InvalidPayload)
        );
        let mut bad_id = payload.clone();
        bad_id["params"]["turnId"] = json!("not-a-uuid-prompt-leak");
        assert_eq!(
            validate_ids_only_payload(CHAT_JOB_NOTIFY, &bad_id),
            Err(Error::InvalidPayload)
        );
    }

    #[test]
    fn queued_turn_payload_holds_ids_only() {
        let actor = Uuid::new_v4();
        let thread = Uuid::new_v4();
        let msg = Uuid::new_v4();
        let payload = build_queued_turn_payload(actor, thread, msg).unwrap();
        let params = payload["params"].as_object().unwrap();
        let mut keys: Vec<&str> = params.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["messageId", "threadId"]);
        assert!(validate_ids_only_payload(CHAT_QUEUED_TURN, &payload).is_ok());

        let mut leaked = payload.clone();
        leaked["params"]["body"] = json!("private message content");
        assert_eq!(
            validate_ids_only_payload(CHAT_QUEUED_TURN, &leaked),
            Err(Error::InvalidPayload)
        );
    }

    #[test]
    fn preferences_export_excludes_internal_chat_job_and_queue_keys() {
        let sql = crate::export_sql::QUERIES
            .iter()
            .find(|(name, _)| *name == "preferences")
            .map(|(_, sql)| *sql)
            .expect("preferences query present in export_sql::QUERIES");
        assert!(sql.contains("chat.active\\_job:%"));
        assert!(sql.contains("chat.queued\\_msg:%"));
    }
}
