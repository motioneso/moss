//! Database proofs for `chat.scheduled-read` and `chat.scheduled-read-bookkeeping`. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use moss_host_jobs::model_jobs::{Ability, Embedded, ModelPort};
use moss_host_jobs::scheduled_read::{Recovery, SCHEDULED_READ, SCHEDULED_READ_BOOKKEEPING};
use moss_host_jobs::scheduled_report as report;
use moss_host_jobs::source_read::{ReadFailure, SourceReader};
use moss_host_jobs::{queue_specs, HostJobs};
use moss_platform_contracts::Error;
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

/// What one read of the task answers with.
#[derive(Clone, Debug)]
enum Reply {
    Task(&'static str, &'static str),
    Refused,
    Fail(bool),
}

/// Answers each owner's reads from a script. The last step repeats. A blocked owner never gets an answer.
struct Reader {
    script: Mutex<HashMap<Uuid, VecDeque<Reply>>>,
    blocked: Mutex<HashSet<Uuid>>,
    calls: Mutex<Vec<(Uuid, String)>>,
    /// The owner's first read waits until the flag is set.
    hold: Mutex<Option<(Uuid, Arc<AtomicBool>)>>,
}

#[async_trait]
impl SourceReader for Reader {
    async fn read(&self, actor: Uuid, tool: &str, input: Value) -> Result<Value, ()> {
        self.read_classified(actor, tool, input)
            .await
            .map_err(|_| ())
    }

    async fn read_classified(
        &self,
        actor: Uuid,
        tool: &str,
        input: Value,
    ) -> Result<Value, ReadFailure> {
        self.calls.lock().unwrap().push((actor, tool.to_owned()));
        let held = {
            let mut hold = self.hold.lock().unwrap();
            if hold.as_ref().is_some_and(|(owner, _)| *owner == actor) {
                hold.take().map(|(_, flag)| flag)
            } else {
                None
            }
        };
        if let Some(flag) = held {
            while !flag.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }
        if self.blocked.lock().unwrap().contains(&actor) {
            std::future::pending::<()>().await;
        }
        let reply = {
            let mut all = self.script.lock().unwrap();
            let steps = all
                .get_mut(&actor)
                .ok_or(ReadFailure::Failed { retryable: false })?;
            if steps.len() > 1 {
                steps.pop_front().unwrap()
            } else {
                steps
                    .front()
                    .cloned()
                    .ok_or(ReadFailure::Failed { retryable: false })?
            }
        };
        match reply {
            Reply::Task(title, status) => {
                Ok(json!({"task": {"id": input["taskId"], "title": title, "status": status}}))
            }
            Reply::Refused => Err(ReadFailure::Refused),
            Reply::Fail(retryable) => Err(ReadFailure::Failed { retryable }),
        }
    }
}

/// Writes the one-line report the prompt asks for, or fails or is absent when told to.
struct Model {
    up: Mutex<bool>,
    present: Mutex<bool>,
    calls: Mutex<usize>,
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
        let source = prompt
            .lines()
            .find_map(|l| l.strip_prefix("Source: "))
            .unwrap();
        let task: Value = serde_json::from_str(source).unwrap();
        Ok(json!({"taskId": task["id"], "status": task["status"], "summary": format!("{} is {}.", task["title"].as_str().unwrap(), task["status"].as_str().unwrap())}).to_string())
    }
    async fn json_model(&self, _: Uuid) -> Option<String> {
        (*self.present.lock().unwrap()).then(|| "fixture".to_owned())
    }
    async fn embed_document(&self, _: Uuid, _: &str) -> Result<Embedded, Error> {
        Err(Error::Unavailable)
    }
}

struct Fixture {
    root: Client,
    jobs: Arc<HostJobs>,
    reader: Arc<Reader>,
    model: Arc<Model>,
    owners: Mutex<Vec<Uuid>>,
}

async fn fixture() -> Fixture {
    build(&env("JS48_WORKER_URL"), RuntimeRole::Worker, false).await
}

async fn build(db_url: &str, role: RuntimeRole, unscoped: bool) -> Fixture {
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
    let queue = Arc::new(
        Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
            .await
            .unwrap(),
    );
    let db = if unscoped {
        Database::unconnected(db_url, role)
    } else {
        Database::connect(db_url, 8, role).await.unwrap()
    };
    let reader = Arc::new(Reader {
        script: Mutex::new(HashMap::new()),
        blocked: Mutex::new(HashSet::new()),
        calls: Mutex::new(Vec::new()),
        hold: Mutex::new(None),
    });
    let model = Arc::new(Model {
        up: Mutex::new(true),
        present: Mutex::new(true),
        calls: Mutex::new(0),
    });
    let jobs = Arc::new(HostJobs {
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
    });
    Fixture {
        root,
        jobs,
        reader,
        model,
        owners: Mutex::new(Vec::new()),
    }
}

impl Fixture {
    async fn user(&self) -> Uuid {
        let id = Uuid::new_v4();
        self.root
            .execute(
                "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Read Owner')",
                &[&id, &format!("{id}@example.test")],
            )
            .await
            .unwrap();
        self.owners.lock().unwrap().push(id);
        id
    }

    fn script(&self, owner: Uuid, steps: Vec<Reply>) {
        self.reader
            .script
            .lock()
            .unwrap()
            .insert(owner, steps.into());
    }

    /// Removes this test's queued jobs, and any delayed job left by earlier files, so later files start from an empty queue.
    async fn clear(&self) {
        let owners = self.owners.lock().unwrap().clone();
        self.root
            .execute(
                "DELETE FROM moss_queue.jobs WHERE actor_user_id = ANY($1)",
                &[&owners],
            )
            .await
            .unwrap();
        // Earlier test files leave delayed jobs that fall due while this file runs and would crowd the next file's worker.
        self.root
            .execute("DELETE FROM moss_queue.jobs WHERE state = 'pending'", &[])
            .await
            .unwrap();
    }

    async fn queued(&self, owner: Uuid, queue: &str) -> i64 {
        self.root
            .query_one(
                "SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2",
                &[&owner, &queue],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn bodies(&self, owner: Uuid) -> Vec<(String, Value)> {
        self.root
            .query("SELECT body, model_metadata FROM app.chat_messages WHERE owner_user_id=$1 AND role='assistant' ORDER BY created_at", &[&owner])
            .await
            .unwrap()
            .iter()
            .map(|r| (r.get(0), r.get(1)))
            .collect()
    }
}

#[derive(Clone, Copy, Default)]
struct Plan {
    repeating: bool,
    expiring: bool,
    side_thread: bool,
    streak: i32,
    key: Option<&'static str>,
}

struct Planted {
    reminder: Uuid,
    reserved: Uuid,
}

/// Plants a due scheduled read. Callers wait for `settle` so the one-second delay has passed.
async fn plant(f: &Fixture, owner: Uuid, plan: Plan) -> Planted {
    let main = !plan.side_thread;
    let existing = if main {
        f.root
            .query_opt(
                "SELECT id FROM app.chat_threads WHERE owner_user_id=$1 AND is_main",
                &[&owner],
            )
            .await
            .unwrap()
    } else {
        None
    };
    let thread = match existing {
        Some(row) => row.get(0),
        None => {
            let id = Uuid::new_v4();
            f.root.execute("INSERT INTO app.chat_threads(id,owner_user_id,title,is_main) VALUES($1,$2,'Chat',$3)", &[&id, &owner, &main]).await.unwrap();
            id
        }
    };
    let source = Uuid::new_v4();
    f.root
        .execute("INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,model_metadata) VALUES($1,$2,$3,'user','stored','read my task',$4)", &[&source, &thread, &owner, &json!({})])
        .await
        .unwrap();
    let (reminder, reserved, item) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (kind, seconds): (Option<&str>, Option<i32>) = if plan.repeating {
        (Some("interval"), Some(60))
    } else {
        (None, None)
    };
    f.root
        .execute(
            "INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,delay_seconds,due_at,timing,repeat_kind,repeat_seconds,deadline_at)
             VALUES($1,$2,$3,$4,$5,'Check the task',1,now(),'relative',$6,$7,CASE WHEN $8 THEN now() + interval '1 second' ELSE NULL END)",
            &[&reminder, &owner, &thread, &source, &reserved, &kind, &seconds, &plan.expiring],
        )
        .await
        .unwrap();
    f.root
        .execute(
            "INSERT INTO app.chat_scheduled_reads(reminder_id,owner_user_id,operation,item_id,observation_key,failure_streak) VALUES($1,$2,'tasks.get',$3,$4,$5)",
            &[&reminder, &owner, &item, &plan.key.map(str::to_owned), &plan.streak],
        )
        .await
        .unwrap();
    Planted { reminder, reserved }
}

async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(1300)).await;
}

fn read_params(p: &Planted, version: i32, key: Option<Uuid>) -> Value {
    json!({"resourceId": p.reminder, "version": version, "idempotencyKey": key})
}

/// state, count, outcome, failure streak, observation key
async fn attempt_row(
    f: &Fixture,
    p: &Planted,
) -> (String, i32, Option<String>, i32, Option<String>) {
    let r = f
        .root
        .query_one("SELECT attempt_state, attempt_count, outcome, failure_streak, observation_key FROM app.chat_scheduled_reads WHERE reminder_id=$1", &[&p.reminder])
        .await
        .unwrap();
    (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4))
}

async fn reminder_state(f: &Fixture, p: &Planted) -> (String, i32) {
    let r = f
        .root
        .query_one(
            "SELECT state, version FROM app.chat_reminders WHERE id=$1",
            &[&p.reminder],
        )
        .await
        .unwrap();
    (r.get(0), r.get(1))
}

/// The wake the watchdog job carries for the row's current token and generation.
async fn wake_params(f: &Fixture, p: &Planted) -> Value {
    let r = f.root.query_one("SELECT watchdog_token, watchdog_generation FROM app.chat_scheduled_reads WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    let (token, generation): (Option<Uuid>, i32) = (r.get(0), r.get(1));
    json!({"resourceId": p.reminder, "version": 1, "idempotencyKey": p.reserved, "operationId": token, "step": generation})
}

async fn wait_running(f: &Fixture, p: &Planted) {
    for _ in 0..100 {
        if attempt_row(f, p).await.0 == "running" {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the read never started");
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_one_time_read_posts_one_report() {
    let f = fixture().await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Pay the rent", "todo")]);
    f.script(b, vec![Reply::Task("SECOND-ACCOUNT-ONLY", "done")]);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;

    // Control: another account cannot run, recover or wake the first account's read.
    assert_eq!(
        f.jobs
            .scheduled_read(b, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "inactive"
    );
    assert_eq!(
        f.jobs
            .recover_occurrence(b, p.reminder, p.reserved)
            .await
            .unwrap(),
        Recovery::Inactive
    );
    assert_eq!(
        f.jobs
            .scheduled_read_bookkeeping(b, &wake_params(&f, &p).await)
            .await
            .unwrap(),
        Recovery::Inactive
    );
    assert_eq!(attempt_row(&f, &p).await.0, "ready");
    assert!(f.bodies(a).await.is_empty() && f.bodies(b).await.is_empty());
    assert!(f
        .reader
        .calls
        .lock()
        .unwrap()
        .iter()
        .all(|(who, _)| *who != b));

    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "success"
    );
    let sent = f.bodies(a).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].0,
        "Pay the rent is todo.\n\n[Source: Tasks](/tasks)"
    );
    assert_eq!(sent[0].1["scheduledReadSource"], "tasks");
    assert_eq!(sent[0].1["origin"]["reminderId"], p.reminder.to_string());
    assert!(!sent[0].0.contains("SECOND-ACCOUNT-ONLY"));
    assert_eq!(
        attempt_row(&f, &p).await,
        ("terminal".into(), 1, Some("success".into()), 0, None)
    );
    assert_eq!(reminder_state(&f, &p).await.0, "delivered");
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 1);

    // A repeated run is a no-op.
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "inactive"
    );
    assert_eq!(f.bodies(a).await.len(), 1);
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 1);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_lease_left_to_expire_is_recovered_once() {
    let f = fixture().await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Water plants", "todo")]);
    f.reader.blocked.lock().unwrap().insert(a);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;

    // The run starts and then dies holding its lease.
    let jobs = f.jobs.clone();
    let params = read_params(&p, 1, None);
    let run = tokio::spawn(async move { jobs.scheduled_read(a, &params).await });
    wait_running(&f, &p).await;
    run.abort();
    f.reader.blocked.lock().unwrap().clear();
    let (state, count, ..) = attempt_row(&f, &p).await;
    assert_eq!((state.as_str(), count), ("running", 1));
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 0);

    // A live lease keeps the watchdog waiting and re-queues it with a new generation.
    let early = wake_params(&f, &p).await;
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(a, &early).await.unwrap(),
        Recovery::Waiting
    );
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(a, &early).await.unwrap(),
        Recovery::Stale,
        "an old wake must do nothing"
    );
    assert_eq!(attempt_row(&f, &p).await.0, "running");

    // The lease runs out. Another account's wake does nothing. The right wake dispatches one recovery.
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_lease_until = now() - interval '1 second' WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    let wake = wake_params(&f, &p).await;
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(b, &wake).await.unwrap(),
        Recovery::Inactive
    );
    assert_eq!(attempt_row(&f, &p).await.0, "running");
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(a, &wake).await.unwrap(),
        Recovery::RecoveryDispatched
    );
    assert_eq!(attempt_row(&f, &p).await.0, "retry_pending");
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 1);
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(a, &wake).await.unwrap(),
        Recovery::Stale,
        "a second wake must not dispatch again"
    );
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 1);

    // The recovery run finishes the occurrence with exactly one message.
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, Some(p.reserved)))
            .await
            .unwrap(),
        "success"
    );
    assert_eq!(f.bodies(a).await.len(), 1);
    assert_eq!(
        attempt_row(&f, &p).await,
        ("terminal".into(), 2, Some("success".into()), 0, None)
    );
    assert_eq!(
        f.jobs
            .scheduled_read_bookkeeping(a, &wake_params(&f, &p).await)
            .await
            .unwrap(),
        Recovery::Inactive
    );
    assert_eq!(f.bodies(a).await.len(), 1);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn an_exhausted_recovery_ends_with_an_interruption_message() {
    let f = fixture().await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Call the bank", "todo")]);
    f.reader.blocked.lock().unwrap().insert(a);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    let jobs = f.jobs.clone();
    let params = read_params(&p, 1, None);
    let run = tokio::spawn(async move { jobs.scheduled_read(a, &params).await });
    wait_running(&f, &p).await;
    run.abort();
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_lease_until = now() - interval '1 second' WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    assert_eq!(
        f.jobs
            .scheduled_read_bookkeeping(a, &wake_params(&f, &p).await)
            .await
            .unwrap(),
        Recovery::RecoveryDispatched
    );

    // While the recovery job is still alive nothing is posted.
    assert_eq!(
        f.jobs
            .recover_occurrence(a, p.reminder, p.reserved)
            .await
            .unwrap(),
        Recovery::AwaitingRecovery
    );
    assert!(f.bodies(a).await.is_empty());

    // Control: another account's failed job row does not count as this one's exhaustion.
    f.root
        .execute(
            "UPDATE moss_queue.jobs SET state='failed' WHERE actor_user_id=$1 AND queue=$2",
            &[&b, &SCHEDULED_READ],
        )
        .await
        .unwrap();
    assert_eq!(
        f.jobs
            .recover_occurrence(a, p.reminder, p.reserved)
            .await
            .unwrap(),
        Recovery::AwaitingRecovery
    );

    f.root
        .execute(
            "UPDATE moss_queue.jobs SET state='failed' WHERE actor_user_id=$1 AND queue=$2",
            &[&a, &SCHEDULED_READ],
        )
        .await
        .unwrap();
    assert_eq!(
        f.jobs
            .recover_occurrence(a, p.reminder, p.reserved)
            .await
            .unwrap(),
        Recovery::Failed
    );
    let sent = f.bodies(a).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].0,
        report::interruption_message(report::Interruption::Interrupted, None)
    );
    assert!(sent[0].1.get("scheduledReadSource").is_none());
    assert_eq!(attempt_row(&f, &p).await.2.as_deref(), Some("failed"));
    assert_eq!(attempt_row(&f, &p).await.0, "terminal");
    assert_eq!(reminder_state(&f, &p).await.0, "delivered");
    assert_eq!(
        f.jobs
            .recover_occurrence(a, p.reminder, p.reserved)
            .await
            .unwrap(),
        Recovery::Inactive
    );
    assert_eq!(f.bodies(a).await.len(), 1);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn report_failures_post_their_own_messages() {
    let f = fixture().await;

    // The model call fails.
    let a = f.user().await;
    f.script(a, vec![Reply::Task("Fix the gate", "todo")]);
    *f.model.up.lock().unwrap() = false;
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "failed"
    );
    assert_eq!(f.bodies(a).await[0].0, report::REPORT_FAILED);
    assert_eq!(attempt_row(&f, &p).await.2.as_deref(), Some("failed"));
    assert!(f.bodies(a).await[0].1.get("scheduledReadSource").is_none());
    *f.model.up.lock().unwrap() = true;

    // No model is configured.
    let c = f.user().await;
    f.script(c, vec![Reply::Task("Fix the gate", "todo")]);
    *f.model.present.lock().unwrap() = false;
    let q = plant(&f, c, Plan::default()).await;
    settle().await;
    let before = *f.model.calls.lock().unwrap();
    assert_eq!(
        f.jobs
            .scheduled_read(c, &read_params(&q, 1, None))
            .await
            .unwrap(),
        "failed"
    );
    assert_eq!(f.bodies(c).await[0].0, report::REPORT_UNAVAILABLE);
    assert_eq!(
        *f.model.calls.lock().unwrap(),
        before,
        "no model call without a model"
    );
    *f.model.present.lock().unwrap() = true;

    // The task changes between the two reads.
    let d = f.user().await;
    f.script(
        d,
        vec![
            Reply::Task("Old title", "todo"),
            Reply::Task("New title", "todo"),
        ],
    );
    let r = plant(&f, d, Plan::default()).await;
    settle().await;
    assert_eq!(
        f.jobs
            .scheduled_read(d, &read_params(&r, 1, None))
            .await
            .unwrap(),
        "failed"
    );
    assert_eq!(f.bodies(d).await[0].0, report::SOURCE_CHANGED);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_refused_read_is_reported_as_refused() {
    let f = fixture().await;
    let a = f.user().await;
    f.script(a, vec![Reply::Refused]);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "refused"
    );
    assert_eq!(f.bodies(a).await[0].0, report::READ_REFUSED);
    assert_eq!(attempt_row(&f, &p).await.2.as_deref(), Some("refused"));
    assert_eq!(*f.model.calls.lock().unwrap(), 0);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_temporary_read_failure_hands_over_to_the_recovery_run() {
    let f = fixture().await;
    let a = f.user().await;
    f.script(
        a,
        vec![Reply::Fail(true), Reply::Task("Back up laptop", "todo")],
    );
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    assert!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .is_err(),
        "the first attempt asks the queue to retry"
    );
    assert_eq!(attempt_row(&f, &p).await.0, "retry_pending");
    assert!(f.bodies(a).await.is_empty());
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 1);
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, Some(p.reserved)))
            .await
            .unwrap(),
        "success"
    );
    assert_eq!(f.bodies(a).await.len(), 1);
    assert_eq!(attempt_row(&f, &p).await.1, 2);

    // A lasting failure is reported at once and never retried.
    let c = f.user().await;
    f.script(c, vec![Reply::Fail(false)]);
    let q = plant(&f, c, Plan::default()).await;
    settle().await;
    assert_eq!(
        f.jobs
            .scheduled_read(c, &read_params(&q, 1, None))
            .await
            .unwrap(),
        "failed"
    );
    assert_eq!(f.bodies(c).await[0].0, report::READ_IMMEDIATE_FAILURE);
    assert_eq!(attempt_row(&f, &q).await.1, 1);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_repeating_read_is_quiet_until_something_changes() {
    let f = fixture().await;
    let a = f.user().await;
    f.script(a, vec![Reply::Task("Ship it", "todo")]);
    let task = report::Task {
        id: String::new(),
        title: "Ship it".into(),
        status: "todo".into(),
    };
    let unchanged = plant(
        &f,
        a,
        Plan {
            repeating: true,
            ..Plan::default()
        },
    )
    .await;
    let baseline = plant(
        &f,
        a,
        Plan {
            repeating: true,
            ..Plan::default()
        },
    )
    .await;
    let changed = plant(
        &f,
        a,
        Plan {
            repeating: true,
            key: Some("0000000000000000000000000000000000000000000000000000000000000000"),
            ..Plan::default()
        },
    )
    .await;
    settle().await;
    let item: Uuid = f
        .root
        .query_one(
            "SELECT item_id FROM app.chat_scheduled_reads WHERE reminder_id=$1",
            &[&unchanged.reminder],
        )
        .await
        .unwrap()
        .get(0);
    let key = report::observation_key(&report::Task {
        id: item.to_string(),
        ..task
    });
    f.root
        .execute(
            "UPDATE app.chat_scheduled_reads SET observation_key=$2 WHERE reminder_id=$1",
            &[&unchanged.reminder, &key],
        )
        .await
        .unwrap();

    // The first look only records a baseline.
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&baseline, 1, None))
            .await
            .unwrap(),
        "quiet"
    );
    assert!(f.bodies(a).await.is_empty());
    assert_eq!(attempt_row(&f, &baseline).await.4.is_some(), true);
    assert_eq!(reminder_state(&f, &baseline).await, ("queued".into(), 2));
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 1);

    // An unchanged task stays quiet and still moves on to the next occurrence.
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&unchanged, 1, None))
            .await
            .unwrap(),
        "quiet"
    );
    assert!(f.bodies(a).await.is_empty());
    assert_eq!(attempt_row(&f, &unchanged).await.0, "ready");
    assert_eq!(reminder_state(&f, &unchanged).await, ("queued".into(), 2));
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 2);
    assert_eq!(
        *f.model.calls.lock().unwrap(),
        0,
        "a quiet run writes no report"
    );

    // A changed task posts a report, queues its notice and the next read.
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&changed, 1, None))
            .await
            .unwrap(),
        "success"
    );
    let sent = f.bodies(a).await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].0.starts_with("Ship it is todo."));
    assert_eq!(attempt_row(&f, &changed).await.0, "ready");
    assert_eq!(reminder_state(&f, &changed).await, ("queued".into(), 2));
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 1);
    assert_eq!(f.queued(a, SCHEDULED_READ).await, 3);

    // The next occurrence is a fresh message id, so the old run's wake is stale.
    assert_eq!(f.jobs.scheduled_read_bookkeeping(a, &json!({"resourceId": changed.reminder, "version": 1, "idempotencyKey": changed.reserved, "operationId": null, "step": 1})).await.unwrap(), Recovery::Inactive);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn repeating_failures_stay_quiet_until_the_third() {
    let f = fixture().await;
    let a = f.user().await;
    f.script(a, vec![Reply::Fail(false)]);
    let first = plant(
        &f,
        a,
        Plan {
            repeating: true,
            streak: 0,
            ..Plan::default()
        },
    )
    .await;
    let second = plant(
        &f,
        a,
        Plan {
            repeating: true,
            streak: 1,
            ..Plan::default()
        },
    )
    .await;
    let third = plant(
        &f,
        a,
        Plan {
            repeating: true,
            streak: 2,
            ..Plan::default()
        },
    )
    .await;
    settle().await;

    for (p, streak) in [(&first, 1), (&second, 2)] {
        assert_eq!(
            f.jobs
                .scheduled_read(a, &read_params(p, 1, None))
                .await
                .unwrap(),
            "failed"
        );
        assert_eq!(attempt_row(&f, p).await.3, streak);
        assert_eq!(reminder_state(&f, p).await, ("queued".into(), 2));
    }
    assert!(
        f.bodies(a).await.is_empty(),
        "the first two failures are quiet"
    );
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 0);

    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&third, 1, None))
            .await
            .unwrap(),
        "failed"
    );
    let sent = f.bodies(a).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, report::recurring_failure_message(false, true));
    assert_eq!(attempt_row(&f, &third).await.3, 3);
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 1);
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn an_expired_deadline_or_missing_destination_ends_the_read_without_a_message() {
    let f = fixture().await;
    let a = f.user().await;
    f.script(a, vec![Reply::Task("Late one", "todo")]);
    let expired = plant(
        &f,
        a,
        Plan {
            repeating: true,
            expiring: true,
            ..Plan::default()
        },
    )
    .await;
    let homeless = plant(
        &f,
        a,
        Plan {
            side_thread: true,
            ..Plan::default()
        },
    )
    .await;
    settle().await;

    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&expired, 1, None))
            .await
            .unwrap(),
        "inactive"
    );
    assert_eq!(reminder_state(&f, &expired).await.0, "expired");
    let outcome: String = f
        .root
        .query_one(
            "SELECT outcome FROM app.chat_reminder_runs WHERE reminder_id=$1",
            &[&expired.reminder],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(outcome, "expired");

    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&homeless, 1, None))
            .await
            .unwrap(),
        "inactive"
    );
    assert_eq!(reminder_state(&f, &homeless).await.0, "failed");
    assert!(f.bodies(a).await.is_empty());
    assert!(
        f.reader.calls.lock().unwrap().is_empty(),
        "nothing was read for either"
    );
    f.clear().await;
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_lost_follow_up_is_queued_again_by_the_next_wake() {
    let f = fixture().await;
    let a = f.user().await;
    f.script(a, vec![Reply::Task("Renew passport", "todo")]);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "success"
    );
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 1);

    // The post-commit queueing was lost.
    f.root
        .execute(
            "DELETE FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='chat.notify-reminder'",
            &[&a],
        )
        .await
        .unwrap();
    let wake = json!({"resourceId": p.reminder, "version": 1, "idempotencyKey": p.reserved, "operationId": null, "step": 1});
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(a, &wake).await.unwrap(),
        Recovery::Inactive
    );
    assert_eq!(f.queued(a, "chat.notify-reminder").await, 1);
    assert_eq!(
        f.jobs.scheduled_read_bookkeeping(a, &wake).await.unwrap(),
        Recovery::Inactive
    );
    assert_eq!(
        f.queued(a, "chat.notify-reminder").await,
        1,
        "queued again once, not per wake"
    );
    assert_eq!(f.bodies(a).await.len(), 1);
    let _ = SCHEDULED_READ_BOOKKEEPING;
    f.clear().await;
}

/// Row security already hides other accounts' rows. This runs on a connection that skips it, so only the code's own owner checks stand in the way.
/// Every call runs before any assertion, and the owner's own run on the same connection must still succeed.
#[tokio::test]
#[ignore = "needs the gate's database"]
async fn the_owner_checks_hold_without_row_security() {
    let f = build(&env("JS48_BOOTSTRAP_URL"), RuntimeRole::Worker, true).await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Private task", "todo")]);
    f.script(b, vec![Reply::Task("Other task", "todo")]);
    f.reader.blocked.lock().unwrap().insert(a);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;

    // The wrong account tries the first read and the recovery on a ready occurrence.
    let wrong_read = f.jobs.scheduled_read(b, &read_params(&p, 1, None)).await;
    let wrong_recover = f.jobs.recover_occurrence(b, p.reminder, p.reserved).await;
    let ready = attempt_row(&f, &p).await.0;

    // The owner's run dies holding its lease. The wrong account wakes the watchdog.
    let jobs = f.jobs.clone();
    let params = read_params(&p, 1, None);
    let run = tokio::spawn(async move { jobs.scheduled_read(a, &params).await });
    wait_running(&f, &p).await;
    run.abort();
    f.reader.blocked.lock().unwrap().clear();
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_lease_until = now() - interval '1 second' WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    let wake = wake_params(&f, &p).await;
    let wrong_wake = f.jobs.scheduled_read_bookkeeping(b, &wake).await;
    let wrong_recover_running = f.jobs.recover_occurrence(b, p.reminder, p.reserved).await;
    let running = attempt_row(&f, &p).await.0;
    let wrong_reads = f
        .reader
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.0 == b)
        .count();
    let wrong_bodies = f.bodies(b).await.len();

    // The owner's own wake and read on this connection still work.
    let own_wake = f.jobs.scheduled_read_bookkeeping(a, &wake).await;
    let own_read = f
        .jobs
        .scheduled_read(a, &read_params(&p, 1, Some(p.reserved)))
        .await;
    let own_bodies = f.bodies(a).await.len();
    f.clear().await;

    assert_eq!(
        wrong_read.as_deref().ok(),
        Some("inactive"),
        "wrong account read: {wrong_read:?}"
    );
    assert_eq!(
        wrong_recover.as_ref().ok(),
        Some(&Recovery::Inactive),
        "wrong account recover: {wrong_recover:?}"
    );
    assert_eq!(ready, "ready");
    assert_eq!(
        wrong_wake.as_ref().ok(),
        Some(&Recovery::Inactive),
        "wrong account wake: {wrong_wake:?}"
    );
    assert_eq!(
        wrong_recover_running.as_ref().ok(),
        Some(&Recovery::Inactive),
        "wrong account recover on a running read: {wrong_recover_running:?}"
    );
    assert_eq!(running, "running");
    assert_eq!(
        (wrong_reads, wrong_bodies),
        (0, 0),
        "nothing was read or posted for the wrong account"
    );
    assert_eq!(
        own_wake.as_ref().ok(),
        Some(&Recovery::RecoveryDispatched),
        "owner wake: {own_wake:?}"
    );
    assert_eq!(
        own_read.as_deref().ok(),
        Some("success"),
        "owner read: {own_read:?}"
    );
    assert_eq!(own_bodies, 1);
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_late_first_run_cannot_post_after_the_recovery_run() {
    let f = build(&env("JS48_BOOTSTRAP_URL"), RuntimeRole::Worker, true).await;
    let a = f.user().await;
    f.script(a, vec![Reply::Task("Renew the passport", "todo")]);
    let release = Arc::new(AtomicBool::new(false));
    *f.reader.hold.lock().unwrap() = Some((a, release.clone()));
    let p = plant(&f, a, Plan::default()).await;
    settle().await;

    // The first run stalls inside its read while its lease runs out.
    let jobs = f.jobs.clone();
    let params = read_params(&p, 1, None);
    let first = tokio::spawn(async move { jobs.scheduled_read(a, &params).await });
    wait_running(&f, &p).await;
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_lease_until = now() - interval '1 second' WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    let dispatched = f
        .jobs
        .scheduled_read_bookkeeping(a, &wake_params(&f, &p).await)
        .await;
    let recovery = f
        .jobs
        .scheduled_read(a, &read_params(&p, 1, Some(p.reserved)))
        .await;
    let after_recovery = f.bodies(a).await.len();
    let recovered_body = f.bodies(a).await;

    // The stalled run wakes up and tries to save its own result.
    release.store(true, Ordering::SeqCst);
    let late = first.await.unwrap();
    let bodies = f.bodies(a).await.len();
    let final_body = f.bodies(a).await;
    let model_calls = *f.model.calls.lock().unwrap();
    let notices = f.queued(a, "chat.notify-reminder").await;
    let row = attempt_row(&f, &p).await;
    f.clear().await;

    assert_eq!(
        dispatched.as_ref().ok(),
        Some(&Recovery::RecoveryDispatched),
        "{dispatched:?}"
    );
    assert_eq!(recovery.as_deref().ok(), Some("success"), "{recovery:?}");
    assert_eq!(after_recovery, 1);
    assert_ne!(
        late.as_deref().ok(),
        Some("success"),
        "the late run must not report success: {late:?}"
    );
    assert_eq!(bodies, 1, "the late run must not post a second message");
    assert_eq!(
        final_body, recovered_body,
        "the late run must not replace the recovery's report"
    );
    assert_eq!(
        model_calls, 1,
        "the late run must stop before generating another report"
    );
    assert_eq!(notices, 1);
    assert_eq!(
        (row.0.as_str(), row.1, row.2.as_deref()),
        ("terminal", 2, Some("success"))
    );
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn renewing_the_lease_keeps_the_read_alive_and_a_stale_token_cannot() {
    let f = fixture().await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Book the dentist", "todo")]);
    let release = Arc::new(AtomicBool::new(false));
    *f.reader.hold.lock().unwrap() = Some((a, release.clone()));
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    let jobs = f.jobs.clone();
    let params = read_params(&p, 1, None);
    let run = tokio::spawn(async move { jobs.scheduled_read(a, &params).await });
    wait_running(&f, &p).await;
    let token: Uuid = f
        .root
        .query_one(
            "SELECT attempt_token FROM app.chat_scheduled_reads WHERE reminder_id=$1",
            &[&p.reminder],
        )
        .await
        .unwrap()
        .get(0);
    let attempt = moss_host_jobs::scheduled_read::Attempt {
        message: p.reserved,
        token,
        ordinal: 1,
        version: 1,
    };

    // A lease about to run out is pushed out by a renewal.
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_lease_until = now() + interval '2 seconds' WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    let renewed = f.jobs.renew_attempt(a, p.reminder, &attempt).await;
    let left: f64 = f.root.query_one("SELECT extract(epoch FROM attempt_lease_until - now())::float8 FROM app.chat_scheduled_reads WHERE reminder_id=$1", &[&p.reminder]).await.unwrap().get(0);
    let stale = moss_host_jobs::scheduled_read::Attempt {
        token: Uuid::new_v4(),
        ..attempt
    };
    let stale_renewal = f.jobs.renew_attempt(a, p.reminder, &stale).await;
    let other_account = f.jobs.renew_attempt(b, p.reminder, &attempt).await;
    let waiting = f
        .jobs
        .scheduled_read_bookkeeping(a, &wake_params(&f, &p).await)
        .await;

    // An expired lease cannot be renewed.
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_lease_until = now() - interval '1 second' WHERE reminder_id=$1", &[&p.reminder]).await.unwrap();
    let expired = f.jobs.renew_attempt(a, p.reminder, &attempt).await;
    release.store(true, Ordering::SeqCst);
    let _ = run.await;
    f.clear().await;

    assert_eq!(renewed.as_ref().ok(), Some(&true), "{renewed:?}");
    assert!(
        left > 60.0,
        "the lease should be pushed out to about 90 seconds, got {left}"
    );
    assert_eq!(
        stale_renewal.as_ref().ok(),
        Some(&false),
        "{stale_renewal:?}"
    );
    assert_eq!(
        other_account.as_ref().ok(),
        Some(&false),
        "{other_account:?}"
    );
    assert_eq!(
        waiting.as_ref().ok(),
        Some(&Recovery::Waiting),
        "a live lease keeps the watchdog waiting: {waiting:?}"
    );
    assert_eq!(expired.as_ref().ok(), Some(&false), "{expired:?}");
}

#[path = "scheduled_read/recovery_accounts.rs"]
mod recovery_accounts;
