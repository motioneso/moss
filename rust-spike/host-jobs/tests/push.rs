//! Database proofs for the push jobs, against the real sender and the phase 8 push test peer.
//! Run only through scripts/run-gate.sh.
use chrono::{DateTime, TimeZone, Utc};
use moss_host_jobs::{chat_jobs, push_jobs, queue_specs, HostJobs};
use moss_platform_jobs::{Queue, Role};
use portability::secrets::{resolve_keyring, JsonSecretCipher};
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Map, Value};
use std::{collections::HashMap, process::Child, sync::Arc};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const SECRET: &str = "js482-throwaway-test-secret-0123456789";
// RFC 8292 / RFC 8291 sample keys: public test vectors, not credentials.
const VAPID_PUBLIC: &str =
    "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8";
const VAPID_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
const DEVICE_P256DH: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const DEVICE_AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn ai_env() -> HashMap<String, String> {
    HashMap::from([("JARVIS_AI_SECRET_KEY".to_string(), SECRET.to_string())])
}

fn seal(label: &str, value: Value) -> Value {
    let mut e = ai_env();
    e.insert("NODE_ENV".into(), "production".into());
    let keyring = resolve_keyring(
        "JARVIS_AI_SECRET_KEY",
        "JARVIS_AI_SECRET_KEY_ID",
        "JARVIS_AI_SECRET_KEYS",
        "",
        &e,
    )
    .unwrap();
    let Value::Object(map) = value else {
        panic!("object")
    };
    JsonSecretCipher::new(keyring, label).encrypt_json(&Map::from_iter(map))
}

/// The push test peer from the phase 8 fixtures, started as its own process.
struct Peer {
    child: Option<Child>,
    port: u16,
    http: reqwest::Client,
}

impl Peer {
    async fn start() -> Peer {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let script = format!(
            "{}/../cutover/fixtures/fixtures.py",
            env!("CARGO_MANIFEST_DIR")
        );
        let child = std::process::Command::new("python3")
            .args([
                "-I",
                &script,
                "push",
                "--bind",
                "127.0.0.1",
                "--port",
                &port.to_string(),
            ])
            .spawn()
            .expect("python3 starts the push peer");
        let peer = Peer {
            child: Some(child),
            port,
            http: reqwest::Client::new(),
        };
        for _ in 0..50 {
            if peer
                .http
                .get(format!("http://127.0.0.1:{port}/health"))
                .send()
                .await
                .is_ok()
            {
                std::env::set_var(
                    "MOSS_TEST_ONLY_PUSH_PEER",
                    format!("push.example.com=http://127.0.0.1:{port}"),
                );
                return peer;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("push peer never answered");
    }

    async fn receipts(&self, tag: &str) -> usize {
        let text = self
            .http
            .get(format!("http://127.0.0.1:{}/receipts", self.port))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let all: Vec<Value> = serde_json::from_str(&text).unwrap();
        all.iter()
            .filter(|r| r["path"].as_str().is_some_and(|p| p.ends_with(tag)))
            .count()
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Fixture {
    root: Client,
    producer: Arc<Queue>,
    worker: Arc<Queue>,
    jobs: HostJobs,
    owner: Uuid,
    tag: String,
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
        "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Push Jobs',false)",
        &[&owner, &format!("{owner}@example.test")],
    )
    .await
    .unwrap();
    let signing = seal("push signing key", json!({"privateKey": VAPID_PRIVATE}));
    root.execute(
        "INSERT INTO app.push_signing_key(id,public_key,private_key_ciphertext) VALUES('default',$1,$2) ON CONFLICT (id) DO UPDATE SET public_key=excluded.public_key, private_key_ciphertext=excluded.private_key_ciphertext",
        &[&VAPID_PUBLIC, &signing],
    )
    .await
    .unwrap();
    let tag = owner.simple().to_string();
    let sealed = seal(
        "push subscription",
        json!({"endpoint": format!("https://push.example.com/push/{tag}"), "p256dh": DEVICE_P256DH, "auth": DEVICE_AUTH}),
    );
    root.execute("INSERT INTO app.push_subscriptions(owner_user_id,endpoint_hash,credentials_ciphertext) VALUES($1,$2,$3)", &[&owner, &tag, &sealed])
        .await
        .unwrap();
    let producer = Arc::new(
        Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
            .await
            .unwrap(),
    );
    let worker = Arc::new(
        Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
            .await
            .unwrap(),
    );
    let db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let jobs = HostJobs {
        db,
        ai_env: Some(ai_env()),
        queue: Some(worker.clone()),
        export: None,
        model: None,
        release: None,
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
        owner,
        tag,
    }
}

impl Fixture {
    async fn notification(&self, urgency: &str, deferred: Option<DateTime<Utc>>) -> Uuid {
        let id = Uuid::new_v4();
        self.root
            .execute(
                "INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,module_id,urgency,deferred_until) VALUES($1,$2,$2,'Hello','first line',$3,$4,$5)",
                &[&id, &self.owner, &"chat", &urgency, &deferred],
            )
            .await
            .unwrap();
        id
    }

    /// Runs queued jobs until the one with this key has been attempted. Returns its state and failure code.
    async fn drive(&self, jobs: &HostJobs, queue: &str, key: Uuid) -> (String, Option<String>) {
        for _ in 0..100 {
            self.worker.run_one(jobs).await.unwrap();
            let row = self
                .root
                .query_opt(
                    "SELECT state, failure_code, attempts FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 AND idempotency_key=$3",
                    &[&self.owner, &queue, &key],
                )
                .await
                .unwrap();
            if let Some(r) = row {
                if r.get::<_, i32>(2) >= 1 {
                    return (r.get(0), r.get(1));
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("job was never attempted");
    }

    async fn deliver(&self, jobs: &HostJobs, notification: Uuid) -> (String, Option<String>) {
        push_jobs::enqueue_deliver(&self.producer, self.owner, notification, None)
            .await
            .unwrap();
        self.drive(
            jobs,
            push_jobs::PUSH_DELIVER,
            Uuid::new_v5(&notification, b""),
        )
        .await
    }

    async fn last_key(&self) -> Option<String> {
        self.root
            .query_one(
                "SELECT last_delivered_key FROM app.push_subscriptions WHERE owner_user_id=$1",
                &[&self.owner],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn claims(&self) -> i64 {
        self.root
            .query_one(
                "SELECT count(*) FROM app.push_delivery_claims WHERE owner_user_id=$1",
                &[&self.owner],
            )
            .await
            .unwrap()
            .get(0)
    }
}

// The peer address travels in one process-wide variable, so every proof runs in this one test.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn push_jobs_send_receipts_and_the_controls_fail() {
    let f = fixture().await;
    deliver_proof(&f).await;
    summary_proof(&f).await;
    heartbeat_proof(&f).await;
    reminder_proof(&f).await;
    deliver_reminder_proof(&f).await;
}

async fn deliver_proof(f: &Fixture) {
    let mut peer = Peer::start().await;

    // A saved notification becomes one receipt at the push peer, and the device remembers it.
    let first = f.notification("normal", None).await;
    assert_eq!(f.deliver(&f.jobs, first).await, ("completed".into(), None));
    assert_eq!(peer.receipts(&f.tag).await, 1);
    assert_eq!(f.last_key().await, Some(first.to_string()));
    assert_eq!(f.claims().await, 0, "lease must be released");

    // A repeat of the same notification is skipped by the device record, not sent twice.
    let at = Utc::now() - chrono::Duration::seconds(5);
    push_jobs::enqueue_deliver(&f.producer, f.owner, first, Some(at))
        .await
        .unwrap();
    let (state, _) = f
        .drive(
            &f.jobs,
            push_jobs::PUSH_DELIVER,
            Uuid::new_v5(&first, at.to_rfc3339().as_bytes()),
        )
        .await;
    assert_eq!(state, "completed");
    assert_eq!(
        peer.receipts(&f.tag).await,
        1,
        "a retried delivery must not repeat a success"
    );

    // Control: with the push peer stopped the row fails and nothing is recorded as delivered.
    peer.stop();
    let second = f.notification("normal", None).await;
    let (state, code) = f.deliver(&f.jobs, second).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler")),
        "stopped peer must fail the row"
    );
    assert_eq!(f.last_key().await, Some(first.to_string()));
    assert_eq!(f.claims().await, 0);

    // Control: a handler that cannot open its keys fails its row.
    let broken = HostJobs {
        db: Database::connect(&env("JS48_WORKER_URL"), 2, RuntimeRole::Worker)
            .await
            .unwrap(),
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
    };
    let third = f.notification("normal", None).await;
    let (state, code) = f.deliver(&broken, third).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler")),
        "broken handler must fail the row"
    );
}

fn broken(db: Database) -> HostJobs {
    HostJobs {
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
    }
}

async fn summary_proof(f: &Fixture) {
    let mut peer = Peer::start().await;
    let release = Utc
        .timestamp_opt(Utc::now().timestamp() - 30, 0)
        .single()
        .unwrap();
    let key = |at: DateTime<Utc>| {
        Uuid::new_v5(&f.owner, format!("summary:{}", at.timestamp()).as_bytes())
    };

    // Two notifications held back for the same moment become one summary receipt.
    f.notification("normal", Some(release)).await;
    f.notification("normal", Some(release)).await;
    push_jobs::enqueue_summary(&f.producer, f.owner, release)
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, push_jobs::PUSH_SUMMARY, key(release))
            .await,
        ("completed".into(), None)
    );
    assert_eq!(peer.receipts(&f.tag).await, 1);
    assert_eq!(
        f.last_key().await,
        Some(format!(
            "summary:{}",
            release.format("%Y-%m-%dT%H:%M:%S%.3fZ")
        ))
    );

    // Control: once everything held back has been read there is nothing to say, so no receipt.
    let read_at = release - chrono::Duration::seconds(60);
    let a = f.notification("normal", Some(read_at)).await;
    f.root
        .execute(
            "INSERT INTO app.notification_reads(notification_id,user_id) VALUES($1,$2)",
            &[&a, &f.owner],
        )
        .await
        .unwrap();
    push_jobs::enqueue_summary(&f.producer, f.owner, read_at)
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, push_jobs::PUSH_SUMMARY, key(read_at))
            .await,
        ("completed".into(), None)
    );
    assert_eq!(
        peer.receipts(&f.tag).await,
        1,
        "read notifications must not produce a summary"
    );

    // Control: with the push peer stopped the summary row fails.
    let late = release - chrono::Duration::seconds(120);
    f.notification("normal", Some(late)).await;
    peer.stop();
    push_jobs::enqueue_summary(&f.producer, f.owner, late)
        .await
        .unwrap();
    let (state, code) = f.drive(&f.jobs, push_jobs::PUSH_SUMMARY, key(late)).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler"))
    );

    // Control: a handler that cannot open its keys fails its row.
    let other = release - chrono::Duration::seconds(180);
    f.notification("normal", Some(other)).await;
    push_jobs::enqueue_summary(&f.producer, f.owner, other)
        .await
        .unwrap();
    let jobs = broken(
        Database::connect(&env("JS48_WORKER_URL"), 2, RuntimeRole::Worker)
            .await
            .unwrap(),
    );
    let (state, code) = f.drive(&jobs, push_jobs::PUSH_SUMMARY, key(other)).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler"))
    );
}

impl Fixture {
    async fn thread(&self) -> Uuid {
        let id = Uuid::new_v4();
        self.root
            .execute(
                "INSERT INTO app.chat_threads(id,owner_user_id,title) VALUES($1,$2,'Main')",
                &[&id, &self.owner],
            )
            .await
            .unwrap();
        id
    }

    async fn message(&self, thread: Uuid, role: &str, body: &str, metadata: Value) -> Uuid {
        let id = Uuid::new_v4();
        self.root
            .execute(
                &format!("INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,model_metadata) VALUES($1,$2,$3,'{role}','stored',$4,$5)"),
                &[&id, &thread, &self.owner, &body, &metadata],
            )
            .await
            .unwrap();
        id
    }

    async fn notice(&self, event_key: &str) -> Option<(Uuid, String, String, String)> {
        self.root
            .query_opt(
                "SELECT id,title,body,href FROM app.notifications WHERE recipient_user_id=$1 AND module_id='chat' AND event_key=$2",
                &[&self.owner, &event_key],
            )
            .await
            .unwrap()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
    }
}

async fn heartbeat_proof(f: &Fixture) {
    let mut peer = Peer::start().await;
    f.root
        .execute("INSERT INTO app.heartbeat_settings(owner_user_id,enabled,cadence_minutes,sources,origin) VALUES($1,true,30,'{}'::jsonb,'saved')", &[&f.owner])
        .await
        .unwrap();
    let thread = f.thread().await;
    let checkin = |occurrence: Uuid, title: &str| json!({"origin": {"kind": "heartbeat", "occurrenceId": occurrence, "items": [{"title": title, "findingId": Uuid::new_v4(), "source": "calendar"}]}});

    // A published check-in becomes a notification, and its push reaches the device.
    let occurrence = Uuid::new_v4();
    let message = f
        .message(
            thread,
            "assistant",
            "Dentist at 3",
            checkin(occurrence, "Dentist at 3"),
        )
        .await;
    chat_jobs::enqueue_heartbeat_notify(&f.producer, f.owner, occurrence, message)
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, chat_jobs::HEARTBEAT_NOTIFY, message).await,
        ("completed".into(), None)
    );
    let (id, title, body, href) = f
        .notice(&format!("heartbeat:{occurrence}"))
        .await
        .expect("check-in notification saved");
    assert_eq!(
        (title.as_str(), body.as_str(), href),
        (
            "Check-in from Moss",
            "Dentist at 3",
            format!("/chat/messages/{message}")
        )
    );
    assert_eq!(
        f.drive(&f.jobs, push_jobs::PUSH_DELIVER, Uuid::new_v5(&id, b""))
            .await,
        ("completed".into(), None)
    );
    assert_eq!(peer.receipts(&f.tag).await, 1);

    // Control: a handler that cannot queue the push fails its row, and the retry still queues it.
    let second = Uuid::new_v4();
    let message2 = f
        .message(thread, "assistant", "Lunch", checkin(second, "Lunch"))
        .await;
    chat_jobs::enqueue_heartbeat_notify(&f.producer, f.owner, second, message2)
        .await
        .unwrap();
    let jobs = broken(
        Database::connect(&env("JS48_WORKER_URL"), 2, RuntimeRole::Worker)
            .await
            .unwrap(),
    );
    let (state, code) = f.drive(&jobs, chat_jobs::HEARTBEAT_NOTIFY, message2).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler"))
    );
    f.root.execute("UPDATE moss_queue.jobs SET run_at=now() WHERE actor_user_id=$1 AND queue=$2 AND idempotency_key=$3", &[&f.owner, &chat_jobs::HEARTBEAT_NOTIFY, &message2]).await.unwrap();
    for _ in 0..20 {
        f.worker.run_one(&f.jobs).await.unwrap();
        if f.root.query_one("SELECT state FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 AND idempotency_key=$3", &[&f.owner, &chat_jobs::HEARTBEAT_NOTIFY, &message2]).await.unwrap().get::<_, String>(0) == "completed" {
            break;
        }
    }
    let (id2, ..) = f
        .notice(&format!("heartbeat:{second}"))
        .await
        .expect("saved before the failure");
    assert_eq!(
        f.drive(&f.jobs, push_jobs::PUSH_DELIVER, Uuid::new_v5(&id2, b""))
            .await,
        ("completed".into(), None)
    );
    assert_eq!(peer.receipts(&f.tag).await, 2);

    // Control: with check-ins switched off no notification is made.
    f.root
        .execute(
            "UPDATE app.heartbeat_settings SET enabled=false WHERE owner_user_id=$1",
            &[&f.owner],
        )
        .await
        .unwrap();
    let third = Uuid::new_v4();
    let message3 = f
        .message(thread, "assistant", "Gym", checkin(third, "Gym"))
        .await;
    chat_jobs::enqueue_heartbeat_notify(&f.producer, f.owner, third, message3)
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, chat_jobs::HEARTBEAT_NOTIFY, message3)
            .await,
        ("completed".into(), None)
    );
    assert!(
        f.notice(&format!("heartbeat:{third}")).await.is_none(),
        "switched-off check-ins must not notify"
    );
    peer.stop();
}

async fn reminder_proof(f: &Fixture) {
    let mut peer = Peer::start().await;
    let thread = f.thread().await;
    let source = f.message(thread, "user", "remind me", json!({})).await;
    let reserved = f
        .message(thread, "assistant", "Reminder: stretch", json!({}))
        .await;
    let reminder = Uuid::new_v4();
    f.root
        .execute(
            "INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,delay_seconds,due_at,state,delivered_at,late) \
             VALUES($1,$2,$3,$4,$5,'stretch',60,now()-interval '1 minute','queued',NULL,NULL)",
            &[&reminder, &f.owner, &thread, &source, &reserved],
        )
        .await
        .unwrap();
    f.root.execute("UPDATE app.chat_reminders SET state='delivered', delivered_at=now(), late=false WHERE id=$1", &[&reminder]).await.unwrap();

    // A delivered reminder gets a notification pointing at its message.
    chat_jobs::enqueue_notify_reminder(&f.producer, f.owner, reminder, 1, reserved)
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, chat_jobs::NOTIFY_REMINDER, reserved).await,
        ("completed".into(), None)
    );
    let (id, title, body, href) = f
        .notice(&reserved.to_string())
        .await
        .expect("reminder notification saved");
    assert_eq!(
        (title.as_str(), body.as_str(), href),
        (
            "Reminder from Moss",
            "Reminder: stretch",
            format!("/chat/messages/{reserved}")
        )
    );
    assert_eq!(
        f.drive(&f.jobs, push_jobs::PUSH_DELIVER, Uuid::new_v5(&id, b""))
            .await,
        ("completed".into(), None)
    );
    assert_eq!(peer.receipts(&f.tag).await, 1);

    // Control: a reminder that never delivered makes no notification.
    let source2 = f
        .message(thread, "user", "remind me again", json!({}))
        .await;
    let reserved2 = f
        .message(thread, "assistant", "Reminder: water", json!({}))
        .await;
    let dismissed = Uuid::new_v4();
    f.root
        .execute(
            "INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,delay_seconds,due_at,state,context_state,delivered_at,late) \
             VALUES($1,$2,$3,$4,$5,'water',60,now()-interval '1 minute','delivered','pending',now(),false)",
            &[&dismissed, &f.owner, &thread, &source2, &reserved2],
        )
        .await
        .unwrap();
    f.root.execute("UPDATE app.chat_reminders SET state='failed', delivered_at=NULL, late=NULL WHERE id=$1", &[&dismissed]).await.unwrap();
    chat_jobs::enqueue_notify_reminder(&f.producer, f.owner, dismissed, 1, reserved2)
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, chat_jobs::NOTIFY_REMINDER, reserved2)
            .await,
        ("completed".into(), None)
    );
    assert!(
        f.notice(&reserved2.to_string()).await.is_none(),
        "a failed reminder must not notify"
    );

    // Inside quiet hours a reminder is held back, unless the owner saved an allowance for it.
    f.root
        .execute(
            "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'quiet-hours','{\"enabled\":true,\"start\":\"00:00\",\"end\":\"23:59\",\"timezone\":\"UTC\"}'::jsonb)",
            &[&f.owner],
        )
        .await
        .unwrap();
    let mut held = Vec::new();
    for allow in [false, true] {
        let source = f.message(thread, "user", "remind me", json!({})).await;
        let reserved = f
            .message(thread, "assistant", "Reminder: quiet", json!({}))
            .await;
        let id = Uuid::new_v4();
        f.root
            .execute(
                "INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,delay_seconds,due_at) VALUES($1,$2,$3,$4,$5,'quiet',60,now())",
                &[&id, &f.owner, &thread, &source, &reserved],
            )
            .await
            .unwrap();
        f.root.execute("UPDATE app.chat_reminders SET state='delivered', delivered_at=now(), late=false WHERE id=$1", &[&id]).await.unwrap();
        if allow {
            f.root.execute("INSERT INTO app.chat_reminder_quiet_allowances(reminder_id,owner_user_id) VALUES($1,$2)", &[&id, &f.owner]).await.unwrap();
        }
        chat_jobs::enqueue_notify_reminder(&f.producer, f.owner, id, 1, reserved)
            .await
            .unwrap();
        assert_eq!(
            f.drive(&f.jobs, chat_jobs::NOTIFY_REMINDER, reserved).await,
            ("completed".into(), None)
        );
        let deferred: Option<DateTime<Utc>> = f
            .root
            .query_one("SELECT deferred_until FROM app.notifications WHERE recipient_user_id=$1 AND event_key=$2", &[&f.owner, &reserved.to_string()])
            .await
            .unwrap()
            .get(0);
        held.push(deferred.is_some());
    }
    assert_eq!(
        held,
        vec![true, false],
        "only the allowed reminder skips quiet hours"
    );
    f.root
        .execute(
            "DELETE FROM app.preferences WHERE owner_user_id=$1 AND key='quiet-hours'",
            &[&f.owner],
        )
        .await
        .unwrap();
    peer.stop();
}

struct Seeded {
    id: Uuid,
    reserved: Uuid,
}

/// A queued reminder in the owner's main chat. Its reserved message does not exist until delivery.
async fn seed_reminder(f: &Fixture, thread: Uuid, delay_s: i32) -> Seeded {
    let source = f.message(thread, "user", "remind me", json!({})).await;
    let (id, reserved) = (Uuid::new_v4(), Uuid::new_v4());
    f.root
        .execute(
            "INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,delay_seconds,due_at) \
             VALUES($1,$2,$3,$4,$5,'stretch',$6,now())",
            &[&id, &f.owner, &thread, &source, &reserved, &delay_s],
        )
        .await
        .unwrap();
    Seeded { id, reserved }
}

/// A clock-time reminder whose deadline has already passed. The insert guard forbids past due times,
/// so the row is written with triggers off on this setup connection only.
async fn seed_overdue_reminder(f: &Fixture, thread: Uuid) -> Seeded {
    let source = f.message(thread, "user", "remind me", json!({})).await;
    let (id, reserved) = (Uuid::new_v4(), Uuid::new_v4());
    f.root
        .batch_execute(&format!(
            "SET session_replication_role = replica;
             INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,timing,delay_seconds,due_at,local_due,time_zone,deadline_at)
             VALUES('{id}','{}','{thread}','{source}','{reserved}','stretch','local_clock',NULL,now()-interval '2 minutes',
                    to_char((now()-interval '2 minutes') AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI'),'UTC',now()-interval '1 minute');
             RESET session_replication_role;",
            f.owner
        ))
        .await
        .unwrap();
    Seeded { id, reserved }
}

async fn reminder_state(f: &Fixture, id: Uuid) -> (String, i32) {
    let r = f
        .root
        .query_one(
            "SELECT state, version FROM app.chat_reminders WHERE id=$1",
            &[&id],
        )
        .await
        .unwrap();
    (r.get(0), r.get(1))
}

async fn posted(f: &Fixture, reserved: Uuid) -> i64 {
    f.root
        .query_one(
            "SELECT count(*) FROM app.chat_messages WHERE id=$1",
            &[&reserved],
        )
        .await
        .unwrap()
        .get(0)
}

async fn queued_notify(f: &Fixture, reserved: Uuid) -> i64 {
    f.root
        .query_one(
            "SELECT count(*) FROM moss_queue.jobs WHERE queue=$1 AND idempotency_key=$2",
            &[&chat_jobs::NOTIFY_REMINDER, &reserved],
        )
        .await
        .unwrap()
        .get(0)
}

async fn deliver_reminder_proof(f: &Fixture) {
    use moss_host_jobs::reminder_deliver::{enqueue_deliver_reminder, DELIVER_REMINDER};
    let mut peer = Peer::start().await;
    let main: Uuid = Uuid::new_v4();
    f.root.execute("INSERT INTO app.chat_threads(id,owner_user_id,title,is_main) VALUES($1,$2,'Main chat',true)", &[&main, &f.owner]).await.unwrap();
    let run = |r: Uuid, v: i64| async move {
        tokio::time::sleep(std::time::Duration::from_millis(3200)).await;
        enqueue_deliver_reminder(
            &f.producer,
            f.owner,
            r,
            v,
            Utc::now() - chrono::Duration::seconds(1),
        )
        .await
        .unwrap();
        f.drive(
            &f.jobs,
            DELIVER_REMINDER,
            Uuid::new_v5(&r, format!("deliver:{v}").as_bytes()),
        )
        .await
    };

    // A due reminder posts its message, is marked delivered, and the chain ends in one push receipt.
    let a = seed_reminder(f, main, 1).await;
    assert_eq!(run(a.id, 1).await, ("completed".into(), None));
    assert_eq!(posted(f, a.reserved).await, 1);
    assert_eq!(reminder_state(f, a.id).await.0, "delivered");
    assert_eq!(queued_notify(f, a.reserved).await, 1);
    assert_eq!(
        f.drive(&f.jobs, chat_jobs::NOTIFY_REMINDER, a.reserved)
            .await,
        ("completed".into(), None)
    );
    let (nid, _, _, _) = f
        .notice(&a.reserved.to_string())
        .await
        .expect("reminder notification saved");
    assert_eq!(
        f.drive(&f.jobs, push_jobs::PUSH_DELIVER, Uuid::new_v5(&nid, b""))
            .await,
        ("completed".into(), None)
    );
    let before = peer.receipts(&f.tag).await;
    assert!(before >= 1);

    // A repeated delivery of the same version posts nothing more.
    assert_eq!(run(a.id, 1).await.0, "completed");
    assert_eq!(posted(f, a.reserved).await, 1);

    // Control: a stale version posts nothing.
    let b = seed_reminder(f, main, 1).await;
    assert_eq!(run(b.id, 7).await.0, "completed");
    assert_eq!(
        posted(f, b.reserved).await,
        0,
        "a stale version must not post"
    );
    assert_eq!(reminder_state(f, b.id).await.0, "queued");

    // Control: a reminder past its deadline posts nothing and expires.
    let c = seed_overdue_reminder(f, main).await;
    assert_eq!(run(c.id, 1).await.0, "completed");
    assert_eq!(
        posted(f, c.reserved).await,
        0,
        "an expired reminder must not post"
    );
    assert_eq!(reminder_state(f, c.id).await.0, "expired");

    // Control: a reminder not yet due fails its row and posts nothing.
    let d = seed_reminder(f, main, 3600).await;
    assert_eq!(
        run(d.id, 1).await,
        ("pending".into(), Some("handler".into()))
    );
    assert_eq!(posted(f, d.reserved).await, 0);

    // Control: a handler that cannot open its keys fails its row.
    let e = seed_reminder(f, main, 1).await;
    tokio::time::sleep(std::time::Duration::from_millis(3200)).await;
    enqueue_deliver_reminder(
        &f.producer,
        f.owner,
        e.id,
        1,
        Utc::now() - chrono::Duration::seconds(1),
    )
    .await
    .unwrap();
    let jobs = broken(
        Database::connect(&env("JS48_WORKER_URL"), 2, RuntimeRole::Worker)
            .await
            .unwrap(),
    );
    let (state, code) = f
        .drive(&jobs, DELIVER_REMINDER, Uuid::new_v5(&e.id, b"deliver:1"))
        .await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler")),
        "a handler that cannot queue its follow-up must fail its row"
    );
    assert_eq!(queued_notify(f, e.reserved).await, 0);

    // The retry with a working handler queues the missing follow-up and does not post twice.
    f.root
        .execute(
            "UPDATE moss_queue.jobs SET run_at=now() WHERE queue=$1 AND idempotency_key=$2",
            &[&DELIVER_REMINDER, &Uuid::new_v5(&e.id, b"deliver:1")],
        )
        .await
        .unwrap();
    assert_eq!(
        f.drive(&f.jobs, DELIVER_REMINDER, Uuid::new_v5(&e.id, b"deliver:1"))
            .await
            .0,
        "completed"
    );
    assert_eq!(posted(f, e.reserved).await, 1);
    assert_eq!(queued_notify(f, e.reserved).await, 1);

    // Control: with the push peer stopped the push row of a delivered reminder fails.
    let g = seed_reminder(f, main, 1).await;
    assert_eq!(run(g.id, 1).await.0, "completed");
    assert_eq!(
        f.drive(&f.jobs, chat_jobs::NOTIFY_REMINDER, g.reserved)
            .await
            .0,
        "completed"
    );
    let (gid, _, _, _) = f
        .notice(&g.reserved.to_string())
        .await
        .expect("notification");
    peer.stop();
    let (state, code) = f
        .drive(&f.jobs, push_jobs::PUSH_DELIVER, Uuid::new_v5(&gid, b""))
        .await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("pending", Some("handler"))
    );
}
