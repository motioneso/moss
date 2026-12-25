//! Proofs for docs/architecture/state-machines.md. Each test states the correct outcome, so it
//! fails while its bug exists. Run with `scripts/run-gate.sh start --gate test:rust-state-machines`.

use access_context::AccessContext;
use async_trait::async_trait;
use moss_chat_store::agents;
use moss_host_jobs::{
    agents_import, enqueue_export,
    export::ExportEnv,
    heartbeat::BeatResult,
    model_jobs::{Ability, Embedded, ModelPort},
    queue_specs,
    source_read::SourceReader,
    HostJobs,
};
use moss_platform_contracts::Error;
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

struct Fixture {
    root: Client,
    producer: Queue,
    worker: Queue,
    jobs: HostJobs,
    owner: Uuid,
}

async fn fixture() -> Fixture {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, connection) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let ready: bool = root
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !ready {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Owner',true)",
        &[&owner, &format!("{owner}@example.test")],
    )
    .await
    .unwrap();
    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
        .await
        .unwrap();
    let worker = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
        .await
        .unwrap();
    let db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let auth = Database::connect(&env("JS48_AUTH_URL"), 2, RuntimeRole::Auth)
        .await
        .unwrap();
    let export = Some(ExportEnv {
        auth,
        vaults_dir: std::env::temp_dir().join(format!("js780-vaults-{}", Uuid::new_v4())),
    });
    Fixture {
        root,
        producer,
        worker,
        jobs: HostJobs {
            db,
            ai_env: None,
            queue: None,
            export,
            model: None,
            release: None,
            proactive: Default::default(),
            archive: None,
            voice: None,
            reads: None,
            digest: None,
        },
        owner,
    }
}

impl Fixture {
    /// Claims the owner's job, as a worker does, then loses that worker past its lease.
    async fn claim_and_die(&self, queue: &str) {
        let job = self.worker.claim().await.unwrap().expect("a claimed job");
        let claimed: String = self
            .root
            .query_one(
                "SELECT queue FROM moss_queue.jobs WHERE id=$1 AND actor_user_id=$2",
                &[&job.id, &self.owner],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(claimed, queue);
        self.root
            .execute(
                "UPDATE moss_queue.jobs SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1",
                &[&job.id],
            )
            .await
            .unwrap();
    }

    /// What the next process does with its queue: reclaims expired leases and runs what is due.
    async fn restart_and_drain(&self) {
        while self.worker.run_one(&self.jobs).await.unwrap() {}
    }

    async fn job_state(&self, queue: &str) -> (String, Option<String>) {
        let row = self
            .root
            .query_one(
                "SELECT state, failure_code FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2",
                &[&self.owner, &queue],
            )
            .await
            .unwrap();
        (row.get(0), row.get(1))
    }
}

/// F-04-1: `POST /api/me/data-export` returns the newest pending or building row, so a row that
/// never leaves those states blocks every later export.
#[tokio::test]
#[ignore = "known bug F-04-1; needs the gate database"]
async fn export_interrupted_by_a_restart_does_not_block_later_exports() {
    let f = fixture().await;
    let export: Uuid = f
        .root
        .query_one(
            "INSERT INTO app.data_export_jobs(owner_user_id) VALUES($1) RETURNING id",
            &[&f.owner],
        )
        .await
        .unwrap()
        .get(0);
    enqueue_export(&f.producer, f.owner, export).await.unwrap();
    f.claim_and_die("export.build").await;
    f.root
        .execute(
            "UPDATE app.data_export_jobs SET status='building' WHERE id=$1",
            &[&export],
        )
        .await
        .unwrap();

    f.restart_and_drain().await;

    assert_eq!(
        f.job_state("export.build").await,
        ("failed".into(), Some("lease-expired".into())),
        "the queue gives the build up"
    );
    let status: String = f
        .root
        .query_one(
            "SELECT status FROM app.data_export_jobs WHERE id=$1",
            &[&export],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        !matches!(status.as_str(), "pending" | "building"),
        "no job is left, but the export still reads {status}"
    );
}

/// F-04-2: only one running or paused import run may exist per owner.
#[tokio::test]
#[ignore = "known bug F-04-2; needs the gate database"]
async fn agent_import_interrupted_by_a_restart_does_not_stay_running() {
    let f = fixture().await;
    let cx = DataContext::open(&f.jobs.db, &AccessContext::new(f.owner, Uuid::new_v4()))
        .await
        .unwrap();
    let run = agents::create_import_run(cx.db(), false).await.unwrap();
    cx.commit().await.unwrap();
    agents_import::enqueue_import(&f.producer, f.owner, run.id)
        .await
        .unwrap();
    f.claim_and_die("agents.import").await;

    f.restart_and_drain().await;

    assert_eq!(
        f.job_state("agents.import").await,
        ("failed".into(), Some("lease-expired".into())),
        "the queue gives the import up"
    );
    let state: String = f
        .root
        .query_one(
            "SELECT state FROM app.agent_import_runs WHERE id=$1",
            &[&run.id],
        )
        .await
        .unwrap()
        .get(0);
    assert_ne!(state, "running", "no job is left to finish the run");
}

/// F-04-3: the host queue holds one database connection for the life of the process.
#[tokio::test]
#[ignore = "known bug F-04-3; needs the gate database"]
async fn host_queue_works_again_after_its_connection_drops() {
    let f = fixture().await;
    assert!(f.worker.claim().await.unwrap().is_none());
    let dropped: i64 = f
        .root
        .query_one(
            "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity
              WHERE usename='jarvis_worker_runtime' AND datname=current_database()",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(dropped > 0);

    let mut last = None;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        last = Some(f.worker.claim().await.map(|_| ()));
        if last == Some(Ok(())) {
            break;
        }
    }

    // The pooled client in the same process recovers, so the database is reachable.
    DataContext::open(&f.jobs.db, &AccessContext::new(f.owner, Uuid::new_v4()))
        .await
        .expect("the pool reconnects");
    assert_eq!(last, Some(Ok(())), "the queue never reconnects");
}

/// One task that is due soon.
struct OneTask;
#[async_trait]
impl SourceReader for OneTask {
    async fn read(&self, _: Uuid, tool: &str, _: Value) -> Result<Value, ()> {
        if tool != "tasks.heartbeatWindow" {
            return Err(());
        }
        Ok(json!({"revision": "r1", "nextBoundaryAt": null, "items": [
            {"entityKey": "t1", "episodeKey": "e1", "title": "Pay the rent",
             "at": "2026-12-09T17:00:00Z", "kind": "task", "facts": {}}]}))
    }
}

/// Selects every item it is shown.
struct SelectAll;
#[async_trait]
impl ModelPort for SelectAll {
    async fn generate(&self, _: Uuid, _: Ability, prompt: &str, _: u32) -> Result<String, Error> {
        let items = prompt.lines().last().unwrap();
        let items: Vec<Value> =
            serde_json::from_str(items.strip_prefix("Items: ").unwrap()).unwrap();
        let selected: Vec<Value> = items
            .iter()
            .map(|i| json!({"findingId": i["findingId"], "note": "Coming up soon."}))
            .collect();
        Ok(json!({"selected": selected, "intro": "Quick heads up."}).to_string())
    }
    async fn embed_document(&self, _: Uuid, _: &str) -> Result<Embedded, Error> {
        Err(Error::Unavailable)
    }
}

/// F-04-4: the check-in is saved before its notification is queued.
#[tokio::test]
#[ignore = "known bug F-04-4; needs the gate database"]
async fn a_retried_check_in_still_queues_its_notification() {
    let mut f = fixture().await;
    let queue = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
        .await
        .unwrap();
    f.jobs.queue = Some(Arc::new(queue));
    f.jobs.reads = Some(Arc::new(OneTask));
    f.jobs.model = Some(Arc::new(SelectAll));
    let revision: i32 = f
        .root
        .query_one(
            "INSERT INTO app.heartbeat_settings(owner_user_id,enabled,cadence_minutes,sources,origin)
             VALUES($1,true,60,$2,'default') RETURNING revision",
            &[
                &f.owner,
                &json!({"tasks":true,"calendar":true,"memory":true,"sports":true,"news":true}),
            ],
        )
        .await
        .unwrap()
        .get(0);
    let params = json!({"resourceId": Uuid::new_v4(), "version": revision});
    assert_eq!(
        f.jobs.run_beat(f.owner, &params).await.unwrap(),
        BeatResult::Checked
    );
    // Moss stopped after the save and before the notification was queued.
    let removed = f
        .root
        .execute(
            "DELETE FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='chat.heartbeat-notify'",
            &[&f.owner],
        )
        .await
        .unwrap();
    assert_eq!(removed, 1);

    let again = f.jobs.run_beat(f.owner, &params).await.unwrap();
    let queued: i64 = f
        .root
        .query_one(
            "SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='chat.heartbeat-notify'",
            &[&f.owner],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(queued, 1, "the retry answered {again:?}");
}
