//! Database proofs for `notifications.digest.compose`. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use moss_host_jobs::digest_job::{enqueue_digest, DigestPort, Sent, PREFERENCE_KEY};
use moss_host_jobs::{queue_specs, HostJobs};
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

struct Fake {
    calls: Mutex<Vec<(Uuid, String, String, String)>>,
    answer: Mutex<u8>,
}

#[async_trait]
impl DigestPort for Fake {
    async fn send(&self, actor: Uuid, to: &str, subject: &str, text: &str) -> Sent {
        self.calls
            .lock()
            .unwrap()
            .push((actor, to.into(), subject.into(), text.into()));
        match *self.answer.lock().unwrap() {
            0 => Sent::Sent,
            1 => Sent::NoSender,
            _ => Sent::Failed,
        }
    }
}

async fn user(root: &Client, digest: Option<bool>) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Digest Owner')",
        &[&id, &format!("{id}@example.test")],
    )
    .await
    .unwrap();
    if let Some(enabled) = digest {
        root.execute(
            "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,$2,$3)",
            &[&id, &PREFERENCE_KEY, &json!({"enabled":enabled,"cadence":"daily","scheduleMetadata":{"targetTime":"07:00","timezone":"UTC"}})],
        )
        .await
        .unwrap();
    }
    id
}

async fn note(
    root: &Client,
    owner: Uuid,
    title: &str,
    body: Option<&str>,
    module: Option<&str>,
) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,module_id) VALUES($1,NULL,$2,$3,$4,$5)",
        &[&id, &owner, &title, &body, &module],
    )
    .await
    .unwrap();
    id
}

async fn saved(root: &Client, owner: Uuid) -> Value {
    root.query_one(
        "SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key=$2",
        &[&owner, &PREFERENCE_KEY],
    )
    .await
    .unwrap()
    .get(0)
}

async fn prepare_queue(root: &Client) {
    root.batch_execute("SELECT pg_advisory_lock(246248)")
        .await
        .unwrap();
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
    root.batch_execute("SELECT pg_advisory_unlock(246248)")
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn the_digest_sends_one_mail_with_only_the_owners_new_notifications() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    prepare_queue(&root).await;

    let (a, b, off) = (
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(false)).await,
    );
    let first = note(
        &root,
        a,
        "Lunch moved",
        Some("12:30 at the cafe"),
        Some("calendar"),
    )
    .await;
    let second = note(&root, a, "Call Sam", None, Some("tasks")).await;
    note(&root, a, "No module", None, None).await;
    note(&root, a, "Muted module", None, Some("muted")).await;
    root.execute("INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'notifications:muted','{\"enabled\":false}')", &[&a]).await.unwrap();
    let read = note(&root, a, "Already read", None, Some("calendar")).await;
    root.execute(
        "INSERT INTO app.notification_reads(notification_id,user_id) VALUES($1,$2)",
        &[&read, &a],
    )
    .await
    .unwrap();
    note(&root, a, "Quiet hours", None, Some("calendar")).await;
    root.execute("UPDATE app.notifications SET deferred_until = now() + interval '1 day' WHERE title='Quiet hours'", &[]).await.unwrap();
    note(
        &root,
        b,
        "SECOND-ACCOUNT-SECRET",
        Some("must not leak"),
        Some("calendar"),
    )
    .await;
    note(&root, off, "Off owner", None, Some("calendar")).await;

    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
        .await
        .unwrap();
    let queue = Arc::new(
        Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
            .await
            .unwrap(),
    );
    let db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let fake = Arc::new(Fake {
        calls: Mutex::new(Vec::new()),
        answer: Mutex::new(0),
    });
    let port: Arc<dyn DigestPort> = fake.clone();
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(queue.clone()),
        export: None,
        model: None,
        release: None,
        proactive: Default::default(),
        archive: None,
        voice: None,
        reads: None,
        digest: Some(port),
    };
    let run = |owner: Uuid| {
        let (producer, queue, jobs) = (&producer, &queue, &jobs);
        async move {
            enqueue_digest(producer, owner).await.unwrap();
            for _ in 0..4 {
                queue.run_one(jobs).await.unwrap();
            }
        }
    };

    // Off: nothing is sent and nothing is saved.
    run(off).await;
    assert!(
        fake.calls.lock().unwrap().is_empty(),
        "a digest that is off must not send"
    );
    assert!(saved(&root, off).await.get("lastDigestSentAt").is_none());

    // On: one mail naming the owner's two visible notifications, in order.
    run(a).await;
    {
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let (actor, to, subject, text) = &calls[0];
        assert_eq!(*actor, a);
        assert_eq!(to, &format!("{a}@example.test"));
        assert_eq!(subject, "Moss notification digest");
        assert_eq!(
            text,
            "Moss notification digest\n\n- Lunch moved\n  12:30 at the cafe\n- Call Sam\n\nManage digest settings: http://localhost:3000/settings?section=notifications"
        );
        assert!(
            !text.contains("SECOND-ACCOUNT-SECRET")
                && !text.contains("Already read")
                && !text.contains("Quiet hours")
        );
    }
    let after = saved(&root, a).await;
    assert!(after["lastDigestSentAt"].as_str().unwrap().ends_with('Z'));
    assert_eq!(after["enabled"], true);
    let _ = (first, second);

    // A second run with nothing new sends nothing and keeps the watermark.
    run(a).await;
    assert_eq!(
        fake.calls.lock().unwrap().len(),
        1,
        "nothing new must not send"
    );
    assert_eq!(saved(&root, a).await, after);

    // A failed send and a missing sender save nothing, so the next run tries again.
    note(&root, a, "Later one", None, Some("calendar")).await;
    for answer in [1u8, 2] {
        *fake.answer.lock().unwrap() = answer;
        run(a).await;
        assert_eq!(
            saved(&root, a).await,
            after,
            "no watermark move without a send"
        );
    }
    *fake.answer.lock().unwrap() = 0;
    run(a).await;
    {
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), 4);
        assert!(calls[3].3.contains("- Later one") && !calls[3].3.contains("Lunch moved"));
    }

    // The second owner's own digest holds only their own notification.
    run(b).await;
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[4].0, b);
    assert!(
        calls[4].3.contains("SECOND-ACCOUNT-SECRET")
            && !calls[4].3.contains("Lunch moved")
            && !calls[4].3.contains("Off owner")
    );
}

/// Control: with the row rule off, the first owner's digest would carry the second owner's
/// notification. Run by hand with `DIGEST_CONTROL=rls`; the gate leaves it ignored.
#[tokio::test]
#[ignore = "control, run with DIGEST_CONTROL=rls"]
async fn control_without_row_rules_the_second_account_leaks() {
    if std::env::var("DIGEST_CONTROL").as_deref() != Ok("rls") {
        return;
    }
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    prepare_queue(&root).await;
    root.batch_execute("ALTER TABLE app.notifications NO FORCE ROW LEVEL SECURITY; ALTER TABLE app.notifications DISABLE ROW LEVEL SECURITY").await.unwrap();
    let (a, b) = (user(&root, Some(true)).await, user(&root, Some(true)).await);
    note(&root, a, "Mine", None, Some("calendar")).await;
    note(&root, b, "SECOND-ACCOUNT-SECRET", None, Some("calendar")).await;
    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
        .await
        .unwrap();
    let queue = Arc::new(
        Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
            .await
            .unwrap(),
    );
    let db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let fake = Arc::new(Fake {
        calls: Mutex::new(Vec::new()),
        answer: Mutex::new(0),
    });
    let port: Arc<dyn DigestPort> = fake.clone();
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(queue.clone()),
        export: None,
        model: None,
        release: None,
        proactive: Default::default(),
        archive: None,
        voice: None,
        reads: None,
        digest: Some(port),
    };
    enqueue_digest(&producer, a).await.unwrap();
    for _ in 0..4 {
        queue.run_one(&jobs).await.unwrap();
    }
    let text = fake
        .calls
        .lock()
        .unwrap()
        .first()
        .map(|c| c.3.clone())
        .unwrap_or_default();
    root.batch_execute("ALTER TABLE app.notifications ENABLE ROW LEVEL SECURITY; ALTER TABLE app.notifications FORCE ROW LEVEL SECURITY").await.unwrap();
    assert!(
        text.contains("SECOND-ACCOUNT-SECRET"),
        "with the row rule off the second account leaks: {text}"
    );
}

/// Restored preferences are enough: exercise the exact host startup called by moss-server,
/// without any HTTP request, app-open hook, import release, or manual enqueue.
#[tokio::test]
#[ignore = "needs the gate's database"]
async fn moved_digests_resume_at_server_start_without_opening_the_app() {
    use chrono::{DateTime, Utc};
    use moss_host_jobs::digest_job::DIGEST_COMPOSE;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, connection) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    prepare_queue(&root).await;
    root.batch_execute(include_str!("../../backup/sql/phase8_pending_jobs.sql"))
        .await
        .unwrap();
    let (
        daily,
        weekly,
        completed,
        uncertain,
        watermark_missing,
        off,
        empty,
        failed_old,
        unknown_old,
        recovered,
    ) = (
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(false)).await,
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
        user(&root, Some(true)).await,
    );
    root.execute("UPDATE app.preferences SET value_json = value_json || $2 WHERE owner_user_id=$1 AND key=$3",
        &[&weekly, &json!({"cadence":"weekly", "scheduleMetadata":{"targetTime":"08:15","timezone":"America/Los_Angeles","dayOfWeek":2}}), &PREFERENCE_KEY]).await.unwrap();
    note(&root, daily, "Moved daily notice", None, Some("calendar")).await;
    note(&root, weekly, "Moved weekly notice", None, Some("tasks")).await;
    note(
        &root,
        completed,
        "Already mailed before moving",
        None,
        Some("calendar"),
    )
    .await;
    // The saved format truncates to milliseconds; keep the already-mailed row before it.
    tokio::time::sleep(Duration::from_millis(2)).await;
    let watermark = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    root.execute("UPDATE app.preferences SET value_json = value_json || $2 WHERE owner_user_id=$1 AND key=$3",
        &[&completed, &json!({"lastDigestSentAt":watermark}), &PREFERENCE_KEY]).await.unwrap();
    note(
        &root,
        uncertain,
        "May already have been mailed",
        None,
        Some("calendar"),
    )
    .await;
    note(
        &root,
        watermark_missing,
        "Completed but missing watermark",
        None,
        Some("calendar"),
    )
    .await;
    note(
        &root,
        empty,
        "First notice after an empty digest",
        None,
        Some("calendar"),
    )
    .await;
    for owner in [failed_old, unknown_old] {
        root.execute("UPDATE app.preferences SET value_json=value_json || $2 WHERE owner_user_id=$1 AND key=$3",
            &[&owner, &json!({"lastDigestSentAt":"2026-12-01T00:00:00.000Z"}), &PREFERENCE_KEY]).await.unwrap();
        note(
            &root,
            owner,
            "Uncertain contents after an older watermark",
            None,
            Some("calendar"),
        )
        .await;
    }
    let recovered_watermark = (Utc::now() - chrono::Duration::minutes(1))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    root.execute(
        "UPDATE app.preferences SET value_json=value_json || $2 WHERE owner_user_id=$1 AND key=$3",
        &[
            &recovered,
            &json!({"lastDigestSentAt":recovered_watermark}),
            &PREFERENCE_KEY,
        ],
    )
    .await
    .unwrap();
    root.execute("INSERT INTO app.notifications(id,recipient_user_id,title,module_id,created_at,updated_at) VALUES($1,$2,'Already covered after a failed run','calendar',now()-interval '3 days',now()-interval '3 days')", &[&Uuid::new_v4(),&recovered]).await.unwrap();
    // The old worker persists the digest's result in pg-boss output. Completed is
    // not a send receipt by itself: empty runs and failed sends also complete.
    for (owner, state, output) in [
        (daily, "created", Value::Null),
        (weekly, "created", Value::Null),
        (completed, "completed", json!({"status":"sent","count":1})),
        (uncertain, "active", Value::Null),
        (
            watermark_missing,
            "completed",
            json!({"status":"sent","count":1}),
        ),
        (completed, "created", Value::Null),
        (
            empty,
            "completed",
            json!({"status":"skipped","reason":"empty"}),
        ),
        (failed_old, "completed", json!({"status":"failed"})),
        (failed_old, "created", Value::Null),
        (unknown_old, "completed", Value::Null),
        (recovered, "completed", json!({"status":"failed"})),
        (recovered, "completed", json!({"status":"sent","count":1})),
        (recovered, "created", Value::Null),
    ] {
        let sql = format!("INSERT INTO pgboss.job(id,name,state,data,output,started_on,singleton_key,start_after,completed_on) VALUES($1,$2,'{state}',$3,$5,CASE WHEN '{state}'='active' THEN now() END,$4,'2026-12-11T00:00:00Z',CASE WHEN '{state}'='completed' THEN CASE WHEN $3::jsonb->>'actorUserId'=$6 AND $5::jsonb->>'status'='failed' THEN now()-interval '2 days' ELSE now()-interval '30 seconds' END END)");
        root.execute(
            &sql,
            &[
                &Uuid::new_v4(),
                &DIGEST_COMPOSE,
                &json!({"actorUserId":owner}),
                &owner.to_string(),
                &output,
                &recovered.to_string(),
            ],
        )
        .await
        .unwrap();
    }
    root.execute("INSERT INTO pgboss.schedule(name,key,cron,timezone,data) VALUES($1,$2,'0 7 * * *','UTC',$3)", &[&DIGEST_COMPOSE, &daily.to_string(), &json!({"actorUserId":daily})]).await.unwrap();
    for pass in 0..2 {
        let output = std::process::Command::new(env("F73_PENDING_FIXTURE"))
            .arg("f73")
            .env("FIXTURE_ADMIN_URL", env("JS48_BOOTSTRAP_URL"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "the real import mapping must succeed"
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["jobs"]["newRecords"], if pass == 0 { 13 } else { 0 });
    }
    assert_eq!(
        root.query_one(
            "SELECT count(*) FROM app.preferences WHERE owner_user_id=$1 AND key=$2",
            &[&uncertain, &moss_host_jobs::digest_job::IMPORT_HOLD_KEY]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        1
    );
    if std::env::var("F73_DIGEST_CONTROL").as_deref() == Ok("drop-import-hold") {
        root.execute(
            "DELETE FROM app.preferences WHERE owner_user_id=$1 AND key=$2",
            &[&uncertain, &moss_host_jobs::digest_job::IMPORT_HOLD_KEY],
        )
        .await
        .unwrap();
    }
    let fake = Arc::new(Fake {
        calls: Mutex::new(Vec::new()),
        answer: Mutex::new(0),
    });
    let producer_url = env("JS48_APP_URL");
    let worker_url = env("JS48_WORKER_URL");
    let stop = Arc::new(AtomicBool::new(false));
    let queue = moss_host_jobs::start(
        &producer_url,
        &worker_url,
        stop.clone(),
        None,
        None,
        None,
        None,
        Default::default(),
        None,
        None,
        None,
        Some(fake.clone()),
    )
    .await
    .unwrap();
    let owners = vec![daily, weekly, completed, empty, recovered];
    let schedules = root.query("SELECT actor_user_id,cron,timezone,next_at FROM moss_queue.schedules WHERE queue=$1 AND actor_user_id=ANY($2) ORDER BY actor_user_id", &[&DIGEST_COMPOSE, &owners]).await.unwrap();
    assert_eq!(
        schedules.len(),
        5,
        "startup must restore every enabled owner's digest without app open"
    );
    for row in &schedules {
        let owner: Uuid = row.get(0);
        assert_eq!(
            row.get::<_, String>(1),
            if owner == weekly {
                "15 8 * * TUE"
            } else {
                "0 7 * * *"
            }
        );
        assert_eq!(
            row.get::<_, String>(2),
            if owner == weekly {
                "America/Los_Angeles"
            } else {
                "UTC"
            }
        );
        assert!(row.get::<_, DateTime<Utc>>(3) > Utc::now());
    }
    assert_eq!(
        root.query_one(
            "SELECT count(*) FROM moss_queue.schedules WHERE queue=$1 AND actor_user_id=$2",
            &[&DIGEST_COMPOSE, &off]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        0
    );
    assert!(
        fake.calls.lock().unwrap().is_empty(),
        "startup must not replay imported sends"
    );
    assert_eq!(root.query_one("SELECT count(*) FROM moss_import.pending_jobs WHERE source_installation='f73' AND released_job_id IS NOT NULL", &[]).await.unwrap().get::<_,i64>(0), 0);
    assert_eq!(
        root.query_one(
            "SELECT count(*) FROM moss_queue.schedules WHERE queue=$1 AND actor_user_id=$2",
            &[&DIGEST_COMPOSE, &uncertain]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        0,
        "uncertain sends stay held"
    );
    assert_eq!(
        root.query_one(
            "SELECT count(*) FROM moss_queue.schedules WHERE queue=$1 AND actor_user_id=$2",
            &[&DIGEST_COMPOSE, &watermark_missing]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        0,
        "a completion receipt without a usable watermark must not repeat old contents"
    );
    for owner in [failed_old, unknown_old] {
        assert_eq!(
            root.query_one(
                "SELECT count(*) FROM moss_queue.schedules WHERE queue=$1 AND actor_user_id=$2",
                &[&DIGEST_COMPOSE, &owner]
            )
            .await
            .unwrap()
            .get::<_, i64>(0),
            0,
            "failed or unknown completed sends stay held even with an older watermark"
        );
    }
    assert_eq!(root.query_one("SELECT count(*) FROM app.preferences WHERE owner_user_id=$1 AND key LIKE 'notifications:digest-import-%'", &[&empty]).await.unwrap().get::<_,i64>(0),0,
        "a proven empty skipped run must not pause future digests");
    assert_eq!(root.query_one("SELECT count(*) FROM moss_import.schedules WHERE source_installation='f73' AND source_name=$1 AND NOT released", &[&DIGEST_COMPOSE]).await.unwrap().get::<_, i64>(0), 1);
    stop.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(400)).await;
    drop(queue);
    // A second server start, then the app's existing reconciliation path, must keep exactly
    // the same next run and the same one schedule per owner.
    let stop = Arc::new(AtomicBool::new(false));
    let queue = moss_host_jobs::start(
        &producer_url,
        &worker_url,
        stop.clone(),
        None,
        None,
        None,
        None,
        Default::default(),
        None,
        None,
        None,
        Some(fake.clone()),
    )
    .await
    .unwrap();
    let app = Database::connect(&producer_url, 4, RuntimeRole::App)
        .await
        .unwrap();
    for owner in owners
        .iter()
        .chain([&uncertain, &watermark_missing, &failed_old, &unknown_old])
    {
        let cx = safety_core::db::DataContext::open(
            &app,
            &safety_core::access::AccessContext::new(*owner, Uuid::new_v4()),
        )
        .await
        .unwrap();
        let p = moss_host_jobs::digest_job::read_preference(&cx, *owner)
            .await
            .unwrap();
        moss_host_jobs::digest_settings::write_preference(&cx, &p)
            .await
            .unwrap();
        cx.commit().await.unwrap();
        moss_host_jobs::digest_job::reconcile_schedule(&queue, *owner, &p)
            .await
            .unwrap();
    }
    let again = root.query("SELECT actor_user_id,cron,timezone,next_at FROM moss_queue.schedules WHERE queue=$1 AND actor_user_id=ANY($2) ORDER BY actor_user_id", &[&DIGEST_COMPOSE, &owners]).await.unwrap();
    assert_eq!(again.len(), schedules.len());
    for (before, after) in schedules.iter().zip(&again) {
        assert_eq!(
            before.get::<_, DateTime<Utc>>(3),
            after.get::<_, DateTime<Utc>>(3)
        );
    }
    // Advance only these saved schedules, never enqueue a job ourselves. The actual scheduler
    // and worker must send the two new digests and suppress the already mailed notification.
    root.execute("UPDATE moss_queue.schedules SET next_at=now()-interval '1 second' WHERE queue=$1 AND actor_user_id=ANY($2)", &[&DIGEST_COMPOSE, &owners]).await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let completed_count: i64 = root.query_one("SELECT count(*) FROM moss_queue.jobs WHERE queue=$1 AND actor_user_id=ANY($2) AND state='completed'", &[&DIGEST_COMPOSE, &owners]).await.unwrap().get(0);
            if completed_count == 5 { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    // A queued attempt cannot bypass the hold, even if a schedule/job predates it.
    for owner in [uncertain, failed_old, unknown_old] {
        enqueue_digest(&queue, owner).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let failures: i64 = root.query_one("SELECT count(*) FROM moss_queue.jobs WHERE queue=$1 AND actor_user_id=$2 AND state='failed'", &[&DIGEST_COMPOSE, &owner]).await.unwrap().get(0);
                if failures == 1 { break; }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.unwrap();
    }
    stop.store(true, Ordering::Relaxed);
    let calls = fake.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    assert!(calls
        .iter()
        .any(|c| c.0 == daily && c.3.contains("Moved daily notice")));
    assert!(calls
        .iter()
        .any(|c| c.0 == weekly && c.3.contains("Moved weekly notice")));
    assert!(!calls.iter().any(|c| c.0 == completed
        || c.0 == uncertain
        || c.0 == watermark_missing
        || c.0 == failed_old
        || c.0 == unknown_old
        || c.0 == recovered));
    assert!(calls
        .iter()
        .any(|c| c.0 == empty && c.3.contains("First notice after an empty digest")));
    assert_eq!(saved(&root, completed).await["lastDigestSentAt"], watermark);
    assert_eq!(
        saved(&root, recovered).await["lastDigestSentAt"],
        recovered_watermark
    );
}
