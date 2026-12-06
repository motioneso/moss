//! Host job kinds that belong to no module: nightly purges and other upkeep the old server ran
//! from its own worker. Payloads carry the owner id and the kind, never content.
use std::sync::Arc;

use async_trait::async_trait;
use access_context::AccessContext;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error, Metadata, QueueSpec};
use moss_platform_jobs::{JobHandler, Queue};
use safety_core::db::{DataContext, Database};
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// One host kind: its queue, the old queue it replaces, and its cron when it runs on a schedule.
pub struct Kind {
    pub queue: &'static str,
    pub old_queue: &'static str,
    pub cron: Option<&'static str>,
    pub purge: Option<&'static str>,
}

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
    },
    Kind {
        queue: AI_PURGE_ACTIVITY_DETAIL,
        old_queue: "ai-purge-activity-detail",
        cron: Some(AI_PURGE_ACTIVITY_DETAIL_CRON),
        purge: Some("SELECT app.purge_expired_moss_activity_detail()"),
    },
    Kind {
        queue: DIAGNOSTICS_LOG_PURGE,
        old_queue: "diagnostics.log_purge",
        cron: Some(DIAGNOSTICS_LOG_PURGE_CRON),
        purge: Some("SELECT app.purge_diagnostic_log(make_interval(days => 7), 50000)"),
    },
    Kind {
        queue: FOCUS_JUDGMENT_PURGE,
        old_queue: "system.focus-judgment-purge",
        cron: Some(FOCUS_JUDGMENT_PURGE_CRON),
        purge: Some("SELECT app.purge_expired_focus_judgments()"),
    },
];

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
            params_schema: None,
            retry_limit: 3,
            retry_delay_seconds: 300,
            retry_backoff: true,
            lease_seconds: 300,
        })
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

/// Saves this owner's schedule for every scheduled kind. Safe to repeat: each schedule has a
/// fixed id, so a repeat only moves the next run to the next slot after now.
pub async fn ensure_schedules(queue: &Queue, actor: Uuid) -> Result<(), Error> {
    for kind in KINDS {
        let Some(cron) = kind.cron else { continue };
        let id = Uuid::new_v5(&actor, kind.queue.as_bytes());
        queue
            .schedule(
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

pub struct HostJobs {
    pub db: Database,
}

impl HostJobs {
    async fn purge(&self, actor: Uuid, statement: &str) -> Result<(), Error> {
        let access = AccessContext::new(actor, Uuid::new_v4());
        let cx = DataContext::open(&self.db, &access).await.map_err(|_| Error::Database)?;
        cx.db().query_one(statement, &[]).await.map_err(|_| Error::Database)?;
        cx.commit().await.map_err(|_| Error::Database)
    }
}

#[async_trait]
impl JobHandler for HostJobs {
    async fn execute_in_data_context(&self, actor: Actor, metadata: &Metadata) -> Result<(), Error> {
        let kind = KINDS.iter().find(|k| k.queue == metadata.job_kind()).ok_or(Error::InvalidPayload)?;
        match kind.purge {
            Some(statement) => self.purge(actor.user_id(), statement).await,
            None => Err(Error::InvalidPayload),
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
        let _ = queue.tick().await;
        match queue.run_one(jobs.as_ref()).await {
            Ok(true) => continue,
            _ => tokio::time::sleep(std::time::Duration::from_secs(2)).await,
        }
    }
}

/// Opens the worker queue and database, starts the job loop, and returns the producer queue
/// that `ensure_schedules` uses.
pub async fn start(
    producer_url: &str,
    worker_url: &str,
    stop: Arc<std::sync::atomic::AtomicBool>,
) -> Result<Arc<Queue>, String> {
    use moss_platform_jobs::Role;
    use safety_core::db::RuntimeRole;
    let producer = Queue::connect(producer_url, Role::Producer, queue_specs())
        .await
        .map_err(|_| "host jobs queue".to_owned())?;
    let worker = Queue::connect(worker_url, Role::Worker, queue_specs())
        .await
        .map_err(|_| "host jobs worker queue".to_owned())?;
    let db = Database::connect(worker_url, 4, RuntimeRole::Worker).await?;
    tokio::spawn(work(Arc::new(worker), Arc::new(HostJobs { db }), stop));
    Ok(Arc::new(producer))
}
