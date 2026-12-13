//! Database proofs for `chat.heartbeat-beat` and `chat.heartbeat-sweep`. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use moss_host_jobs::heartbeat::{BeatResult, HEARTBEAT_BEAT};
use moss_host_jobs::model_jobs::{Ability, Answer, Embedded, ModelPort, ModelUsage};
use moss_host_jobs::source_read::SourceReader;
use moss_host_jobs::{queue_specs, HostJobs};
use moss_platform_contracts::Error;
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

/// Answers each owner's read from what the test planted for that owner.
struct Reader {
    by_owner: Mutex<HashMap<Uuid, Value>>,
    calls: Mutex<Vec<(Uuid, String)>>,
}

#[async_trait]
impl SourceReader for Reader {
    async fn read(&self, actor: Uuid, tool: &str, _: Value) -> Result<Value, ()> {
        self.calls.lock().unwrap().push((actor, tool.to_owned()));
        if tool != "tasks.heartbeatWindow" {
            return Err(());
        }
        self.by_owner.lock().unwrap().get(&actor).cloned().ok_or(())
    }
}

/// Picks every item it is shown and writes a plain note, or fails when told to stop.
struct Model {
    up: Mutex<bool>,
    calls: Mutex<usize>,
    /// Counts the next answer reports. None stands for a provider that reports nothing.
    usage: Mutex<Option<ModelUsage>>,
}

#[async_trait]
impl ModelPort for Model {
    async fn generate(
        &self,
        _: Uuid,
        ability: Ability,
        prompt: &str,
        _: u32,
    ) -> Result<String, Error> {
        assert_eq!(ability, Ability::JsonEconomy);
        *self.calls.lock().unwrap() += 1;
        if !*self.up.lock().unwrap() {
            return Err(Error::Unavailable);
        }
        let items = prompt
            .lines()
            .last()
            .unwrap()
            .strip_prefix("Items: ")
            .unwrap();
        let items: Vec<Value> = serde_json::from_str(items).unwrap();
        let selected: Vec<Value> = items
            .iter()
            .map(|i| json!({"findingId": i["findingId"], "note": "Coming up soon."}))
            .collect();
        Ok(format!(
            "```json\n{}\n```",
            json!({"selected": selected, "intro": "Quick heads up."})
        ))
    }
    async fn generate_counted(
        &self,
        actor: Uuid,
        ability: Ability,
        prompt: &str,
        max: u32,
    ) -> Result<Answer, Error> {
        let text = self.generate(actor, ability, prompt, max).await?;
        Ok(Answer {
            text,
            usage: *self.usage.lock().unwrap(),
        })
    }
    async fn embed_document(&self, _: Uuid, _: &str) -> Result<Embedded, Error> {
        Err(Error::Unavailable)
    }
}

fn read_of(title: &str, entity: &str) -> Value {
    json!({"revision": Uuid::new_v4().to_string(), "nextBoundaryAt": null, "items": [
        {"entityKey": entity, "episodeKey": "e1", "title": title, "at": "2026-12-09T17:00:00Z", "kind": "task", "facts": {}}]})
}

async fn user(root: &Client) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Beat Owner')",
        &[&id, &format!("{id}@example.test")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'locale',$2)",
        &[
            &id,
            &json!({"timezone":"America/Los_Angeles","region":"en-US","dateFormat":"12"}),
        ],
    )
    .await
    .unwrap();
    id
}

struct Fixture {
    root: Client,
    jobs: HostJobs,
    producer: Queue,
    reader: Arc<Reader>,
    model: Arc<Model>,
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
    let reader = Arc::new(Reader {
        by_owner: Mutex::new(HashMap::new()),
        calls: Mutex::new(Vec::new()),
    });
    let model = Arc::new(Model {
        up: Mutex::new(true),
        calls: Mutex::new(0),
        usage: Mutex::new(None),
    });
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(queue),
        export: None,
        model: Some(model.clone()),
        release: None,
        proactive: Default::default(),
        archive: None,
        voice: None,
        reads: Some(reader.clone()),
        digest: None,
    };
    Fixture {
        root,
        jobs,
        producer,
        reader,
        model,
    }
}

/// Removes queued heartbeat jobs so later test files in the same database start from an empty queue.
async fn clear_queue(root: &Client) {
    root.execute(
        "DELETE FROM moss_queue.jobs WHERE queue LIKE 'chat.heartbeat%'",
        &[],
    )
    .await
    .unwrap();
}

fn due(owner: Uuid) -> Value {
    json!({"resourceId": Uuid::new_v4(), "version": 0, "owner": owner.to_string()})
}

async fn occurrence(root: &Client, id: Uuid) -> (String, i16, Vec<String>) {
    let r = root.query_one("SELECT outcome, item_count, unavailable_sources FROM app.heartbeat_occurrences WHERE id=$1", &[&id]).await.unwrap();
    (r.get(0), r.get(1), r.get(2))
}

async fn beat(f: &Fixture, owner: Uuid) -> (BeatResult, Uuid) {
    let params = due(owner);
    let id: Uuid = params["resourceId"].as_str().unwrap().parse().unwrap();
    (f.jobs.run_beat(owner, &params).await.unwrap(), id)
}

async fn messages(root: &Client, owner: Uuid) -> Vec<(String, Value)> {
    root.query("SELECT body, model_metadata FROM app.chat_messages WHERE owner_user_id=$1 ORDER BY created_at", &[&owner])
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect()
}

async fn notifications(root: &Client, owner: Uuid) -> i64 {
    root.query_one("SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='chat.heartbeat-notify'", &[&owner]).await.unwrap().get(0)
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_due_task_becomes_one_check_in_and_one_notification() {
    let f = fixture().await;
    let (a, b) = (user(&f.root).await, user(&f.root).await);
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(a, read_of("Pay the rent", "task-a"));
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(b, read_of("SECOND-ACCOUNT-ONLY", "task-b"));

    let (result, occ) = beat(&f, a).await;
    assert_eq!(result, BeatResult::Checked);
    assert_eq!(occurrence(&f.root, occ).await.0, "message");
    let sent = messages(&f.root, a).await;
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0]
            .0
            .starts_with("Quick heads up.\n- Pay the rent (Dec 9, 2026, 9:00 AM): Coming up soon."),
        "{}",
        sent[0].0
    );
    assert!(!sent[0].0.contains("SECOND-ACCOUNT-ONLY"));
    let origin = &sent[0].1["origin"];
    assert_eq!(origin["kind"], "heartbeat");
    assert_eq!(origin["occurrenceId"], occ.to_string());
    assert_eq!(origin["items"].as_array().unwrap().len(), 1);
    assert_eq!(notifications(&f.root, a).await, 1);
    // The first owner's reads were made as the first owner, and the second owner has nothing.
    assert!(f
        .reader
        .calls
        .lock()
        .unwrap()
        .iter()
        .all(|(who, _)| *who == a));
    assert!(messages(&f.root, b).await.is_empty());
    let findings: i64 = f.root.query_one("SELECT count(*) FROM app.heartbeat_findings WHERE owner_user_id=$1 AND state='published'", &[&a]).await.unwrap().get(0);
    assert_eq!(findings, 1);

    // The schedule moved on, so an immediate second beat is not due.
    let mut params = due(a);
    params["version"] = json!(1);
    assert_eq!(
        f.jobs.run_beat(a, &params).await.unwrap(),
        BeatResult::NotDue
    );
    assert_eq!(messages(&f.root, a).await.len(), 1);

    // Unread sources are named on the occurrence.
    assert_eq!(
        occurrence(&f.root, occ).await.2,
        vec!["calendar", "memory", "sports", "news"]
    );
    clear_queue(&f.root).await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn muted_and_settled_items_send_nothing() {
    let f = fixture().await;
    let a = user(&f.root).await;
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(a, read_of("Pay the rent", "task-a"));
    f.root
        .execute("INSERT INTO app.heartbeat_mutes(id, owner_user_id, scope, source, entity_key, label) VALUES ($1,$2,'item','tasks','task-a','Pay the rent')", &[&Uuid::new_v4(), &a])
        .await
        .unwrap();
    let (result, occ) = beat(&f, a).await;
    assert_eq!(result, BeatResult::Checked);
    assert!(messages(&f.root, a).await.is_empty());
    assert_eq!(notifications(&f.root, a).await, 0);
    assert_eq!(occurrence(&f.root, occ).await.0, "degraded");
    assert_eq!(
        *f.model.calls.lock().unwrap(),
        0,
        "a fully muted check never asks the model"
    );

    // A topic mute and a settled finding behave the same.
    let b = user(&f.root).await;
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(b, read_of("Pay the rent", "task-b"));
    f.root
        .execute("INSERT INTO app.heartbeat_findings(id, owner_user_id, source, entity_key, episode_key, state, occurrence_id, updated_at) VALUES ($1,$2,'tasks','task-b','e1','published',$3,now())", &[&Uuid::new_v4(), &b, &Uuid::new_v4()])
        .await
        .unwrap();
    beat(&f, b).await;
    assert!(messages(&f.root, b).await.is_empty());
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_used_up_allowance_holds_the_check() {
    let f = fixture().await;
    let a = user(&f.root).await;
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(a, read_of("Pay the rent", "task-a"));
    for attempt in 1..=6i16 {
        f.root
            .execute(
                "INSERT INTO app.heartbeat_allowance_charges(owner_user_id, local_date, occurrence_id, attempt) VALUES ($1, (now() AT TIME ZONE 'America/Los_Angeles')::date, $2, $3)",
                &[&a, &Uuid::new_v4(), &attempt],
            )
            .await
            .unwrap();
    }
    let (result, occ) = beat(&f, a).await;
    assert_eq!(result, BeatResult::Checked);
    assert_eq!(occurrence(&f.root, occ).await.0, "held_allowance");
    assert!(messages(&f.root, a).await.is_empty());
    assert_eq!(*f.model.calls.lock().unwrap(), 0);
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_stopped_model_fails_the_check_and_publishes_nothing() {
    let f = fixture().await;
    let a = user(&f.root).await;
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(a, read_of("Pay the rent", "task-a"));
    *f.model.up.lock().unwrap() = false;
    let (_, occ) = beat(&f, a).await;
    assert_eq!(occurrence(&f.root, occ).await.0, "failed");
    assert!(messages(&f.root, a).await.is_empty());
    assert_eq!(notifications(&f.root, a).await, 0);
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn two_sweeps_queue_one_beat_per_owner() {
    let f = fixture().await;
    let (a, b) = (user(&f.root).await, user(&f.root).await);
    let keeper = user(&f.root).await;
    f.jobs.run_sweep(keeper).await.unwrap();
    f.jobs.run_sweep(keeper).await.unwrap();
    for owner in [a, b] {
        let n: i64 = f
            .root
            .query_one("SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 AND state IN ('pending','running')", &[&owner, &HEARTBEAT_BEAT])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 1, "one beat for each owner");
    }
    let _ = &f.producer;
    clear_queue(&f.root).await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn the_sweep_schedule_is_saved_at_start_with_nobody_signed_in() {
    let f = fixture().await;
    // Shares the single bootstrap owner with the upgrade proofs, so one test at a time holds it.
    f.root
        .batch_execute("SELECT pg_advisory_lock(246249)")
        .await
        .unwrap();
    f.root
        .batch_execute("UPDATE app.users SET is_bootstrap_owner=false WHERE is_bootstrap_owner")
        .await
        .unwrap();
    f.root
        .batch_execute("DELETE FROM moss_queue.schedules WHERE queue='chat.heartbeat-sweep'")
        .await
        .unwrap();
    // No owner yet, as on a fresh install: nothing is saved and nothing fails.
    f.jobs
        .save_sweep_schedule_at_start(&f.producer)
        .await
        .unwrap();
    let none: i64 = f
        .root
        .query_one(
            "SELECT count(*) FROM moss_queue.schedules WHERE queue='chat.heartbeat-sweep'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(none, 0);
    let owner = user(&f.root).await;
    f.root
        .execute(
            "UPDATE app.users SET is_bootstrap_owner=true WHERE id=$1",
            &[&owner],
        )
        .await
        .unwrap();
    // Twice, as on two restarts: one schedule, under the owner, on the five-minute cron.
    f.jobs
        .save_sweep_schedule_at_start(&f.producer)
        .await
        .unwrap();
    f.jobs
        .save_sweep_schedule_at_start(&f.producer)
        .await
        .unwrap();
    let rows = f.root.query("SELECT actor_user_id, cron, timezone FROM moss_queue.schedules WHERE queue='chat.heartbeat-sweep'", &[]).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<_, Uuid>(0), owner);
    assert_eq!(rows[0].get::<_, String>(1), "*/5 * * * *");
    assert_eq!(rows[0].get::<_, String>(2), "UTC");
    f.root.batch_execute("DELETE FROM moss_queue.schedules WHERE queue='chat.heartbeat-sweep'; UPDATE app.users SET is_bootstrap_owner=false WHERE is_bootstrap_owner").await.unwrap();
    f.root
        .batch_execute("SELECT pg_advisory_unlock(246249)")
        .await
        .unwrap();
}

async fn saved_counts(root: &Client, id: Uuid) -> (Option<i32>, Option<i32>) {
    let r = root
        .query_one(
            "SELECT input_tokens, output_tokens FROM app.heartbeat_occurrences WHERE id=$1",
            &[&id],
        )
        .await
        .unwrap();
    (r.get(0), r.get(1))
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_check_in_saves_the_counts_the_model_reported_and_null_when_it_reported_none() {
    let f = fixture().await;
    let (a, b) = (user(&f.root).await, user(&f.root).await);
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(a, read_of("Pay the rent", "task-a"));
    f.reader
        .by_owner
        .lock()
        .unwrap()
        .insert(b, read_of("Water the plants", "task-b"));

    *f.model.usage.lock().unwrap() = Some(ModelUsage {
        input_tokens: Some(321),
        output_tokens: Some(45),
    });
    let (_, with) = beat(&f, a).await;
    assert_eq!(occurrence(&f.root, with).await.0, "message");
    assert_eq!(saved_counts(&f.root, with).await, (Some(321), Some(45)));

    // Control: an answer with no counts saves null.
    *f.model.usage.lock().unwrap() = None;
    let (_, without) = beat(&f, b).await;
    assert_eq!(occurrence(&f.root, without).await.0, "message");
    assert_eq!(saved_counts(&f.root, without).await, (None, None));
    clear_queue(&f.root).await;
}
