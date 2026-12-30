//! Host job kinds that belong to no module: nightly purges and other upkeep the old server ran
//! from its own worker. Payloads carry the owner id and the kind, never content.
pub mod agents_embed;
pub mod agents_export_file;
pub mod agents_import;
pub mod agents_keep;
pub mod archive_job;
pub mod chat_background_jobs;
pub mod chat_jobs;
pub mod digest_job;
pub mod digest_settings;
mod digest_startup;
pub mod export;
pub mod export_sql;
pub mod export_vault;
pub mod extract_facts;
pub mod heartbeat;
pub mod locale;
pub mod model_jobs;
pub mod proactive_scan;
pub mod push_jobs;
pub mod reminder_deliver;
pub mod scheduled_read;
pub mod scheduled_report;
pub mod sender;
pub mod source_read;
pub mod upgrade_jobs;
pub mod voice_request;

use std::{collections::HashMap, sync::Arc};

use access_context::AccessContext;
use async_trait::async_trait;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error, Metadata, ParamSchema, QueueSpec};
use moss_platform_jobs::{JobHandler, Queue};
use safety_core::db::{DataContext, Database};
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// What a kind does when it runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Purge,
    PushDeliver,
    PushSummary,
    NotifyReminder,
    HeartbeatNotify,
    EmailNotify,
    DeliverReminder,
    ScheduledRead,
    ScheduledReadBookkeeping,
    ExportBuild,
    ExportCleanup,
    SummarizeConversation,
    EmbedTurn,
    ExtractFacts,
    UpgradeCheck,
    UpgradeNotify,
    ProactiveScan,
    ArchiveDay,
    VoiceRequest,
    HeartbeatBeat,
    HeartbeatSweep,
    DigestCompose,
    ChatJobNotify,
    ChatQueuedTurn,
    AgentsKeepChat,
    AgentsImport,
    AgentsEmbedMessage,
}

/// One declared job parameter. Times travel as whole numbers because the queue accepts no text.
#[derive(Clone, Copy)]
pub enum Param {
    Uuid,
    Int(i64, i64),
    Enum(&'static [&'static str]),
}

/// One host kind: its queue, the old queue it replaces, and its cron when it runs on a schedule.
pub struct Kind {
    pub queue: &'static str,
    pub old_queue: &'static str,
    pub cron: Option<&'static str>,
    pub purge: Option<&'static str>,
    pub job: Job,
    pub params: &'static [(&'static str, Param)],
    pub retry_limit: u32,
    pub retry_delay: u32,
    /// Whether each retry waits twice as long as the last.
    pub backoff: bool,
    pub lease: u32,
    /// Seconds a finished row stays before the worker deletes it, as the old queue's
    /// `deleteAfterSeconds` did.
    pub retention: u32,
}

const PURGE: Kind = Kind {
    queue: "",
    old_queue: "",
    cron: None,
    purge: None,
    job: Job::Purge,
    params: &[],
    retry_limit: 3,
    retry_delay: 300,
    backoff: true,
    lease: 300,
    retention: moss_platform_contracts::DEFAULT_RETENTION_SECONDS,
};

const PUSH: Kind = Kind {
    retry_limit: 3,
    retry_delay: 30,
    lease: 60,
    ..PURGE
};

pub const AI_PURGE_AUDIT_LOG: &str = "ai.purge-audit-log";
pub const AI_PURGE_ACTIVITY_DETAIL: &str = "ai.purge-activity-detail";
pub const DIAGNOSTICS_LOG_PURGE: &str = "diagnostics.log_purge";
pub const FOCUS_JUDGMENT_PURGE: &str = "system.focus-judgment-purge";

pub const AI_PURGE_AUDIT_LOG_CRON: &str = "0 3 * * *";
pub const AI_PURGE_ACTIVITY_DETAIL_CRON: &str = "0 3 * * *";
pub const DIAGNOSTICS_LOG_PURGE_CRON: &str = "43 * * * *";
pub const FOCUS_JUDGMENT_PURGE_CRON: &str = "15 3 * * *";

/// Every host kind this crate runs. A purge runs one no-argument database function that picks
/// its own cutoff, so a job can never widen it.
pub const KINDS: &[Kind] = &[
    Kind {
        queue: AI_PURGE_AUDIT_LOG,
        old_queue: "ai-purge-audit-log",
        cron: Some(AI_PURGE_AUDIT_LOG_CRON),
        purge: Some("SELECT app.purge_expired_moss_action_audit_log()"),
        ..PURGE
    },
    Kind {
        queue: AI_PURGE_ACTIVITY_DETAIL,
        old_queue: "ai-purge-activity-detail",
        cron: Some(AI_PURGE_ACTIVITY_DETAIL_CRON),
        purge: Some("SELECT app.purge_expired_moss_activity_detail()"),
        ..PURGE
    },
    Kind {
        queue: DIAGNOSTICS_LOG_PURGE,
        old_queue: "diagnostics.log_purge",
        cron: Some(DIAGNOSTICS_LOG_PURGE_CRON),
        purge: Some("SELECT app.purge_diagnostic_log(make_interval(days => 7), 50000)"),
        retention: 300,
        ..PURGE
    },
    Kind {
        queue: FOCUS_JUDGMENT_PURGE,
        old_queue: "system.focus-judgment-purge",
        cron: Some(FOCUS_JUDGMENT_PURGE_CRON),
        purge: Some("SELECT app.purge_expired_focus_judgments()"),
        retention: 86400,
        ..PURGE
    },
    Kind {
        queue: push_jobs::PUSH_DELIVER,
        old_queue: "notifications.push.deliver",
        job: Job::PushDeliver,
        params: &[("notificationId", Param::Uuid)],
        ..PUSH
    },
    Kind {
        queue: push_jobs::PUSH_SUMMARY,
        old_queue: "notifications.push.summary",
        job: Job::PushSummary,
        params: &[
            ("releaseDay", Param::Int(0, 1_000_000)),
            ("releaseSecond", Param::Int(0, 86_399)),
        ],
        ..PUSH
    },
    Kind {
        queue: chat_jobs::NOTIFY_REMINDER,
        old_queue: "chat.notify-reminder",
        job: Job::NotifyReminder,
        params: &[
            ("resourceId", Param::Uuid),
            ("version", Param::Int(0, 1_000_000)),
            ("idempotencyKey", Param::Uuid),
        ],
        ..PUSH
    },
    Kind {
        queue: chat_jobs::HEARTBEAT_NOTIFY,
        old_queue: "chat.heartbeat-notify",
        job: Job::HeartbeatNotify,
        params: &[
            ("resourceId", Param::Uuid),
            ("version", Param::Int(0, 1_000_000)),
            ("idempotencyKey", Param::Uuid),
        ],
        ..PUSH
    },
    Kind {
        queue: chat_jobs::EMAIL_NOTIFY,
        old_queue: "chat.email-notify",
        job: Job::EmailNotify,
        params: &[("messageId", Param::Uuid)],
        ..PUSH
    },
    Kind {
        queue: reminder_deliver::DELIVER_REMINDER,
        old_queue: "chat.deliver-reminder",
        job: Job::DeliverReminder,
        params: &[
            ("resourceId", Param::Uuid),
            ("version", Param::Int(0, 1_000_000)),
        ],
        retry_limit: 8,
        retry_delay: 15,
        retention: 86400,
        ..PUSH
    },
    Kind {
        queue: scheduled_read::SCHEDULED_READ,
        old_queue: "chat.scheduled-read",
        job: Job::ScheduledRead,
        params: &[
            ("resourceId", Param::Uuid),
            ("version", Param::Int(0, 1_000_000)),
            ("idempotencyKey", Param::Uuid),
        ],
        retry_limit: 1,
        retry_delay: 15,
        lease: 300,
        ..PUSH
    },
    Kind {
        queue: scheduled_read::SCHEDULED_READ_BOOKKEEPING,
        old_queue: "chat.scheduled-read-bookkeeping",
        job: Job::ScheduledReadBookkeeping,
        params: &[
            ("resourceId", Param::Uuid),
            ("version", Param::Int(0, 1_000_000)),
            ("idempotencyKey", Param::Uuid),
            ("operationId", Param::Uuid),
            ("step", Param::Int(0, 1_000_000)),
        ],
        retry_limit: 1,
        retry_delay: 15,
        lease: 120,
        ..PUSH
    },
    // The summary job never retries. It queues its own follow-up run when a backlog remains.
    Kind {
        queue: model_jobs::SUMMARIZE,
        old_queue: "chat.summarize-conversation",
        job: Job::SummarizeConversation,
        params: &[
            ("threadId", Param::Uuid),
            ("expectedRevision", Param::Int(0, 1_000_000)),
            ("expectedCoveredThroughMessageId", Param::Uuid),
            ("throughMessageId", Param::Uuid),
        ],
        retry_limit: 0,
        lease: 180,
        retention: 600,
        ..PUSH
    },
    Kind {
        queue: model_jobs::EMBED_TURN,
        old_queue: "chat.embed-turn",
        job: Job::EmbedTurn,
        params: &[("threadId", Param::Uuid), ("messageId", Param::Uuid)],
        retry_limit: 3,
        retry_delay: 30,
        lease: 120,
        retention: 600,
        ..PUSH
    },
    Kind {
        queue: extract_facts::EXTRACT_FACTS,
        old_queue: "chat.extract-facts",
        job: Job::ExtractFacts,
        params: &[
            ("threadId", Param::Uuid),
            ("userMessageId", Param::Uuid),
            ("assistantMessageId", Param::Uuid),
        ],
        retry_limit: 2,
        lease: 120,
        retention: 600,
        ..PUSH
    },
    // A failed export is marked failed and the person starts a new one, so it never retries.
    Kind {
        queue: export::EXPORT_BUILD,
        old_queue: "export.build",
        job: Job::ExportBuild,
        params: &[("jobId", Param::Uuid)],
        retry_limit: 0,
        lease: 900,
        retention: 300,
        ..PUSH
    },
    // One daily check for the whole install. `ensure_upgrade_schedule` saves it for the instance
    // owner only, so it has no per-person cron here.
    Kind {
        queue: upgrade_jobs::UPGRADE_CHECK,
        old_queue: "system.upgrade-check",
        job: Job::UpgradeCheck,
        retry_limit: 3,
        retention: 86400,
        ..PUSH
    },
    Kind {
        queue: upgrade_jobs::UPGRADE_NOTIFY,
        old_queue: "system.upgrade-notify",
        job: Job::UpgradeNotify,
        retry_limit: 3,
        retention: 86400,
        ..PUSH
    },
    // No cron here: `ensure_schedules` would save a source-less schedule for every owner. The
    // per-source schedules come from `proactive_scan::reconcile_schedules`.
    Kind {
        queue: proactive_scan::PROACTIVE_SCAN,
        old_queue: "proactive-scan-source",
        job: Job::ProactiveScan,
        params: &[
            ("source", Param::Enum(&proactive_scan::SCAN_SOURCES)),
            ("reason", Param::Enum(&proactive_scan::SCAN_REASONS)),
        ],
        retry_limit: 2,
        retry_delay: 60,
        lease: 300,
        ..PURGE
    },
    // A failed write is reported in the owner's archive status and never retried by the queue
    // beyond the old app's two tries.
    Kind {
        queue: archive_job::ARCHIVE_DAY,
        old_queue: "chat.archive-day",
        job: Job::ArchiveDay,
        // Days since 1970-01-01: a date as text cannot be a job parameter, and YYYYMMDD exceeds the cap.
        params: &[("localDate", Param::Int(10_957, 999_999))],
        retry_limit: 2,
        retry_delay: 30,
        lease: 120,
        retention: 600,
        ..PUSH
    },
    // Retried every minute for two weeks, as the old queue did. A busy chat is not a failure:
    // the job queues its own delayed offer instead.
    Kind {
        queue: voice_request::VOICE_REQUEST,
        old_queue: "chat.voice-request",
        job: Job::VoiceRequest,
        params: &[
            ("resourceId", Param::Uuid),
            ("waited", Param::Int(0, 80_640)),
        ],
        retry_limit: voice_request::RETRY_LIMIT,
        retry_delay: voice_request::RETRY_DELAY_SECONDS,
        backoff: false,
        lease: 960,
        retention: 3600,
        ..PUSH
    },
    // One check per owner. The sweep skips owners with a pending or running beat, and a failed one retries once.
    Kind {
        queue: heartbeat::HEARTBEAT_BEAT,
        old_queue: "chat.heartbeat-beat",
        job: Job::HeartbeatBeat,
        params: &[
            ("resourceId", Param::Uuid),
            ("version", Param::Int(0, 1_000_000)),
        ],
        retry_limit: 1,
        retry_delay: 30,
        lease: 300,
        retention: 600,
        ..PUSH
    },
    // One sweep for the whole install. `ensure_heartbeat_sweep_schedule` saves it for the instance
    // owner only, so it has no per-person cron here.
    Kind {
        queue: heartbeat::HEARTBEAT_SWEEP,
        old_queue: "chat.heartbeat-sweep",
        job: Job::HeartbeatSweep,
        retry_limit: 0,
        lease: 120,
        retention: 300,
        ..PUSH
    },
    // No cron here: the schedule is per owner, from their saved digest setting, and comes from
    // `digest_job::reconcile_schedule`. A failed send is not retried, so a mail never repeats.
    Kind {
        queue: digest_job::DIGEST_COMPOSE,
        old_queue: "notifications.digest.compose",
        job: Job::DigestCompose,
        params: &[("reason", Param::Enum(&digest_job::REASONS))],
        retry_limit: 0,
        lease: 120,
        ..PUSH
    },
    Kind {
        queue: export::EXPORT_CLEANUP,
        old_queue: "export.cleanup",
        cron: Some(export::EXPORT_CLEANUP_CRON),
        job: Job::ExportCleanup,
        retry_limit: 0,
        lease: 300,
        retention: 300,
        ..PUSH
    },
    Kind {
        queue: chat_background_jobs::CHAT_JOB_NOTIFY,
        old_queue: "chat.job-notify",
        job: Job::ChatJobNotify,
        params: &[
            ("threadId", Param::Uuid),
            ("turnId", Param::Uuid),
            (
                "noticeKind",
                Param::Enum(&chat_background_jobs::NOTICE_KINDS),
            ),
        ],
        retry_limit: 2,
        retry_delay: 15,
        lease: 60,
        retention: 3600,
        ..PUSH
    },
    Kind {
        queue: chat_background_jobs::CHAT_QUEUED_TURN,
        old_queue: "chat.queued-turn",
        job: Job::ChatQueuedTurn,
        params: &[("threadId", Param::Uuid), ("messageId", Param::Uuid)],
        retry_limit: 100,
        retry_delay: 5,
        backoff: false,
        lease: 60,
        retention: 3600,
        ..PUSH
    },
    Kind {
        queue: agents_keep::AGENTS_KEEP_CHAT,
        old_queue: "agents.keep-chat",
        job: Job::AgentsKeepChat,
        params: &[("threadId", Param::Uuid)],
        retry_limit: 3,
        retry_delay: 15,
        backoff: true,
        lease: 120,
        retention: 600,
        ..PUSH
    },
    Kind {
        queue: agents_import::AGENTS_IMPORT,
        old_queue: "agents.import",
        job: Job::AgentsImport,
        params: &[("runId", Param::Uuid)],
        retry_limit: 0,
        retry_delay: 30,
        backoff: false,
        lease: 120,
        retention: 86400,
        ..PUSH
    },
    Kind {
        queue: agents_embed::AGENTS_EMBED_MESSAGE,
        old_queue: "agents.embed-message",
        job: Job::AgentsEmbedMessage,
        params: &[("threadId", Param::Uuid), ("messageId", Param::Uuid)],
        retry_limit: 3,
        retry_delay: 30,
        backoff: true,
        lease: 120,
        retention: 600,
        ..PUSH
    },
];

impl Kind {
    fn params_schema(&self) -> Option<ParamSchema> {
        if self.params.is_empty() {
            return None;
        }
        Some(ParamSchema::Object {
            fields: self
                .params
                .iter()
                .map(|(name, p)| {
                    let schema = match p {
                        Param::Uuid => ParamSchema::Uuid,
                        Param::Int(min, max) => ParamSchema::Integer {
                            min: *min,
                            max: *max,
                        },
                        Param::Enum(values) => ParamSchema::Enum {
                            values: values.iter().map(|v| (*v).to_owned()).collect(),
                        },
                    };
                    ((*name).to_owned(), schema)
                })
                .collect(),
        })
    }
}

fn module_of(queue: &str) -> &str {
    queue.split_once('.').map_or(queue, |(module, _)| module)
}

/// Fixed hash that stands in for a manifest: host kinds have none.
pub fn manifest_hash() -> String {
    format!("sha256:{:x}", Sha256::digest(b"moss-host-jobs"))
}

pub fn queue_specs() -> Vec<QueueSpec> {
    KINDS
        .iter()
        .map(|k| QueueSpec {
            name: k.queue.to_owned(),
            module_id: module_of(k.queue).to_owned(),
            job_kinds: vec![k.queue.to_owned()],
            params_schema: k.params_schema(),
            retry_limit: k.retry_limit,
            retry_delay_seconds: k.retry_delay,
            retry_backoff: k.backoff,
            lease_seconds: k.lease,
            retention_seconds: k.retention,
        })
        .collect()
}

fn background_queue_specs() -> Vec<QueueSpec> {
    queue_specs()
        .into_iter()
        .filter(|spec| spec.name != agents_import::AGENTS_IMPORT)
        .collect()
}

fn import_queue_specs() -> Vec<QueueSpec> {
    queue_specs()
        .into_iter()
        .filter(|spec| spec.name == agents_import::AGENTS_IMPORT)
        .collect()
}

fn payload(actor: Uuid, queue: &str) -> serde_json::Value {
    json!({
        "actorUserId": actor,
        "moduleId": module_of(queue),
        "jobKind": queue,
        "manifestHash": manifest_hash(),
    })
}

pub(crate) fn payload_with(
    actor: Uuid,
    queue: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    let mut p = payload(actor, queue);
    p["params"] = params;
    p
}

/// Saves this owner's schedule for every scheduled kind. Safe to repeat: each schedule has a
/// fixed id, so a repeat keeps the saved next run.
pub async fn ensure_schedules(queue: &Queue, actor: Uuid) -> Result<(), Error> {
    for kind in KINDS {
        let Some(cron) = kind.cron else { continue };
        let id = Uuid::new_v5(&actor, kind.queue.as_bytes());
        queue
            .ensure_schedule(
                Actor::from_authenticated_session(actor, Uuid::new_v4()),
                id,
                kind.queue,
                payload(actor, kind.queue),
                cron,
                "UTC",
                Utc::now(),
            )
            .await?;
    }
    Ok(())
}

/// Queues one run now, for the proof and for a manual trigger.
pub async fn enqueue_now(queue: &Queue, actor: Uuid, kind: &str) -> Result<(), Error> {
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            kind,
            payload(actor, kind),
            Uuid::new_v4(),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

/// Queues one export build for the owner's pending job.
pub async fn enqueue_export(queue: &Queue, actor: Uuid, job_id: Uuid) -> Result<(), Error> {
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            export::EXPORT_BUILD,
            payload_with(actor, export::EXPORT_BUILD, json!({ "jobId": job_id })),
            job_id,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

pub struct HostJobs {
    pub db: Database,
    /// The install's key settings, which open the sealed push key and device subscriptions.
    pub ai_env: Option<HashMap<String, String>>,
    /// Lets a job queue follow-up jobs.
    pub queue: Option<Arc<Queue>>,
    /// What the data export needs. Absent means the export kinds fail without doing anything.
    pub export: Option<export::ExportEnv>,
    /// The model jobs' only way to a model. Absent means those kinds fail without doing anything.
    pub model: Option<Arc<dyn model_jobs::ModelPort>>,
    /// Where the update check learns the latest release. Absent means the check does nothing.
    pub release: Option<Arc<dyn upgrade_jobs::ReleasePort>>,
    /// The sources the proactive scan can read. A source with no provider is skipped.
    pub proactive: proactive_scan::Providers,
    /// The Notes module's daily archive writer. Absent means the archive kind fails without writing.
    pub archive: Option<archive_job::Port>,
    /// The drawer's turn runner. Absent means voice requests fail and retry without starting.
    pub voice: Option<voice_request::Port>,
    /// Reads each module's heartbeat tool as the owner. Absent means a beat only records a quiet check.
    pub reads: Option<source_read::Reader>,
    /// The mail sender for the notification digest. Absent means the digest kind fails without sending.
    pub digest: Option<digest_job::Port>,
}

impl HostJobs {
    async fn purge(&self, actor: Uuid, statement: &str) -> Result<(), Error> {
        let access = AccessContext::new(actor, Uuid::new_v4());
        let cx = DataContext::open(&self.db, &access)
            .await
            .map_err(|_| Error::Database)?;
        cx.db()
            .query_one(statement, &[])
            .await
            .map_err(|_| Error::Database)?;
        cx.commit().await.map_err(|_| Error::Database)
    }
}

#[async_trait]
impl JobHandler for HostJobs {
    async fn execute_in_data_context(
        &self,
        actor: Actor,
        metadata: &Metadata,
    ) -> Result<(), Error> {
        let kind = KINDS
            .iter()
            .find(|k| k.queue == metadata.job_kind())
            .ok_or(Error::InvalidPayload)?;
        let none = serde_json::Value::Null;
        let params = metadata.params().unwrap_or(&none);
        match kind.job {
            Job::Purge => match kind.purge {
                Some(statement) => self.purge(actor.user_id(), statement).await,
                None => Err(Error::InvalidPayload),
            },
            Job::PushDeliver => self.push_deliver(actor.user_id(), params).await,
            Job::PushSummary => self.push_summary(actor.user_id(), params).await,
            Job::NotifyReminder => self.notify_reminder(actor.user_id(), params).await,
            Job::HeartbeatNotify => self.heartbeat_notify(actor.user_id(), params).await,
            Job::EmailNotify => self.email_notify(actor.user_id(), params).await,
            Job::DeliverReminder => self.deliver_reminder(actor.user_id(), params).await,
            Job::ScheduledRead => self
                .scheduled_read(actor.user_id(), params)
                .await
                .map(|_| ()),
            Job::ScheduledReadBookkeeping => self
                .scheduled_read_bookkeeping(actor.user_id(), params)
                .await
                .map(|_| ()),
            Job::ExportBuild => self.export_build(actor.user_id(), params).await,
            Job::ExportCleanup => self.export_cleanup(actor.user_id()).await,
            Job::SummarizeConversation => {
                self.summarize_conversation(actor.user_id(), params).await
            }
            Job::EmbedTurn => self.embed_turn(actor.user_id(), params).await,
            Job::ExtractFacts => self.extract_facts(actor.user_id(), params).await,
            Job::UpgradeCheck => self.upgrade_check(actor.user_id()).await,
            Job::UpgradeNotify => self.upgrade_notify(actor.user_id()).await,
            Job::ProactiveScan => self.proactive_scan(actor.user_id(), params).await,
            Job::ArchiveDay => self.archive_day(actor.user_id(), params).await,
            Job::VoiceRequest => self.voice_request(actor.user_id(), params).await,
            Job::HeartbeatBeat => self.heartbeat_beat(actor.user_id(), params).await,
            Job::HeartbeatSweep => self.heartbeat_sweep(actor.user_id()).await,
            Job::DigestCompose => self.digest_compose(actor.user_id()).await,
            Job::ChatJobNotify => self.chat_job_notify(actor.user_id(), params).await,
            Job::ChatQueuedTurn => self.chat_queued_turn(actor.user_id(), params).await,
            Job::AgentsKeepChat => self.agents_keep_chat(actor.user_id(), params).await,
            Job::AgentsImport => self.agents_import(actor.user_id(), params).await,
            Job::AgentsEmbedMessage => self.agents_embed_message(actor.user_id(), params).await,
        }
    }
}

/// Runs queued jobs and fires due schedules until `stop` is set.
pub async fn work(
    queue: Arc<Queue>,
    jobs: Arc<HostJobs>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    use std::sync::atomic::Ordering;
    while !stop.load(Ordering::Relaxed) {
        let ticked = queue.tick().await.is_ok();
        liveness::beat(ticked);
        liveness::BUSY.store(true, Ordering::Relaxed);
        let ran = queue.run_one(jobs.as_ref()).await;
        liveness::BUSY.store(false, Ordering::Relaxed);
        match ran {
            Ok(true) => continue,
            _ => tokio::time::sleep(std::time::Duration::from_secs(2)).await,
        }
    }
}

/// When the job loop last went round. Settings health reads it; it carries no job content.
pub mod liveness {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    static LAST: AtomicU64 = AtomicU64::new(0);
    static QUEUE_OK: AtomicBool = AtomicBool::new(false);
    pub(crate) static BUSY: AtomicBool = AtomicBool::new(false);

    pub(crate) fn beat(queue_ok: bool) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        LAST.store(now, Ordering::Relaxed);
        QUEUE_OK.store(queue_ok, Ordering::Relaxed);
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Snapshot {
        /// Unix seconds of the last loop, or `None` before the first.
        pub last: Option<u64>,
        /// The last scheduling pass reached the queue.
        pub queue_ok: bool,
        /// A job is running now, so a quiet loop is expected.
        pub busy: bool,
    }

    pub fn snapshot() -> Snapshot {
        let last = LAST.load(Ordering::Relaxed);
        Snapshot {
            last: (last > 0).then_some(last),
            queue_ok: QUEUE_OK.load(Ordering::Relaxed),
            busy: BUSY.load(Ordering::Relaxed),
        }
    }
}

/// Runs user-initiated `agents.import` jobs on a dedicated loop so bulk background queues
/// (`agents.keep-chat`, `agents.embed-message`, scheduled scans) cannot starve an active import.
async fn work_import(
    queue: Arc<Queue>,
    jobs: Arc<HostJobs>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    use std::sync::atomic::Ordering;
    while !stop.load(Ordering::Relaxed) {
        match queue.run_one(jobs.as_ref()).await {
            Ok(true) => continue,
            _ => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
        }
    }
}

/// Opens the worker queue and database, starts the job loop, and returns the producer queue
/// that `ensure_schedules` uses.
// Keep the existing caller-facing port arguments stable during digest continuity work.
#[allow(clippy::too_many_arguments)]
pub async fn start(
    producer_url: &str,
    worker_url: &str,
    stop: Arc<std::sync::atomic::AtomicBool>,
    ai_env: Option<HashMap<String, String>>,
    export: Option<export::ExportEnv>,
    model: Option<Arc<dyn model_jobs::ModelPort>>,
    release: Option<Arc<dyn upgrade_jobs::ReleasePort>>,
    proactive: proactive_scan::Providers,
    archive: Option<archive_job::Port>,
    voice: Option<voice_request::Port>,
    reads: Option<source_read::Reader>,
    digest: Option<digest_job::Port>,
) -> Result<Arc<Queue>, String> {
    use moss_platform_jobs::Role;
    use safety_core::db::RuntimeRole;
    let producer = Arc::new(
        Queue::connect(producer_url, Role::Producer, queue_specs())
            .await
            .map_err(|_| "host jobs queue".to_owned())?,
    );
    let worker = Arc::new(
        Queue::connect(worker_url, Role::Worker, background_queue_specs())
            .await
            .map_err(|_| "host jobs worker queue".to_owned())?,
    );
    let import_worker = Arc::new(
        Queue::connect(worker_url, Role::Worker, import_queue_specs())
            .await
            .map_err(|_| "host jobs import worker queue".to_owned())?,
    );
    let db = Database::connect(worker_url, 4, RuntimeRole::Worker).await?;
    // Give handlers the producer queue rather than the worker queue so enqueuing follow-up jobs
    // never contends with `Queue::run_one`'s lease-renewal lock on the worker connection.
    let jobs = Arc::new(HostJobs {
        db,
        ai_env,
        queue: Some(producer.clone()),
        export,
        model,
        release,
        proactive,
        archive,
        voice,
        reads,
        digest,
    });
    digest_startup::start(producer_url.to_owned(), producer.clone(), stop.clone()).await;
    // Saved now, as the old worker did, so check-ins resume after a restart with nobody signed in.
    // One try now. A failure is logged and retried in the background until it saves, so a slow or
    // briefly unavailable database cannot leave check-ins unscheduled until someone signs in.
    if let Err(error) = jobs.save_sweep_schedule_at_start(&producer).await {
        log_start_save_failure(error);
        let (jobs, producer, stop) = (jobs.clone(), producer.clone(), stop.clone());
        tokio::spawn(async move {
            retry_until_saved(
                || jobs.save_sweep_schedule_at_start(&producer),
                &stop,
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(60),
            )
            .await;
        });
    }
    tokio::spawn(work(worker, jobs.clone(), stop.clone()));
    tokio::spawn(work_import(import_worker, jobs, stop));
    Ok(producer)
}

fn log_start_save_failure(error: Error) {
    eprintln!(
        "{}",
        serde_json::json!({"level": "error", "event": "heartbeat_sweep_start_save_failed", "error": error.to_string()})
    );
}

/// Repeats `attempt` with a doubling pause until it succeeds or `stop` is set. Returns whether it saved.
pub(crate) async fn retry_until_saved<F, Fut>(
    mut attempt: F,
    stop: &std::sync::atomic::AtomicBool,
    first: std::time::Duration,
    max: std::time::Duration,
) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), Error>>,
{
    let mut pause = first;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        tokio::time::sleep(pause).await;
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        match attempt().await {
            Ok(()) => return true,
            Err(error) => log_start_save_failure(error),
        }
        pause = (pause * 2).min(max);
    }
    false
}

impl HostJobs {
    /// Saves the heartbeat sweep under the instance owner, found through the worker-readable
    /// owner function. A fresh install has no owner yet, so the sign-in path saves it then.
    pub async fn save_sweep_schedule_at_start(&self, producer: &Queue) -> Result<(), Error> {
        let cx = self.open_cx(Uuid::new_v4()).await?;
        let owners = cx
            .db()
            .query("SELECT id FROM app.upgrade_notify_owner_ids()", &[])
            .await;
        cx.commit().await.ok();
        let owner =
            first_owner(owners.map(|rows| rows.iter().map(|r| r.get::<_, Uuid>(0)).collect()))?;
        match owner {
            Some(owner) => {
                let saved = ensure_heartbeat_sweep_schedule(producer, owner).await;
                if saved.is_ok() {
                    eprintln!(
                        "{}",
                        serde_json::json!({"level": "info", "event": "heartbeat_sweep_start_save", "ok": true})
                    );
                }
                saved
            }
            None => {
                eprintln!(
                    "{}",
                    serde_json::json!({"level": "info", "event": "heartbeat_sweep_start_save_no_owner"})
                );
                Ok(())
            }
        }
    }
}

/// The first owner from a lookup, or `None` on a fresh install. A failed lookup is an error, so the
/// start-up save retries instead of treating it as "no owner".
fn first_owner<E: std::fmt::Display>(lookup: Result<Vec<Uuid>, E>) -> Result<Option<Uuid>, Error> {
    match lookup {
        Ok(owners) => Ok(owners.first().copied()),
        Err(why) => {
            eprintln!(
                "{}",
                serde_json::json!({"level": "error", "event": "heartbeat_sweep_owner_lookup_failed", "error": why.to_string()})
            );
            Err(Error::Database)
        }
    }
}

/// Saves the install-wide heartbeat sweep for the instance owner. Safe to repeat.
pub async fn ensure_heartbeat_sweep_schedule(queue: &Queue, owner: Uuid) -> Result<(), Error> {
    queue
        .ensure_schedule(
            Actor::from_authenticated_session(owner, Uuid::new_v4()),
            Uuid::new_v5(&owner, heartbeat::HEARTBEAT_SWEEP.as_bytes()),
            heartbeat::HEARTBEAT_SWEEP,
            payload(owner, heartbeat::HEARTBEAT_SWEEP),
            heartbeat::SWEEP_CRON,
            "UTC",
            Utc::now(),
        )
        .await
}

#[cfg(test)]
mod start_save_tests {
    #[test]
    fn a_failed_owner_lookup_is_an_error_not_no_owner() {
        assert!(matches!(
            super::first_owner::<String>(Err("boom".into())),
            Err(super::Error::Database)
        ));
        assert!(matches!(super::first_owner::<String>(Ok(vec![])), Ok(None)));
        let id = uuid::Uuid::new_v4();
        assert!(matches!(super::first_owner::<String>(Ok(vec![id])), Ok(Some(x)) if x == id));
    }

    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn retries_a_failed_save_until_it_succeeds() {
        let calls = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let saved = retry_until_saved(
            || {
                let n = calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < 2 {
                        Err(Error::Database)
                    } else {
                        Ok(())
                    }
                }
            },
            &stop,
            Duration::from_millis(1),
            Duration::from_millis(4),
        )
        .await;
        assert!(saved);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn stops_retrying_when_the_server_stops() {
        let calls = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let saved = retry_until_saved(
            || {
                calls.fetch_add(1, Ordering::SeqCst);
                stop.store(true, Ordering::SeqCst);
                async { Err(Error::Database) }
            },
            &stop,
            Duration::from_millis(1),
            Duration::from_millis(4),
        )
        .await;
        assert!(!saved);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
