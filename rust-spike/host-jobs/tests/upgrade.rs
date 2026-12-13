//! Database proofs for the scheduled update check and notice. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use moss_host_jobs::upgrade_jobs::{Latest, ReleasePort, UPGRADE_CHECK, UPGRADE_NOTIFY};
use moss_host_jobs::{enqueue_now, queue_specs, HostJobs};
use moss_platform_contracts::Error;
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{Database, RuntimeRole};
use std::sync::{Arc, Mutex};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

/// A release source the test steers. `None` means the feed is down.
struct Feed {
    latest: Mutex<Option<String>>,
}

#[async_trait]
impl ReleasePort for Feed {
    fn running(&self) -> Option<String> {
        Some("7.0.0".into())
    }
    async fn latest(&self) -> Result<Option<Latest>, Error> {
        let version = self
            .latest
            .lock()
            .unwrap()
            .clone()
            .ok_or(Error::Unavailable)?;
        Ok(Some(Latest {
            notes: format!("Notes for {version}"),
            version,
        }))
    }
}

struct Fixture {
    root: Client,
    producer: Queue,
    worker: Arc<Queue>,
    jobs: HostJobs,
    feed: Arc<Feed>,
    owner: Uuid,
}

async fn fixture() -> Fixture {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    root.batch_execute("SELECT pg_advisory_lock(246248)")
        .await
        .unwrap();
    let queue: bool = root
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !queue {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
    root.batch_execute("SELECT pg_advisory_unlock(246248)")
        .await
        .unwrap();
    // One test at a time owns the shared release record and the single bootstrap owner; the lock lasts until this connection drops.
    root.batch_execute("SELECT pg_advisory_lock(246249)")
        .await
        .unwrap();
    root.batch_execute("DELETE FROM app.instance_settings WHERE key='latest_release'")
        .await
        .unwrap();
    root.batch_execute("UPDATE app.users SET is_bootstrap_owner=false WHERE is_bootstrap_owner")
        .await
        .unwrap();
    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,is_bootstrap_owner) VALUES($1,$2,'Upgrade Owner',true,true)",
        &[&owner, &format!("{owner}@example.test")],
    )
    .await
    .unwrap();
    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
        .await
        .unwrap();
    let worker = Arc::new(
        Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
            .await
            .unwrap(),
    );
    let db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let feed = Arc::new(Feed {
        latest: Mutex::new(None),
    });
    let release: Arc<dyn ReleasePort> = feed.clone();
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(worker.clone()),
        export: None,
        model: None,
        release: Some(release),
        proactive: Default::default(),
        archive: None,
        voice: None,
        reads: None,
        digest: None,
    };
    Fixture {
        root,
        producer,
        worker,
        jobs,
        feed,
        owner,
    }
}

impl Fixture {
    fn serve(&self, version: Option<&str>) {
        *self.feed.latest.lock().unwrap() = version.map(str::to_owned);
    }

    /// Queues one run of this kind for the owner and returns its final state.
    async fn run(&self, kind: &str) -> String {
        enqueue_now(&self.producer, self.owner, kind).await.unwrap();
        for _ in 0..50 {
            self.worker.run_one(&self.jobs).await.unwrap();
            let state: String = self
                .root
                .query_one(
                    "SELECT CASE WHEN state='pending' AND failure_code IS NOT NULL THEN 'failed' ELSE state END FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 AND attempts>0 AND state<>'running' ORDER BY run_at DESC LIMIT 1",
                    &[&self.owner, &kind],
                )
                .await
                .unwrap()
                .get(0);
            if state == "completed" || state == "failed" {
                return state;
            }
        }
        panic!("job never finished");
    }

    /// Runs the owner's queued notice, which the check queued.
    async fn drain_notice(&self) {
        for _ in 0..10 {
            self.worker.run_one(&self.jobs).await.unwrap();
        }
    }

    async fn record(&self) -> Option<String> {
        self.root
            .query_opt(
                "SELECT value->>'version' FROM app.instance_settings WHERE key='latest_release'",
                &[],
            )
            .await
            .unwrap()
            .map(|r| r.get(0))
    }

    async fn dump(&self) -> String {
        let jobs = self.root.query("SELECT actor_user_id::text, queue, state, attempts, failure_code FROM moss_queue.jobs WHERE queue LIKE 'system.upgrade%'", &[]).await.unwrap();
        let owners = self
            .root
            .query(
                "SELECT id::text FROM app.users WHERE is_bootstrap_owner ORDER BY created_at",
                &[],
            )
            .await
            .unwrap();
        format!(
            "me={} jobs={:?} owners={:?}",
            self.owner,
            jobs.iter()
                .map(|r| format!(
                    "{}/{}/{}/{}/{:?}",
                    r.get::<_, String>(0),
                    r.get::<_, String>(1),
                    r.get::<_, String>(2),
                    r.get::<_, i32>(3),
                    r.get::<_, Option<String>>(4)
                ))
                .collect::<Vec<_>>(),
            owners
                .iter()
                .map(|r| r.get::<_, String>(0))
                .collect::<Vec<_>>()
        )
    }

    async fn notices(&self, version: &str) -> i64 {
        self.root
            .query_one(
                "SELECT count(*) FROM app.notifications WHERE recipient_user_id=$1 AND metadata->>'kind'='upgrade_available' AND metadata->>'version'=$2",
                &[&self.owner, &version],
            )
            .await
            .unwrap()
            .get(0)
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_newer_release_is_recorded_and_told_once() {
    let f = fixture().await;
    f.serve(Some("v7.1.0"));
    assert_eq!(f.run(UPGRADE_CHECK).await, "completed");
    assert_eq!(f.record().await.as_deref(), Some("v7.1.0"));
    let notes: String = f
        .root
        .query_one(
            "SELECT value->>'notes' FROM app.instance_settings WHERE key='latest_release'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(notes, "Notes for v7.1.0");
    f.drain_notice().await;
    assert_eq!(f.notices("v7.1.0").await, 1, "{}", f.dump().await);
    let row = f
        .root
        .query_one("SELECT module_id, title FROM app.notifications WHERE recipient_user_id=$1 AND metadata->>'version'='v7.1.0'", &[&f.owner])
        .await
        .unwrap();
    assert_eq!(
        (row.get::<_, String>(0), row.get::<_, String>(1)),
        ("settings".into(), "Moss v7.1.0 is available".into())
    );

    // The same version again adds nothing, whether the check or the notice runs a second time.
    assert_eq!(f.run(UPGRADE_CHECK).await, "completed");
    f.drain_notice().await;
    assert_eq!(f.run(UPGRADE_NOTIFY).await, "completed");
    assert_eq!(f.notices("v7.1.0").await, 1);

    // A later release is a new notice.
    f.serve(Some("v7.2.0"));
    assert_eq!(f.run(UPGRADE_CHECK).await, "completed");
    f.drain_notice().await;
    assert_eq!(f.notices("v7.2.0").await, 1);
    assert_eq!(f.notices("v7.1.0").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn an_older_or_equal_release_records_nothing() {
    let f = fixture().await;
    for served in ["6.9.0", "7.0.0", "v7.0.0-rc.1"] {
        f.serve(Some(served));
        assert_eq!(f.run(UPGRADE_CHECK).await, "completed");
        assert_eq!(f.record().await, None, "served {served}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_feed_that_is_down_fails_the_check_and_records_nothing() {
    let f = fixture().await;
    f.serve(None);
    assert_eq!(f.run(UPGRADE_CHECK).await, "failed");
    assert_eq!(f.record().await, None);
}
