//! `chat.voice-request`: turns one stored voice request into a reply in the owner's Main thread.
//!
//! Ported from `voice-request-jobs.ts` and `voice-request-service.ts`. The payload carries the
//! request id only. The transcript is read back from the owner's own row, so it never travels
//! through the queue. Starting the turn belongs to the drawer's own runner, behind `VoiceTurns`.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use chrono::{Duration, Utc};
use moss_chat_store::voice::{self, Request};
use moss_platform_contracts::{Actor, Error};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::chat_jobs::db;
use crate::HostJobs;

pub const VOICE_REQUEST: &str = "chat.voice-request";

/// The old queue retried 20,160 times a minute apart, which is two weeks. The queue table caps
/// its own retries at 100, so the job re-queues itself each minute until the request is two
/// weeks old.
pub const RETRY_LIMIT: u32 = 100;
pub const RETRY_DELAY_SECONDS: u32 = 60;
/// How long one request may keep being offered again, in seconds.
/// The wait counter counts quarter minutes, so a 15 second defer is not rounded up to a minute.
pub const WAIT_UNIT_SECONDS: i64 = 15;
pub const RETRY_WINDOW_UNITS: i64 = 14 * 24 * 60 * 60 / WAIT_UNIT_SECONDS;
/// A started turn that has not settled its request after this long is treated as lost, as the
/// old job's 15 minute expiry did.
pub const TURN_LOST_SECONDS: i64 = 900;
/// How long after a turn starts the job looks again. A server restart mid-turn leaves the
/// request dispatching, and this look is what interrupts it.
pub const WATCH_SECONDS: i64 = 120;
/// How long a request waits when Main cannot take it yet.
pub const DEFER_SECONDS: i64 = 15;

/// What the runner did with a request it was offered.
#[derive(Debug, PartialEq, Eq)]
pub enum Dispatch {
    /// A turn is running, or Main is not the conversation the drawer shows. The request is
    /// still queued and must be offered again.
    Deferred,
    /// The request was no longer waiting, so nothing started.
    Unclaimed,
    /// The request was claimed and its turn is running. The runner saves the reply, and marks
    /// the request replied or interrupted when the turn ends.
    Started,
}

/// A change to a request that the job decides on and the port applies.
#[derive(Debug, PartialEq, Eq)]
pub enum Settle {
    /// A request an earlier server run left dispatching, or one whose start failed.
    Interrupt,
    /// A queued request that needs the person to confirm before it is sent.
    Hold,
}

/// The drawer's turn runner, as a job reaches it. The runner opens the owner's data as the app
/// role, which is the only role allowed to read and change voice requests. The job's own role
/// can read one column of the table, so every row read and write goes through this port.
#[async_trait]
pub trait VoiceTurns: Send + Sync {
    /// The owner's request, or `None` when it is not theirs or is gone.
    async fn load(&self, owner: Uuid, request: Uuid) -> Result<Option<Request>, String>;

    /// Interrupts or holds the request. Only a dispatching request is interrupted.
    async fn settle(&self, owner: Uuid, request: Uuid, how: Settle) -> Result<(), String>;

    /// Starts a Main turn for `owner` with the request's transcript, unless one is running. Claims
    /// the request first, so a repeat offer starts nothing. An error before the claim leaves the
    /// request queued.
    async fn submit(&self, owner: Uuid, request: &Request, boot: Uuid) -> Result<Dispatch, String>;
}

pub type Port = Arc<dyn VoiceTurns>;

/// Identifies this server run. A request left dispatching by an earlier run is ambiguous.
pub fn boot_id() -> Uuid {
    static BOOT: OnceLock<Uuid> = OnceLock::new();
    *BOOT.get_or_init(Uuid::new_v4)
}

/// Queues the job for a stored request. The first queueing is keyed by the request, so a repeat
/// hand-off adds none.
pub async fn enqueue_voice_request(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    request: Uuid,
    delay_seconds: i64,
) -> Result<(), Error> {
    offer(queue, actor, request, delay_seconds, 0).await
}

/// `waited` is how many 15 second units this request has already been offered again. It travels in the
/// payload, so a request whose row cannot be read still stops after two weeks.
async fn offer(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    request: Uuid,
    delay_seconds: i64,
    waited: i64,
) -> Result<(), Error> {
    let key = if delay_seconds == 0 && waited == 0 {
        request
    } else {
        Uuid::new_v4()
    };
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            VOICE_REQUEST,
            crate::payload_with(
                actor,
                VOICE_REQUEST,
                json!({ "resourceId": request, "waited": waited }),
            ),
            key,
            Utc::now() + Duration::seconds(delay_seconds),
        )
        .await
        .map(|_| ())
}

impl HostJobs {
    /// Offers the request again after `delay`, unless two weeks have passed.
    async fn offer_again(
        &self,
        actor: Uuid,
        id: Uuid,
        delay: i64,
        waited: i64,
    ) -> Result<(), Error> {
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
        let waited = waited + (delay + WAIT_UNIT_SECONDS - 1) / WAIT_UNIT_SECONDS;
        if waited > RETRY_WINDOW_UNITS {
            return Err(Error::Unavailable);
        }
        offer(queue, actor, id, delay, waited).await
    }

    pub(crate) async fn voice_request(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let id = params
            .get("resourceId")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok())
            .ok_or(Error::InvalidPayload)?;
        let waited = params
            .get("waited")
            .and_then(Value::as_i64)
            .ok_or(Error::InvalidPayload)?;
        let Some(port) = self.voice.clone() else {
            return self
                .offer_again(actor, id, RETRY_DELAY_SECONDS.into(), waited)
                .await;
        };
        let boot = boot_id();
        let again = |delay: i64| self.offer_again(actor, id, delay, waited);
        let trouble = |why: String| {
            eprintln!("moss-server: voice request waits: {why}");
        };

        let cx = self.open_cx(actor).await?;
        let owner = cx
            .db()
            .query_opt("SELECT status FROM app.get_user_by_id($1::uuid)", &[&actor])
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)?;
        if owner.is_none_or(|r| r.get::<_, String>(0) != "active") {
            return again(RETRY_DELAY_SECONDS.into()).await;
        }
        let now = Utc::now();
        let request = match port.load(actor, id).await {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(()),
            Err(why) => {
                trouble(why);
                return again(RETRY_DELAY_SECONDS.into()).await;
            }
        };
        if request.state == "dispatching" {
            if request.dispatch_boot != Some(boot) {
                // Another run left it dispatching, and any effect it had is unknown.
                return port
                    .settle(actor, id, Settle::Interrupt)
                    .await
                    .or_else(|why| {
                        trouble(why);
                        Err(Error::Unavailable)
                    });
            }
            // This run's turn is still going and its finish settles the request. A turn that
            // never settled it (a failed save, a dead thread) is interrupted after 15 minutes.
            let lost = request
                .dispatched_at
                .is_some_and(|at| (now - at).num_seconds() > TURN_LOST_SECONDS);
            if lost {
                return port
                    .settle(actor, id, Settle::Interrupt)
                    .await
                    .or_else(|why| {
                        trouble(why);
                        Err(Error::Unavailable)
                    });
            }
            return again(WATCH_SECONDS).await;
        }
        if request.state == "queued" && voice::needs_confirmation(&request, now) {
            return port.settle(actor, id, Settle::Hold).await.or_else(|why| {
                trouble(why);
                Err(Error::Unavailable)
            });
        }
        if request.state != "queued" {
            return Ok(());
        }

        match port.submit(actor, &request, boot).await {
            Ok(Dispatch::Started) => again(WATCH_SECONDS).await,
            Ok(Dispatch::Unclaimed) => Ok(()),
            Ok(Dispatch::Deferred) => again(DEFER_SECONDS).await,
            Err(why) => {
                trouble(why);
                // A claim that went through stays interrupted. Only queued work is offered again.
                let _ = port.settle(actor, id, Settle::Interrupt).await;
                let still_queued =
                    matches!(port.load(actor, id).await, Ok(Some(r)) if r.state == "queued");
                if still_queued {
                    return again(RETRY_DELAY_SECONDS.into()).await;
                }
                Ok(())
            }
        }
    }
}
