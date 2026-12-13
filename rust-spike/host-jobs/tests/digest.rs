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
