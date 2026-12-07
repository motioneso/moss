//! The chat message that asks an owner to check a low-confidence side. The packaged server
//! connects `PgMainChat`; a host with no chat connected refuses, so the job retries.
use access_context::AccessContext;
use anyhow::{bail, ensure, Result};
use safety_core::db::{DataContext, Database};
use serde_json::Value;
use uuid::Uuid;

pub const NOTICE: &str = "meetings.chat-notice";
const MAX_TEXT_BYTES: usize = 4096;

/// A chat the notice can be posted to. `meeting` and `source_key` together name one reading, so a
/// repeat post of the same reading must not add a second message.
pub trait MainChat: Send + Sync {
    fn post(&self, owner: Uuid, meeting: Uuid, text: &str, source_key: &str) -> Result<()>;
}

/// Used when no chat is connected. Nothing is posted and the caller is told so.
pub struct NoMainChat;
impl MainChat for NoMainChat {
    fn post(&self, _: Uuid, _: Uuid, _: &str, _: &str) -> Result<()> {
        bail!("Chat awaits Main")
    }
}

/// Checks the request shape and returns the text, key and meeting.
pub fn notice(parameters: &Value) -> Result<(&str, &str, Uuid)> {
    let fields = parameters.as_object().filter(|m| m.keys().all(|k| matches!(k.as_str(), "text" | "sourceKey" | "meetingId")));
    let fields = fields.ok_or_else(|| anyhow::anyhow!("Invalid chat notice"))?;
    let text = fields.get("text").and_then(Value::as_str).unwrap_or_default();
    let key = fields.get("sourceKey").and_then(Value::as_str).unwrap_or_default();
    ensure!(!text.is_empty() && text.len() <= MAX_TEXT_BYTES && !text.contains('\0'), "Invalid chat notice");
    ensure!(!key.is_empty() && key.len() <= 128, "Invalid chat notice");
    let meeting = fields.get("meetingId").and_then(Value::as_str).and_then(|m| m.parse::<Uuid>().ok());
    Ok((text, key, meeting.ok_or_else(|| anyhow::anyhow!("Invalid chat notice"))?))
}

const NOTICE_KIND: &str = "side_uncertainty";
const ARRIVAL_CHANNEL: &str = "moss_chat_module_notice_arrival";

/// Writes the notice and its assistant message into the owner's Main thread, as the signed-in
/// owner under row-level security. The unique notice receipt makes a repeat post a no-op, and a
/// notice whose recording is gone posts nothing.
pub struct PgMainChat {
    database: Database,
    runtime: tokio::runtime::Runtime,
}
impl PgMainChat {
    pub fn new(database: Database) -> Result<Self> {
        Ok(Self { database, runtime: tokio::runtime::Runtime::new()? })
    }

    async fn store(&self, owner: Uuid, meeting: Uuid, text: &str, key: &str) -> Result<()> {
        let cx = DataContext::open(&self.database, &AccessContext::new(owner, "meetings-chat-notice")).await.map_err(|_| anyhow::anyhow!("Chat store unavailable"))?;
        let db = cx.db();
        // A recording deleted since the job queued has nothing left to review.
        if db.query_opt("SELECT 1 FROM app.meeting_recording_metadata WHERE meeting_id = $1", &[&meeting]).await?.is_none() {
            return Ok(());
        }
        // Same lock Chat takes before it picks or creates the owner's thread.
        db.execute(
            "SELECT pg_advisory_xact_lock(hashtextextended('chat:thread-selection:' || app.current_actor_user_id()::text || ':drawer', 0))",
            &[],
        )
        .await?;
        let main = db
            .query_opt("SELECT id FROM app.chat_threads WHERE owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND is_main AND NOT incognito", &[])
            .await?;
        let thread: Uuid = match main {
            Some(row) => row.get(0),
            None => {
                let id = Uuid::new_v4();
                db.execute(
                    "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
                     VALUES ($1, app.current_actor_user_id(), 'Main', false, 'drawer', true, to_timestamp(0))",
                    &[&id],
                )
                .await?;
                id
            }
        };
        let seen = db
            .query_opt(
                "SELECT 1 FROM app.chat_module_notices WHERE owner_user_id = app.current_actor_user_id()
                 AND module_id = 'meetings' AND source_id = $1 AND source_version = $2 AND notice_kind = $3",
                &[&meeting, &key, &NOTICE_KIND],
            )
            .await?;
        if seen.is_some() {
            return Ok(());
        }
        let (notice, message) = (Uuid::new_v4(), Uuid::new_v4());
        db.execute(
            "INSERT INTO app.chat_module_notices (id, owner_user_id, module_id, source_id, source_version, notice_kind, thread_id, message_id, actions)
             VALUES ($1, app.current_actor_user_id(), 'meetings', $2, $3, $4, $5, $6, '[]'::jsonb)",
            &[&notice, &meeting, &key, &NOTICE_KIND, &thread, &message],
        )
        .await?;
        let origin = serde_json::json!({"origin": {"version": 1, "kind": "module_notice", "noticeId": notice.to_string(), "moduleId": "meetings",
            "sourceId": meeting.to_string(), "sourceVersion": key, "noticeKind": NOTICE_KIND, "actions": []}});
        db.execute(
            "INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata, tool_metadata)
             VALUES ($1, $2, app.current_actor_user_id(), 'assistant', 'stored', $3, $4, '{\"selectedTools\":[]}'::jsonb)",
            &[&message, &thread, &text, &origin],
        )
        .await?;
        let arrival = serde_json::json!({"actorUserId": owner.to_string(), "threadId": thread.to_string(), "messageId": message.to_string()}).to_string();
        db.execute("SELECT pg_notify($1, $2)", &[&ARRIVAL_CHANNEL, &arrival]).await?;
        cx.commit().await.map_err(|_| anyhow::anyhow!("Chat store unavailable"))?;
        Ok(())
    }
}
impl MainChat for PgMainChat {
    fn post(&self, owner: Uuid, meeting: Uuid, text: &str, source_key: &str) -> Result<()> {
        self.runtime.block_on(self.store(owner, meeting, text, source_key))
    }
}

pub const VOICE: &str = "meetings.chat-voice";

/// A finished voice recording, ready for Chat. The shape is a guess made before Chat is
/// ported, and Chat may ask for a different one. `state` is `queued`, `ready-to-send` or `no-speech`.
pub struct VoiceRequest<'a> {
    pub source_device_id: &'a str,
    pub recording_id: &'a str,
    pub fingerprint: &'a str,
    pub transcript: &'a str,
    pub captured_at: Option<&'a str>,
    pub automatic: bool,
    pub state: &'a str,
}

/// The Chat side of the voice hand-off. A repeat of the same device and recording must return
/// the same request id.
pub trait VoiceChat: Send + Sync {
    fn hand_off(&self, owner: Uuid, request: &VoiceRequest) -> Result<String>;
}

/// Used until Chat is ported. The job keeps the transcript and retries.
pub struct NoVoiceChat;
impl VoiceChat for NoVoiceChat {
    fn hand_off(&self, _: Uuid, _: &VoiceRequest) -> Result<String> {
        bail!("Chat awaits Main")
    }
}

/// Checks the request shape and returns the owned parts the trait needs.
pub fn voice(parameters: &Value) -> Result<VoiceRequest<'_>> {
    let map = parameters.as_object().filter(|m| {
        m.len() == 7
            && ["sourceDeviceId", "recordingId", "fingerprint", "transcript", "capturedAt", "automatic", "state"]
                .iter()
                .all(|k| m.contains_key(*k))
    });
    let map = map.ok_or_else(|| anyhow::anyhow!("Invalid voice request"))?;
    let text = |key: &str| map[key].as_str().ok_or_else(|| anyhow::anyhow!("Invalid voice request"));
    let transcript = text("transcript")?;
    ensure!(transcript.len() <= 32_768 && !transcript.contains('\0'), "Invalid voice request");
    let state = text("state")?;
    ensure!(["queued", "ready-to-send", "no-speech"].contains(&state), "Invalid voice request");
    Ok(VoiceRequest {
        source_device_id: text("sourceDeviceId")?,
        recording_id: text("recordingId")?,
        fingerprint: text("fingerprint")?,
        transcript,
        captured_at: map["capturedAt"].as_str(),
        automatic: map["automatic"].as_bool().ok_or_else(|| anyhow::anyhow!("Invalid voice request"))?,
        state,
    })
}
