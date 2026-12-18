//! Voice requests from a finished recording: the queue the Meetings hand-off uses, and the
//! runner a job starts the reply on.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use moss_chat_store::voice::Request;
use moss_host_jobs::voice_request::{enqueue_voice_request, Dispatch, Settle, VoiceTurns};
use safety_core::access::AccessContext;
use uuid::Uuid;

use crate::runner_data::Start;
use crate::Accounts;

/// Queues the job for a stored request once the server's job queue is up. Before that it
/// refuses, and the Meetings job retries the hand-off.
pub struct HostVoiceQueue {
    queue: &'static OnceLock<Arc<moss_platform_jobs::Queue>>,
}

/// The server's runtime, set once it is up. The hand-off runs on a module thread.
pub static RUNTIME: OnceLock<tokio::runtime::Handle> = OnceLock::new();

impl HostVoiceQueue {
    pub fn new(queue: &'static OnceLock<Arc<moss_platform_jobs::Queue>>) -> Self {
        Self { queue }
    }
}

impl moss_meetings_host::chat::VoiceQueue for HostVoiceQueue {
    fn schedule(&self, owner: Uuid, request: Uuid) -> anyhow::Result<()> {
        let queue = self
            .queue
            .get()
            .ok_or_else(|| anyhow::anyhow!("Chat awaits Main"))?;
        let runtime = RUNTIME
            .get()
            .ok_or_else(|| anyhow::anyhow!("Chat awaits Main"))?;
        runtime
            .block_on(enqueue_voice_request(queue, owner, request, 0))
            .map_err(|_| anyhow::anyhow!("Voice request queue unavailable"))
    }
}

/// Queues `chat.email-notify` after an important email alert is written into Main chat.
pub struct HostEmailAlertQueue {
    queue: &'static OnceLock<Arc<moss_platform_jobs::Queue>>,
}

impl HostEmailAlertQueue {
    pub fn new(queue: &'static OnceLock<Arc<moss_platform_jobs::Queue>>) -> Self {
        Self { queue }
    }
}

impl moss_email_host::alert::AlertNotifyQueue for HostEmailAlertQueue {
    fn notify(&self, owner: Uuid, message: Uuid) -> anyhow::Result<()> {
        let queue = self
            .queue
            .get()
            .ok_or_else(|| anyhow::anyhow!("Chat awaits Main"))?;
        let runtime = RUNTIME
            .get()
            .ok_or_else(|| anyhow::anyhow!("Chat awaits Main"))?;
        runtime
            .block_on(moss_host_jobs::chat_jobs::enqueue_email_notify(
                queue, owner, message,
            ))
            .map_err(|_| anyhow::anyhow!("Email alert notify queue unavailable"))
    }
}

/// The same per-account runner the drawer uses. One runner, so a job's turn and a drawer turn
/// take turns and share the saved conversation.
pub struct RunnerTurns {
    pub accounts: Arc<Accounts>,
}

impl RunnerTurns {
    fn runner(&self, owner: Uuid) -> Result<Arc<crate::runner_data::RunnerShellData>, String> {
        let access = AccessContext::new(owner, Uuid::new_v4());
        self.accounts
            .runner_for(&access)
            .ok_or_else(|| "Chat is not connected to a runner".to_owned())
    }
}

#[async_trait]
impl VoiceTurns for RunnerTurns {
    async fn load(&self, owner: Uuid, request: Uuid) -> Result<Option<Request>, String> {
        let runner = self.runner(owner)?;
        tokio::task::spawn_blocking(move || runner.voice_load(request))
            .await
            .map_err(|e| e.to_string())?
    }

    async fn settle(&self, owner: Uuid, request: Uuid, how: Settle) -> Result<(), String> {
        let runner = self.runner(owner)?;
        tokio::task::spawn_blocking(move || runner.voice_settle(request, how))
            .await
            .map_err(|e| e.to_string())?
    }

    async fn submit(&self, owner: Uuid, request: &Request, boot: Uuid) -> Result<Dispatch, String> {
        let runner = self.runner(owner)?;
        let request = request.clone();
        let started = tokio::task::spawn_blocking(move || runner.start_voice_turn(&request, boot))
            .await
            .map_err(|e| e.to_string())??;
        Ok(match started {
            Start::Started => Dispatch::Started,
            Start::Deferred => Dispatch::Deferred,
            Start::Unclaimed => Dispatch::Unclaimed,
        })
    }
}

#[async_trait]
impl moss_host_jobs::chat_background_jobs::QueuedTurnPort for RunnerTurns {
    async fn dispatch_queued(
        &self,
        owner: Uuid,
        _thread_id: Uuid,
        message_id: Uuid,
    ) -> Result<bool, String> {
        let runner = self.runner(owner)?;
        let started = tokio::task::spawn_blocking(move || runner.start_queued_turn(message_id))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("{e:?}"))?;
        Ok(!matches!(started, Start::Deferred))
    }
}

/// Offers a waiting voice request again as soon as the running turn ends. The job's own 15
/// second retry stays as the fallback.
pub fn wake_when_free(owner: Uuid) -> Arc<dyn Fn(Uuid) + Send + Sync> {
    Arc::new(move |request| {
        let Some(runtime) = RUNTIME.get() else { return };
        runtime.spawn(async move {
            if let Some(queue) = crate::HOST_JOBS.get() {
                if let Err(e) = enqueue_voice_request(queue, owner, request, 1).await {
                    eprintln!("moss-server: could not wake a waiting voice request: {e:?}");
                }
            }
        });
    })
}
