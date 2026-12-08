//! Database proofs for finished-job deletion. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error, Metadata, QueueSpec};
use moss_platform_jobs::{JobHandler, Queue, Role};
use serde_json::json;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn spec(name: &str, retention: u32) -> QueueSpec {
    serde_json::from_value(json!({
        "name": name, "moduleId": "retention", "jobKinds": [name], "paramsSchema": null,
        "retryLimit": 2, "retryDelaySeconds": 1, "retryBackoff": false, "leaseSeconds": 30,
        "retentionSeconds": retention
    }))
    .unwrap()
}

fn payload(actor: Uuid, queue: &str) -> serde_json::Value {
    json!({
        "actorUserId": actor, "moduleId": "retention", "jobKind": queue,
        "manifestHash": format!("sha256:{}", "a".repeat(64)),
    })
}

struct Ok_;
#[async_trait]
impl JobHandler for Ok_ {
    async fn execute_in_data_context(&self, _: Actor, _: &Metadata) -> Result<(), Error> {
        Ok(())
    }
}

async fn root() -> Client {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls).await.unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    root.batch_execute("SELECT pg_advisory_lock(246248)").await.unwrap();
    let queue: bool = root.query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[]).await.unwrap().get(0);
    if !queue {
        root.batch_execute(moss_platform_jobs::MIGRATION).await.unwrap();
    }
    root.batch_execute("SELECT pg_advisory_unlock(246248)").await.unwrap();
    root
}

/// Writes one row straight into the table in the given state, `age` seconds after it finished.
async fn row(root: &Client, owner: Uuid, queue: &str, state: &str, attempts: i32, finished_ago: Option<i64>) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO moss_queue.jobs(id,actor_user_id,queue,idempotency_key,payload,state,run_at,attempts,retry_limit,retry_delay_seconds,retry_backoff,lease_seconds,retention_seconds) \
         VALUES($1,$2,$3,$4,$5,$6,now()-interval '1 day',$7,2,1,false,30,$8)",
        &[&id, &owner, &queue, &Uuid::new_v4(), &payload(owner, queue), &state, &attempts, &(if queue.starts_with("retention.long") { 100_000 } else { 60 })],
    )
    .await
    .unwrap();
    if let Some(ago) = finished_ago {
        root.execute("UPDATE moss_queue.jobs SET finished_at=now()-make_interval(secs=>$2::double precision) WHERE id=$1", &[&id, &(ago as f64)])
            .await
            .unwrap();
    }
    id
}

async fn exists(root: &Client, id: Uuid) -> bool {
    root.query_one("SELECT EXISTS(SELECT 1 FROM moss_queue.jobs WHERE id=$1)", &[&id]).await.unwrap().get(0)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn finished_rows_past_retention_are_deleted_and_nothing_else() {
    let root = root().await;
    let owner = Uuid::new_v4();
    let (short, long, other) = (
        format!("retention.short-{}", &owner.to_string()[..8]),
        format!("retention.long-{}", &owner.to_string()[..8]),
        format!("retention.other-{}", &owner.to_string()[..8]),
    );
    // Retention is per queue, and a handle only deletes rows of the queues it declares.
    let worker = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, vec![spec(&short, 60), spec(&long, 100_000)]).await.unwrap();

    let done_old = row(&root, owner, &short, "completed", 1, Some(120)).await;
    let failed_old = row(&root, owner, &short, "failed", 3, Some(120)).await;
    let done_fresh = row(&root, owner, &short, "completed", 1, Some(10)).await;
    let running_old = row(&root, owner, &short, "running", 1, None).await;
    let pending_old = row(&root, owner, &short, "pending", 0, None).await;
    let retrying_old = row(&root, owner, &short, "pending", 1, None).await;
    let long_done_old = row(&root, owner, &long, "completed", 1, Some(120)).await;
    let other_done_old = row(&root, owner, &other, "completed", 1, Some(120)).await;

    assert_eq!(worker.purge_finished(500).await.unwrap(), 2);
    assert!(!exists(&root, done_old).await, "completed past retention goes");
    assert!(!exists(&root, failed_old).await, "failed for good past retention goes");
    for (id, why) in [
        (done_fresh, "finished inside its retention stays"),
        (running_old, "a running row older than retention stays"),
        (pending_old, "a queued row older than retention stays"),
        (retrying_old, "a retrying row older than retention stays"),
        (long_done_old, "a queue with a longer retention keeps its row"),
        (other_done_old, "a queue this handle does not declare is untouched"),
    ] {
        assert!(exists(&root, id).await, "{why}");
    }
    // A second pass finds nothing more.
    assert_eq!(worker.purge_finished(500).await.unwrap(), 0);
    assert!(exists(&root, done_fresh).await);
    root.execute("DELETE FROM moss_queue.jobs WHERE actor_user_id=$1", &[&owner]).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_purge_pass_is_bounded_by_its_batch() {
    let root = root().await;
    let owner = Uuid::new_v4();
    let name = format!("retention.batch-{}", &owner.to_string()[..8]);
    let worker = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, vec![spec(&name, 60)]).await.unwrap();
    for _ in 0..5 {
        row(&root, owner, &name, "completed", 1, Some(120)).await;
    }
    assert_eq!(worker.purge_finished(2).await.unwrap(), 2);
    assert_eq!(worker.purge_finished(2).await.unwrap(), 2);
    assert_eq!(worker.purge_finished(2).await.unwrap(), 1);
    assert_eq!(worker.purge_finished(2).await.unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_job_that_finishes_is_stamped_and_the_idle_worker_removes_it_after_its_time() {
    let root = root().await;
    let owner = Uuid::new_v4();
    let name = format!("retention.live-{}", &owner.to_string()[..8]);
    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, vec![spec(&name, 2)]).await.unwrap();
    let worker = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, vec![spec(&name, 2)]).await.unwrap();
    producer
        .enqueue(Actor::from_authenticated_session(owner, Uuid::new_v4()), &name, payload(owner, &name), Uuid::new_v4(), Utc::now())
        .await
        .unwrap();
    // Nothing is idle yet: this run claims and finishes the job without sweeping.
    assert!(worker.run_one(&Ok_).await.unwrap());
    let stamped: bool = root
        .query_one("SELECT finished_at IS NOT NULL AND state='completed' AND retention_seconds=2 FROM moss_queue.jobs WHERE queue=$1", &[&name])
        .await
        .unwrap()
        .get(0);
    assert!(stamped);
    // Moves the finish time back instead of sleeping, so no other test's retried jobs fall due
    // while this one waits. The real wait is proven live on the release build.
    root.execute("UPDATE moss_queue.jobs SET finished_at=finished_at-interval '10 seconds' WHERE queue=$1", &[&name]).await.unwrap();
    // A second job enqueued after the first finished is still queued when the first is deleted.
    producer
        .enqueue(Actor::from_authenticated_session(owner, Uuid::new_v4()), &name, payload(owner, &name), Uuid::new_v4(), Utc::now() + chrono::Duration::hours(1))
        .await
        .unwrap();
    assert!(!worker.run_one(&Ok_).await.unwrap(), "the future job is not due, so the worker is idle and sweeps");
    let states: Vec<String> = root.query("SELECT state FROM moss_queue.jobs WHERE queue=$1", &[&name]).await.unwrap().iter().map(|r| r.get(0)).collect();
    assert_eq!(states, vec!["pending".to_owned()]);
    root.execute("DELETE FROM moss_queue.jobs WHERE actor_user_id=$1", &[&owner]).await.unwrap();
}
