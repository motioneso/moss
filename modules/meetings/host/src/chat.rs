//! The chat message that asks an owner to check a low-confidence side. The packaged server
//! connects `PgMainChat`; a host with no chat connected refuses, so the job retries.
use access_context::AccessContext;
use anyhow::{bail, ensure, Result};
use moss_chat_store as chat_store;
use moss_chat_store::voice as voice_store;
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
    let fields = parameters.as_object().filter(|m| {
        m.keys()
            .all(|k| matches!(k.as_str(), "text" | "sourceKey" | "meetingId"))
    });
    let fields = fields.ok_or_else(|| anyhow::anyhow!("Invalid chat notice"))?;
    let text = fields
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let key = fields
        .get("sourceKey")
        .and_then(Value::as_str)
        .unwrap_or_default();
    ensure!(
        !text.is_empty() && text.len() <= MAX_TEXT_BYTES && !text.contains('\0'),
        "Invalid chat notice"
    );
    ensure!(!key.is_empty() && key.len() <= 128, "Invalid chat notice");
    let meeting = fields
        .get("meetingId")
        .and_then(Value::as_str)
        .and_then(|m| m.parse::<Uuid>().ok());
    Ok((
        text,
        key,
        meeting.ok_or_else(|| anyhow::anyhow!("Invalid chat notice"))?,
    ))
}

const NOTICE_KIND: &str = "side_uncertainty";

/// Writes the notice and its assistant message into the owner's Main thread, as the signed-in
/// owner under row-level security. The unique notice receipt makes a repeat post a no-op, and a
/// notice whose recording is gone posts nothing.
pub struct PgMainChat {
    database: Database,
    runtime: tokio::runtime::Runtime,
}
impl PgMainChat {
    pub fn new(database: Database) -> Result<Self> {
        Ok(Self {
            database,
            runtime: tokio::runtime::Runtime::new()?,
        })
    }

    async fn store(&self, owner: Uuid, meeting: Uuid, text: &str, key: &str) -> Result<()> {
        let cx = DataContext::open(
            &self.database,
            &AccessContext::new(owner, "meetings-chat-notice"),
        )
        .await
        .map_err(|_| anyhow::anyhow!("Chat store unavailable"))?;
        let db = cx.db();
        // A recording deleted since the job queued has nothing left to review.
        if db
            .query_opt(
                "SELECT 1 FROM app.meeting_recording_metadata WHERE meeting_id = $1",
                &[&meeting],
            )
            .await?
            .is_none()
        {
            return Ok(());
        }
        let thread = chat_store::ensure_main(db).await?;
        let notice = chat_store::Notice {
            module_id: "meetings",
            source_id: meeting,
            source_version: key,
            notice_kind: NOTICE_KIND,
        };
        if chat_store::notice_exists(db, &notice).await? {
            return Ok(());
        }
        let message = Uuid::new_v4();
        let receipt = chat_store::insert_notice_receipt(db, &notice, thread, message).await?;
        let origin = chat_store::notice_origin(receipt, &notice);
        chat_store::insert_assistant_message(db, thread, message, text, Some(&origin), None)
            .await?;
        chat_store::notify_arrival(
            db,
            chat_store::NOTICE_ARRIVAL_CHANNEL,
            owner,
            thread,
            message,
        )
        .await?;
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Chat store unavailable"))?;
        Ok(())
    }
}
impl MainChat for PgMainChat {
    fn post(&self, owner: Uuid, meeting: Uuid, text: &str, source_key: &str) -> Result<()> {
        self.runtime
            .block_on(self.store(owner, meeting, text, source_key))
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

/// Used when no chat is connected. The job keeps the transcript and retries.
pub struct NoVoiceChat;
impl VoiceChat for NoVoiceChat {
    fn hand_off(&self, _: Uuid, _: &VoiceRequest) -> Result<String> {
        bail!("Chat awaits Main")
    }
}

/// Queues the job that turns a stored voice request into a reply. Carries the request id only.
pub trait VoiceQueue: Send + Sync {
    fn schedule(&self, owner: Uuid, request: Uuid) -> Result<()>;
}

/// Writes the request row in the owner's Main thread as that owner, under row-level security,
/// then queues its job. A repeat of the same recording returns the same id, and queues the job
/// again only while the request is still waiting, so a hand-off that failed to queue recovers on
/// the Meetings job's retry. Admission is Chat's: every spoken request auto-sends and a
/// transcript with no words is stored as `no-speech`, whatever state Meetings guessed.
pub struct PgVoiceChat {
    database: Database,
    queue: std::sync::Arc<dyn VoiceQueue>,
    runtime: tokio::runtime::Runtime,
}
impl PgVoiceChat {
    pub fn new(database: Database, queue: std::sync::Arc<dyn VoiceQueue>) -> Result<Self> {
        Ok(Self {
            database,
            queue,
            runtime: tokio::runtime::Runtime::new()?,
        })
    }

    async fn admit(&self, owner: Uuid, request: &VoiceRequest<'_>) -> Result<(Uuid, bool)> {
        let captured_at = match request.captured_at {
            Some(at) => Some(
                chrono::DateTime::parse_from_rfc3339(at)
                    .map_err(|_| anyhow::anyhow!("Invalid voice request"))?
                    .to_utc(),
            ),
            None => None,
        };
        let input = voice_store::Input {
            source_device_id: request.source_device_id,
            recording_id: request.recording_id,
            source_fingerprint: request.fingerprint,
            transcript_revision: 1,
            transcript: request.transcript,
            captured_at,
            automatic: request.automatic,
        };
        let cx = DataContext::open(
            &self.database,
            &AccessContext::new(owner, "meetings-chat-voice"),
        )
        .await
        .map_err(|_| anyhow::anyhow!("Chat store unavailable"))?;
        let thread = chat_store::ensure_main(cx.db()).await?;
        let (row, _) = match voice_store::admit(cx.db(), thread, &input, chrono::Utc::now()).await?
        {
            Ok(admitted) => admitted,
            Err(voice_store::Refused::Invalid) => bail!("Invalid voice request"),
            Err(voice_store::Refused::Conflict) => {
                bail!("Voice request source or transcript changed")
            }
        };
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Chat store unavailable"))?;
        Ok((row.id, row.state == "queued"))
    }
}
impl VoiceChat for PgVoiceChat {
    fn hand_off(&self, owner: Uuid, request: &VoiceRequest) -> Result<String> {
        let (id, queued) = self.runtime.block_on(self.admit(owner, request))?;
        if queued {
            self.queue.schedule(owner, id)?;
        }
        Ok(id.to_string())
    }
}

/// Checks the request shape and returns the owned parts the trait needs.
pub fn voice(parameters: &Value) -> Result<VoiceRequest<'_>> {
    let map = parameters.as_object().filter(|m| {
        m.len() == 7
            && [
                "sourceDeviceId",
                "recordingId",
                "fingerprint",
                "transcript",
                "capturedAt",
                "automatic",
                "state",
            ]
            .iter()
            .all(|k| m.contains_key(*k))
    });
    let map = map.ok_or_else(|| anyhow::anyhow!("Invalid voice request"))?;
    let text = |key: &str| {
        map[key]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Invalid voice request"))
    };
    let transcript = text("transcript")?;
    ensure!(
        transcript.len() <= 32_768 && !transcript.contains('\0'),
        "Invalid voice request"
    );
    let state = text("state")?;
    ensure!(
        ["queued", "ready-to-send", "no-speech"].contains(&state),
        "Invalid voice request"
    );
    Ok(VoiceRequest {
        source_device_id: text("sourceDeviceId")?,
        recording_id: text("recordingId")?,
        fingerprint: text("fingerprint")?,
        transcript,
        captured_at: map["capturedAt"].as_str(),
        automatic: map["automatic"]
            .as_bool()
            .ok_or_else(|| anyhow::anyhow!("Invalid voice request"))?,
        state,
    })
}
