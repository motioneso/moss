//! Database proofs for `chat.archive-day`. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use chrono::Utc;
use moss_host_jobs::archive_job::{
    enqueue_archive_day, local_day_if_enabled, ArchiveFailure, ArchivePort, ARCHIVE_DAY,
};
use moss_host_jobs::{queue_specs, HostJobs};
use moss_platform_jobs::{Queue, Role};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

/// Records each call and answers with what the test set.
struct Fake {
    calls: Mutex<Vec<(Uuid, String, String, Value)>>,
    answer: Mutex<Result<Value, bool>>,
}

#[async_trait]
impl ArchivePort for Fake {
    async fn write(
        &self,
        actor: Uuid,
        date: &str,
        folder: &str,
        sessions: Value,
    ) -> Result<Value, ArchiveFailure> {
        self.calls
            .lock()
            .unwrap()
            .push((actor, date.into(), folder.into(), sessions));
        match &*self.answer.lock().unwrap() {
            Ok(v) => Ok(v.clone()),
            Err(true) => Err(ArchiveFailure::Conflict),
            Err(false) => Err(ArchiveFailure::Other),
        }
    }
}

async fn user(root: &Client, enabled: bool) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Archive Owner')",
        &[&id, &format!("{id}@example.test")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'chat-archive.enabled',$2),($1,'locale',$3)",
        &[&id, &json!(enabled), &json!({"timezone":"America/New_York","region":"en-US","dateFormat":"12"})],
    )
    .await
    .unwrap();
    id
}

async fn turn(root: &Client, owner: Uuid, thread: Uuid, role: &str, body: &str, at: &str) {
    root.execute(
        "INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata, tool_metadata, created_at, updated_at)
         VALUES ($1,$2,$3,$4::text::app.chat_message_role,'stored',$5,'{}','{\"selectedTools\":[]}',$6::text::timestamptz,$6::text::timestamptz)",
        &[&Uuid::new_v4(), &thread, &owner, &role, &body, &at],
    )
    .await
    .unwrap();
}

async fn thread(root: &Client, owner: Uuid, title: &str, incognito: bool) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) VALUES ($1,$2,$3,$4,'drawer',false,now())",
        &[&id, &owner, &title, &incognito],
    )
    .await
    .unwrap();
    id
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn the_archive_job_reads_only_the_owners_day_and_records_status() {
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

    let (a, b, off) = (
        user(&root, true).await,
        user(&root, true).await,
        user(&root, false).await,
    );
    // 14:00 UTC on 2026-12-07 is 9:00 AM in New York.
    let ta = thread(&root, a, "Trip plan", false).await;
    turn(
        &root,
        a,
        ta,
        "user",
        "Where should we stay?",
        "2026-12-07T14:00:00Z",
    )
    .await;
    turn(
        &root,
        a,
        ta,
        "assistant",
        "Near the station.",
        "2026-12-07T14:00:05Z",
    )
    .await;
    root.execute(
        "UPDATE app.chat_messages SET tool_metadata = '{\"visualReplyV1\":{\"fallbackText\":\"VISUAL-FALLBACK map of the station\"}}' WHERE thread_id=$1 AND role = 'assistant'",
        &[&ta],
    )
    .await
    .unwrap();
    turn(
        &root,
        a,
        ta,
        "user",
        "tomorrow's question",
        "2026-12-08T14:00:00Z",
    )
    .await;
    let private = thread(&root, a, "Private", true).await;
    turn(
        &root,
        a,
        private,
        "user",
        "incognito words",
        "2026-12-07T15:00:00Z",
    )
    .await;
    let tb = thread(&root, b, "Other account", false).await;
    turn(
        &root,
        b,
        tb,
        "user",
        "second account words",
        "2026-12-07T14:30:00Z",
    )
    .await;
    let toff = thread(&root, off, "Off", false).await;
    turn(
        &root,
        off,
        toff,
        "user",
        "off words",
        "2026-12-07T14:30:00Z",
    )
    .await;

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
        answer: Mutex::new(Ok(
            json!({"written":true,"path":"Moss/Chats/2026-12-07.md"}),
        )),
    });
    let port: Arc<dyn ArchivePort> = fake.clone();
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(queue.clone()),
        export: None,
        model: None,
        release: None,
        proactive: Default::default(),
        archive: Some(port),
        voice: None,
        reads: None,
        digest: None,
    };

    let status = |owner: Uuid| {
        let root = &root;
        async move {
            root.query_opt("SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key='chat-archive.status'", &[&owner])
                .await
                .unwrap()
                .map(|r| r.get::<_, Value>(0))
        }
    };
    let run = |owner: Uuid| {
        let (producer, queue, jobs) = (&producer, &queue, &jobs);
        async move {
            enqueue_archive_day(producer, owner, "2026-12-07", Uuid::new_v4())
                .await
                .unwrap();
            for _ in 0..6 {
                queue.run_one(jobs).await.unwrap();
            }
        }
    };

    // The producer follows the setting.
    for (owner, expect) in [(a, true), (off, false)] {
        let cx = DataContext::open(&jobs.db, &AccessContext::new(owner, Uuid::new_v4()))
            .await
            .unwrap();
        let day = local_day_if_enabled(cx.db(), owner, "2026-12-08T03:30:00Z".parse().unwrap())
            .await
            .unwrap();
        cx.commit().await.unwrap();
        assert_eq!(
            day,
            expect.then(|| "2026-12-07".to_owned()),
            "a late-evening turn is still the owner's 7th"
        );
    }

    // First owner: one call, only their own turns for that local day, label in their zone.
    run(a).await;
    {
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(
            (calls[0].0, calls[0].1.as_str(), calls[0].2.as_str()),
            (a, "2026-12-07", "Moss/Chats")
        );
        let text = calls[0].3.to_string();
        assert!(
            text.contains("Where should we stay?") && text.contains("Near the station."),
            "{text}"
        );
        assert!(
            text.contains("VISUAL-FALLBACK map of the station"),
            "assistant visual reply text is kept: {text}"
        );
        assert!(
            !text.contains("second account")
                && !text.contains("tomorrow")
                && !text.contains("incognito"),
            "{text}"
        );
        assert_eq!(calls[0].3[0]["timeLabel"], "9:00 AM");
    }
    assert_eq!(status(a).await, Some(Value::Null));

    // Second account sees only its own turns.
    run(b).await;
    {
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        let text = calls[1].3.to_string();
        assert!(
            text.contains("second account words") && !text.contains("Where should we stay?"),
            "{text}"
        );
    }

    // Setting off: no call.
    run(off).await;
    assert_eq!(fake.calls.lock().unwrap().len(), 2);

    // Writer outcomes become the old statuses.
    for (answer, state, reason) in [
        (
            Ok(json!({"written":false,"path":null,"reason":"no-notes-source"})),
            "paused",
            "No notes folder is connected.",
        ),
        (
            Ok(json!({"written":false,"path":null,"reason":"bad-folder"})),
            "failed",
            "The transcript folder setting isn't valid.",
        ),
        (
            Err(true),
            "failed",
            "Today's note already exists and wasn't written by chat archiving.",
        ),
        (
            Err(false),
            "failed",
            "Something went wrong while saving today's chat archive.",
        ),
    ] {
        *fake.answer.lock().unwrap() = answer;
        run(a).await;
        assert_eq!(
            status(a).await,
            Some(json!({"state": state, "reason": reason}))
        );
    }
    *fake.answer.lock().unwrap() = Ok(json!({"written":true,"path":"x"}));
    run(a).await;
    assert_eq!(
        status(a).await,
        Some(Value::Null),
        "a good write clears the status"
    );
    let _ = (Utc::now(), ARCHIVE_DAY);
}
