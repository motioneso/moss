//! Database proofs for the host jobs. Run only through scripts/run-gate.sh.
use moss_host_jobs::{enqueue_now, ensure_schedules, queue_specs, work, HostJobs, KINDS};
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{Database, RuntimeRole};
use std::sync::{atomic::AtomicBool, Arc};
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
    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Host Jobs',false)",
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
    Fixture {
        root,
        producer,
        worker,
        jobs: HostJobs {
            db,
            ai_env: None,
            queue: None,
            export: None,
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
    /// Runs the one queued job of this kind and returns its final state.
    async fn run(&self, kind: &str) -> String {
        enqueue_now(&self.producer, self.owner, kind).await.unwrap();
        // Other tests' runs share the queue; drain until this owner's job is finished.
        for _ in 0..50 {
            self.worker.run_one(&self.jobs).await.unwrap();
            let row = self
                .root
                .query_one(
                    "SELECT state FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 ORDER BY run_at DESC LIMIT 1",
                    &[&self.owner, &kind],
                )
                .await
                .unwrap();
            let state: String = row.get(0);
            if state == "completed" || state == "failed" {
                return state;
            }
        }
        panic!("job never finished");
    }

    async fn count(&self, sql: &str) -> i64 {
        self.root.query_one(sql, &[]).await.unwrap().get(0)
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn purges_old_rows_and_keeps_newer_ones() {
    let f = fixture().await;
    let o = f.owner;

    // Audit log: 100 days old goes, one day old stays.
    for (age, tool) in [(100, "old"), (1, "new")] {
        f.root
            .execute(
                "INSERT INTO app.moss_action_audit_log(id,owner_user_id,tool_module_id,tool_name,action_kind,approval_mode,outcome,occurred_at) \
                 VALUES(gen_random_uuid(),$1,'m',$2,'write','auto','success',now()-make_interval(days=>$3))",
                &[&o, &tool, &age],
            )
            .await
            .unwrap();
    }
    // Activity detail: expired goes, unexpired stays.
    for (days, tag) in [(-1i32, "old"), (20, "new")] {
        let id = Uuid::new_v4();
        f.root
            .execute(
                "INSERT INTO app.moss_model_activity_log(id,kind,action,outcome,model_name,result,owner_user_id) VALUES($1,'chat','chat','ok','m','completed',$2)",
                &[&id, &o],
            )
            .await
            .unwrap();
        f.root
            .execute(
                "INSERT INTO app.moss_activity_detail(activity_id,owner_user_id,quote,steps,expires_at) VALUES($1,$2,$3,'[]'::jsonb,now()+make_interval(days=>$4))",
                &[&id, &o, &tag, &days],
            )
            .await
            .unwrap();
    }
    // Diagnostic log: 10 days old goes, now stays.
    for (age, msg) in [(10, "old"), (0, "new")] {
        f.root
            .execute(
                "INSERT INTO app.diagnostic_log_records(occurred_at,process,level,component,message,owner_user_id) \
                 VALUES(now()-make_interval(days=>$1),'api',40,'api',$2,$3)",
                &[&age, &msg, &o],
            )
            .await
            .unwrap();
    }
    // Focus judgments: 40 days old goes, 1 day old stays.
    for (age, block) in [(40, "old"), (1, "new")] {
        f.root
            .execute(
                "INSERT INTO app.focus_judgments(owner_user_id,block_ref,label,reason,created_at) \
                 VALUES($1,$2,'focused','r',now()-make_interval(days=>$3))",
                &[&o, &block, &age],
            )
            .await
            .unwrap();
    }

    for k in KINDS.iter().filter(|k| k.purge.is_some()) {
        assert_eq!(f.run(k.queue).await, "completed", "{}", k.queue);
    }

    let gone = |table: &str, col: &str, val: &str| {
        format!("SELECT count(*) FROM app.{table} WHERE {col}='{val}' AND owner_user_id='{o}'")
    };
    assert_eq!(
        f.count(&gone("moss_action_audit_log", "tool_name", "old"))
            .await,
        0
    );
    assert_eq!(
        f.count(&gone("moss_action_audit_log", "tool_name", "new"))
            .await,
        1
    );
    assert_eq!(
        f.count(&gone("moss_activity_detail", "quote", "old")).await,
        0
    );
    assert_eq!(
        f.count(&gone("moss_activity_detail", "quote", "new")).await,
        1
    );
    assert_eq!(
        f.count(&gone("diagnostic_log_records", "message", "old"))
            .await,
        0
    );
    assert_eq!(
        f.count(&gone("diagnostic_log_records", "message", "new"))
            .await,
        1
    );
    assert_eq!(
        f.count(&gone("focus_judgments", "block_ref", "old")).await,
        0
    );
    assert_eq!(
        f.count(&gone("focus_judgments", "block_ref", "new")).await,
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn schedules_are_saved_once_and_fire_when_due() {
    let f = fixture().await;
    ensure_schedules(&f.producer, f.owner).await.unwrap();

    // A repeat (the app reopening) must keep the saved next run, not push it out.
    f.root
        .execute(
            "UPDATE moss_queue.schedules SET next_at='2030-01-01T00:00:00Z' WHERE actor_user_id=$1",
            &[&f.owner],
        )
        .await
        .unwrap();
    ensure_schedules(&f.producer, f.owner).await.unwrap();
    let kept = f
        .count(&format!("SELECT count(*) FROM moss_queue.schedules WHERE actor_user_id='{}' AND next_at='2030-01-01T00:00:00Z'", f.owner))
        .await;
    assert_eq!(
        kept,
        KINDS.iter().filter(|k| k.cron.is_some()).count() as i64,
        "repeat moved next_at"
    );
    let scheduled = KINDS.iter().filter(|k| k.cron.is_some()).count() as i64;
    let rows = f
        .count(&format!(
            "SELECT count(*) FROM moss_queue.schedules WHERE actor_user_id='{}'",
            f.owner
        ))
        .await;
    assert_eq!(rows, scheduled);

    // Make every schedule due, then let the worker loop fire them.
    f.root
        .execute("UPDATE moss_queue.schedules SET next_at=now()-interval '1 minute' WHERE actor_user_id=$1", &[&f.owner])
        .await
        .unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = Arc::new(
        Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
            .await
            .unwrap(),
    );
    let auth = Database::connect(&env("JS48_AUTH_URL"), 1, RuntimeRole::Auth)
        .await
        .unwrap();
    let vaults_dir = std::env::temp_dir().join(format!("js484-sched-{}", Uuid::new_v4()));
    let export = Some(moss_host_jobs::export::ExportEnv { auth, vaults_dir });
    let jobs = Arc::new(HostJobs {
        db: Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
            .await
            .unwrap(),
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
    });
    let handle = tokio::spawn(work(worker, jobs, stop.clone()));
    let mut done = 0;
    for _ in 0..40 {
        done = f
            .count(&format!("SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id='{}' AND state='completed'", f.owner))
            .await;
        if done == scheduled {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    handle.abort();
    assert_eq!(done, scheduled);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn host_queue_works_again_after_its_connection_drops() {
    use access_context::AccessContext;
    use safety_core::db::DataContext;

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
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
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

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn producer_and_worker_queues_deliver_jobs_after_connections_drop() {
    let f = fixture().await;
    // Exercise both handles before the drop so each holds a live backend session.
    ensure_schedules(&f.producer, f.owner).await.unwrap();
    assert!(f.worker.claim().await.unwrap().is_none());

    let dropped: i64 = f
        .root
        .query_one(
            "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity
              WHERE usename IN ('jarvis_app_runtime', 'jarvis_worker_runtime')
                AND datname = current_database()",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(dropped >= 2, "expected both producer and worker sessions");

    // Enqueue a job on the producer after its backend was killed, then run it on the worker.
    enqueue_now(&f.producer, f.owner, moss_host_jobs::DIAGNOSTICS_LOG_PURGE)
        .await
        .expect("producer reconnects after its connection drops");
    let mut completed = false;
    for _ in 0..20 {
        let _ = f.worker.run_one(&f.jobs).await;
        let count = f
            .count(&format!(
                "SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id='{}' AND queue='{}' AND state='completed'",
                f.owner,
                moss_host_jobs::DIAGNOSTICS_LOG_PURGE
            ))
            .await;
        if count > 0 {
            completed = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(completed, "worker reconnects and finishes the queued job");
}
