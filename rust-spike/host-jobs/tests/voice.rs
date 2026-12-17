//! Database proofs for `chat.voice-request`. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use chrono::Utc;
use moss_chat_store::voice::{self, Input, Request};
use moss_host_jobs::voice_request::{boot_id, enqueue_voice_request, Dispatch, Settle, VoiceTurns};
use moss_host_jobs::{queue_specs, HostJobs};
use moss_platform_jobs::{Queue, Role};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database, RuntimeRole};
use std::sync::{Arc, Mutex};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

/// Stands in for the shell's runner. Rows are read and changed as the app role, as the shell does.
struct Fake {
    app: Database,
    calls: Mutex<Vec<(Uuid, String)>>,
    answer: Mutex<Result<Dispatch, String>>,
}

#[async_trait]
impl VoiceTurns for Fake {
    async fn load(&self, owner: Uuid, request: Uuid) -> Result<Option<Request>, String> {
        let cx = DataContext::open(&self.app, &AccessContext::new(owner, Uuid::new_v4()))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let row = voice::get(cx.db(), request, false)
            .await
            .map_err(|e| e.to_string())?;
        cx.commit().await.map_err(|e| format!("{e:?}"))?;
        Ok(row)
    }

    async fn settle(&self, owner: Uuid, request: Uuid, how: Settle) -> Result<(), String> {
        let cx = DataContext::open(&self.app, &AccessContext::new(owner, Uuid::new_v4()))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let now = Utc::now();
        match how {
            Settle::Interrupt => voice::interrupt(cx.db(), request, now).await,
            Settle::Hold => voice::hold_for_confirmation(cx.db(), request, now).await,
        }
        .map_err(|e| e.to_string())?;
        cx.commit().await.map_err(|e| format!("{e:?}"))
    }

    async fn submit(
        &self,
        owner: Uuid,
        request: &Request,
        _boot: Uuid,
    ) -> Result<Dispatch, String> {
        self.calls
            .lock()
            .unwrap()
            .push((owner, request.transcript.clone()));
        match &*self.answer.lock().unwrap() {
            Ok(Dispatch::Started) => Ok(Dispatch::Started),
            Ok(Dispatch::Deferred) => Ok(Dispatch::Deferred),
            Ok(Dispatch::Unclaimed) => Ok(Dispatch::Unclaimed),
            Err(e) => Err(e.clone()),
        }
    }
}

async fn owner_with_main(root: &Client) -> (Uuid, Uuid) {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Voice Owner')",
        &[&id, &format!("{id}@example.test")],
    )
    .await
    .unwrap();
    let thread = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) VALUES ($1,$2,'Main',false,'drawer',true,now())",
        &[&thread, &id],
    )
    .await
    .unwrap();
    (id, thread)
}

async fn request(db: &Database, owner: Uuid, thread: Uuid, recording: &str, text: &str) -> Uuid {
    let input = Input {
        source_device_id: "ring",
        recording_id: recording,
        source_fingerprint: &"a".repeat(64),
        transcript_revision: 1,
        transcript: text,
        captured_at: Some(Utc::now()),
        automatic: true,
    };
    let cx = DataContext::open(db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let (row, _) = voice::admit(cx.db(), thread, &input, Utc::now())
        .await
        .unwrap()
        .unwrap();
    cx.commit().await.unwrap();
    assert_eq!(row.state, "queued");
    row.id
}

/// Jobs still waiting to offer this request again.
async fn waiting(root: &Client, id: Uuid) -> i64 {
    root.query_one(
        "SELECT count(*) FROM moss_queue.jobs WHERE queue='chat.voice-request' AND state='pending' AND payload->'params'->>'resourceId' = $1",
        &[&id.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

async fn state(root: &Client, id: Uuid) -> String {
    root.query_one(
        "SELECT state::text FROM app.chat_voice_requests WHERE id=$1",
        &[&id],
    )
    .await
    .unwrap()
    .get(0)
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn the_voice_job_offers_the_owners_own_request_and_settles_failures() {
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

    let ((a, ta), (b, _tb)) = (owner_with_main(&root).await, owner_with_main(&root).await);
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
    let app = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let fake = Arc::new(Fake {
        app: app.clone(),
        calls: Mutex::new(Vec::new()),
        answer: Mutex::new(Ok(Dispatch::Started)),
    });
    let port: Arc<dyn VoiceTurns> = fake.clone();
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(queue.clone()),
        export: None,
        model: None,
        release: None,
        proactive: Default::default(),
        archive: None,
        voice: Some(port),
        reads: None,
        digest: None,
    };
    let run = |owner: Uuid, id: Uuid| {
        let (producer, queue, jobs) = (&producer, &queue, &jobs);
        async move {
            enqueue_voice_request(producer, owner, id, 0).await.unwrap();
            for _ in 0..3 {
                queue.run_one(jobs).await.unwrap();
            }
        }
    };

    // The owner's job offers the transcript from their own row, once.
    let first = request(&app, a, ta, "rec-1", "remind me to call the dentist").await;
    run(a, first).await;
    assert_eq!(
        *fake.calls.lock().unwrap(),
        vec![(a, "remind me to call the dentist".to_owned())]
    );
    assert_eq!(
        waiting(&root, first).await,
        1,
        "a started turn leaves a look-in job, so a restart mid-turn is caught"
    );

    // A job for another account's request finds no row and offers nothing.
    let second = request(&app, a, ta, "rec-2", "this belongs to the first account").await;
    run(b, second).await;
    assert_eq!(
        fake.calls.lock().unwrap().len(),
        1,
        "the second account's job never saw the first account's row"
    );
    assert_eq!(state(&root, second).await, "queued");

    // A start that fails before the claim leaves the row queued for the queue's retry.
    *fake.answer.lock().unwrap() = Err("runner down".into());
    run(a, second).await;
    assert_eq!(state(&root, second).await, "queued");
    assert_eq!(
        waiting(&root, second).await,
        1,
        "the failed start is offered again, not dropped"
    );

    // A busy Main defers: the row stays queued and one later offer is waiting.
    let busy = request(&app, a, ta, "rec-busy", "asked while a turn runs").await;
    *fake.answer.lock().unwrap() = Ok(Dispatch::Deferred);
    run(a, busy).await;
    assert_eq!(
        (
            state(&root, busy).await.as_str(),
            waiting(&root, busy).await
        ),
        ("queued", 1)
    );

    // A row another server run left dispatching is interrupted, not offered again.
    let third = request(&app, a, ta, "rec-3", "left over from the last run").await;
    let other_boot = Uuid::new_v4();
    assert_ne!(other_boot, boot_id());
    let cx = DataContext::open(&app, &AccessContext::new(a, Uuid::new_v4()))
        .await
        .unwrap();
    voice::claim(cx.db(), third, other_boot, Utc::now())
        .await
        .unwrap()
        .unwrap();
    cx.commit().await.unwrap();
    let before = fake.calls.lock().unwrap().len();
    run(a, third).await;
    assert_eq!(state(&root, third).await, "interrupted");
    assert_eq!(fake.calls.lock().unwrap().len(), before);

    // This run's own turn is watched while recent, and interrupted once it is 15 minutes old.
    let fourth = request(&app, a, ta, "rec-4", "a turn that never settled").await;
    let cx = DataContext::open(&app, &AccessContext::new(a, Uuid::new_v4()))
        .await
        .unwrap();
    voice::claim(cx.db(), fourth, boot_id(), Utc::now())
        .await
        .unwrap()
        .unwrap();
    cx.commit().await.unwrap();
    run(a, fourth).await;
    assert_eq!(
        (
            state(&root, fourth).await.as_str(),
            waiting(&root, fourth).await
        ),
        ("dispatching", 1)
    );
    let fifth = request(&app, a, ta, "rec-5", "a turn claimed long ago").await;
    let cx = DataContext::open(&app, &AccessContext::new(a, Uuid::new_v4()))
        .await
        .unwrap();
    voice::claim(
        cx.db(),
        fifth,
        boot_id(),
        Utc::now() - chrono::Duration::minutes(20),
    )
    .await
    .unwrap()
    .unwrap();
    cx.commit().await.unwrap();
    run(a, fifth).await;
    assert_eq!(state(&root, fifth).await, "interrupted");
}
