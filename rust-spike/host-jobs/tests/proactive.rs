//! Database proofs for the proactive scan. Run only through scripts/run-gate.sh.
use async_trait::async_trait;
use chrono::Utc;
use moss_host_jobs::proactive_scan::{
    enqueue_scan, scan, Hints, ProviderInput, ProviderOutput, Signal, SignalProvider,
    PROACTIVE_SCAN,
};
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

/// Remembers the zone the scan handed it.
struct Zone(Mutex<Option<String>>);

#[async_trait]
impl SignalProvider for Zone {
    async fn collect(&self, input: &ProviderInput) -> Result<ProviderOutput, String> {
        *self.0.lock().unwrap() = Some(input.time_zone.clone());
        Ok(ProviderOutput {
            signals: vec![],
            next_cursor: json!({}),
        })
    }
}

/// A source the test steers. `None` means the source is down.
struct Fake(Mutex<Option<Vec<Signal>>>);

#[async_trait]
impl SignalProvider for Fake {
    async fn collect(&self, _: &ProviderInput) -> Result<ProviderOutput, String> {
        match self.0.lock().unwrap().clone() {
            Some(signals) => Ok(ProviderOutput {
                signals,
                next_cursor: json!({ "seen": true }),
            }),
            None => Err("SourceUnavailable".into()),
        }
    }
}

fn urgent_task() -> Signal {
    Signal {
        stable_key: "task-1".into(),
        source_ref_hash: "abc123".into(),
        signal_type: "due_soon_high_priority".into(),
        title: "File the report".into(),
        summary: "Due in two hours".into(),
        occurred_at: None,
        target_at: None,
        expires_at: None,
        hints: Hints {
            due_at: Some((Utc::now() + chrono::Duration::hours(2)).to_rfc3339()),
            explicit_priority: Some(5),
            ..Hints::default()
        },
    }
}

struct Fixture {
    root: Client,
    jobs: HostJobs,
    queue: Arc<Queue>,
    producer: Queue,
    owner: Uuid,
    fake: Arc<Fake>,
}

async fn fixture(monitoring: bool, quiet: Value) -> Fixture {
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
    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Scan Owner')",
        &[&owner, &format!("{owner}@example.test")],
    )
    .await
    .unwrap();
    let source = json!({"enabled": monitoring, "dailyCardCap": 3});
    let pref = json!({"version": 1, "enabled": monitoring,
        "sources": {"tasks": source, "calendar": source, "email": source, "notes": source},
        "dailyCardCap": 8, "updatedAt": "2026-01-01T00:00:00.000Z"});
    root.execute(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'proactive.monitoring.v1',$2)",
        &[&owner, &pref],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'quiet-hours',$2)",
        &[&owner, &quiet],
    )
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
    let fake = Arc::new(Fake(Mutex::new(Some(vec![urgent_task()]))));
    let provider: Arc<dyn SignalProvider> = fake.clone();
    let jobs = HostJobs {
        db,
        ai_env: None,
        queue: Some(queue.clone()),
        export: None,
        model: None,
        release: None,
        proactive: [("tasks".to_owned(), provider)].into(),
        archive: None,
        voice: None,
        reads: None,
        digest: None,
    };
    Fixture {
        root,
        jobs,
        queue,
        producer,
        owner,
        fake,
    }
}

fn open_quiet() -> Value {
    json!({"enabled": false, "start": "22:00", "end": "08:00", "authority": "canonical"})
}

impl Fixture {
    async fn cards(&self) -> i64 {
        self.root
            .query_one(
                "SELECT count(*) FROM app.proactive_cards WHERE owner_user_id=$1",
                &[&self.owner],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn state(&self) -> String {
        self.root
            .query_one(
                "SELECT state FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 ORDER BY run_at DESC LIMIT 1",
                &[&self.owner, &PROACTIVE_SCAN],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn run(&self, key: &str) {
        enqueue_scan(&self.producer, self.owner, "tasks", "scheduled-check", key)
            .await
            .unwrap();
        for _ in 0..10 {
            self.queue.run_one(&self.jobs).await.unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_queued_scan_places_a_card_for_an_urgent_task() {
    let f = fixture(true, open_quiet()).await;
    f.run("a").await;
    assert_eq!(f.state().await, "completed");
    assert_eq!(f.cards().await, 1);
    let band: String = f
        .root
        .query_one(
            "SELECT priority_band FROM app.proactive_cards WHERE owner_user_id=$1",
            &[&f.owner],
        )
        .await
        .unwrap()
        .get(0);
    assert!(band == "critical" || band == "high", "band {band}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn quiet_hours_covering_the_run_hold_the_card_back() {
    let all_day =
        json!({"enabled": true, "start": "00:00", "end": "23:59", "authority": "canonical"});
    let f = fixture(true, all_day).await;
    f.run("a").await;
    let deferred: bool = f
        .root
        .query_one("SELECT bool_and(deferred_until IS NOT NULL) FROM app.proactive_cards WHERE owner_user_id=$1", &[&f.owner])
        .await
        .unwrap()
        .get(0);
    assert!(deferred, "a card found in quiet hours must wait");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_switched_off_source_scans_nothing() {
    let f = fixture(false, open_quiet()).await;
    let r = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "scheduled-check",
        f.fake.as_ref(),
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(r.skipped, Some("monitoring_disabled"));
    assert_eq!(f.cards().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_second_scan_inside_fifteen_minutes_waits_but_a_sync_does_not() {
    let f = fixture(true, open_quiet()).await;
    let now = Utc::now();
    scan(
        &f.jobs,
        f.owner,
        "tasks",
        "scheduled-check",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    let again = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "scheduled-check",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    assert_eq!(again.skipped, Some("cooldown"));
    let sync = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    assert_eq!(sync.skipped, None);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_failing_source_is_recorded_and_places_nothing() {
    let f = fixture(true, open_quiet()).await;
    *f.fake.0.lock().unwrap() = None;
    let r = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "scheduled-check",
        f.fake.as_ref(),
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(r.skipped, Some("provider_error"));
    let (count, class): (i32, Option<String>) = {
        let row = f
            .root
            .query_one(
                "SELECT failure_count, last_error_class FROM app.proactive_monitor_state WHERE owner_user_id=$1 AND source='tasks'",
                &[&f.owner],
            )
            .await
            .unwrap();
        (row.get(0), row.get(1))
    };
    assert_eq!((count, class.as_deref()), (1, Some("SourceUnavailable")));
    assert_eq!(f.cards().await, 0);
}

struct Missing;

#[async_trait]
impl SignalProvider for Missing {
    async fn collect(&self, _: &ProviderInput) -> Result<ProviderOutput, String> {
        Err("ModulesUnavailable".into())
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_missing_module_does_not_start_the_cooldown() {
    let f = fixture(true, open_quiet()).await;
    let now = Utc::now();
    let r = scan(&f.jobs, f.owner, "tasks", "manual-refresh", &Missing, now)
        .await
        .unwrap();
    assert_eq!(r.skipped, Some("provider_error"));
    let again = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "manual-refresh",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    assert_eq!(
        again.skipped, None,
        "the first scan after the module appears must run"
    );
    assert_eq!(f.cards().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_repeat_scan_updates_the_live_card_instead_of_adding_one() {
    let f = fixture(true, open_quiet()).await;
    let now = Utc::now();
    scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    assert_eq!(f.cards().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_recently_dismissed_card_is_not_placed_again() {
    let f = fixture(true, open_quiet()).await;
    let now = Utc::now();
    scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    assert_eq!(f.cards().await, 1, "the first scan must place the card");
    f.root
        .execute(
            "UPDATE app.proactive_cards SET status='dismissed', dismissed_at=now() WHERE owner_user_id=$1",
            &[&f.owner],
        )
        .await
        .unwrap();
    scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    let live: i64 = f
        .root
        .query_one(
            "SELECT count(*) FROM app.proactive_cards WHERE owner_user_id=$1 AND status<>'dismissed'",
            &[&f.owner],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(live, 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_source_nobody_registered_places_nothing_and_the_job_still_completes() {
    let f = fixture(true, open_quiet()).await;
    enqueue_scan(&f.producer, f.owner, "calendar", "scheduled-check", "cal")
        .await
        .unwrap();
    for _ in 0..10 {
        f.queue.run_one(&f.jobs).await.unwrap();
    }
    assert_eq!(f.state().await, "completed");
    assert_eq!(f.cards().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn the_queued_job_carries_no_card_text() {
    let f = fixture(true, open_quiet()).await;
    f.run("privacy").await;
    let payload: Value = f
        .root
        .query_one(
            "SELECT payload FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2",
            &[&f.owner, &PROACTIVE_SCAN],
        )
        .await
        .unwrap()
        .get(0);
    let text = payload.to_string();
    assert!(
        !text.contains("File the report") && !text.contains("Due in two hours"),
        "{text}"
    );
}

impl Fixture {
    async fn set_pref(&self, owner: Uuid, tasks_on: bool) {
        let source = json!({"enabled": tasks_on, "dailyCardCap": 3});
        let off = json!({"enabled": false, "dailyCardCap": 3});
        let pref = json!({"version": 1, "enabled": true,
            "sources": {"tasks": source, "calendar": off, "email": off, "notes": off},
            "dailyCardCap": 8, "updatedAt": "2026-01-01T00:00:00.000Z"});
        self.root
            .execute(
                "UPDATE app.preferences SET value_json=$2 WHERE owner_user_id=$1 AND key='proactive.monitoring.v1'",
                &[&owner, &pref],
            )
            .await
            .unwrap();
    }

    async fn cards_of(&self, owner: Uuid) -> i64 {
        self.root
            .query_one(
                "SELECT count(*) FROM app.proactive_cards WHERE owner_user_id=$1",
                &[&owner],
            )
            .await
            .unwrap()
            .get(0)
    }

    /// A second account with tasks switched on and quiet hours open.
    async fn second_owner(&self) -> Uuid {
        let other = Uuid::new_v4();
        self.root
            .execute(
                "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Other Owner')",
                &[&other, &format!("{other}@example.test")],
            )
            .await
            .unwrap();
        let on = json!({"enabled": true, "dailyCardCap": 3});
        let pref = json!({"version": 1, "enabled": true,
            "sources": {"tasks": on, "calendar": on, "email": on, "notes": on},
            "dailyCardCap": 8, "updatedAt": "2026-01-01T00:00:00.000Z"});
        for (key, value) in [
            ("proactive.monitoring.v1", pref),
            ("quiet-hours", open_quiet()),
        ] {
            self.root
                .execute(
                    "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,$2,$3)",
                    &[&other, &key, &value],
                )
                .await
                .unwrap();
        }
        other
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn one_source_off_places_no_cards_even_for_a_scan_already_queued() {
    let f = fixture(true, open_quiet()).await;
    // The scan is queued while the source is on, then the person switches it off.
    enqueue_scan(
        &f.producer,
        f.owner,
        "tasks",
        "manual-refresh",
        "queued-before-switch",
    )
    .await
    .unwrap();
    f.set_pref(f.owner, false).await;
    for _ in 0..10 {
        f.queue.run_one(&f.jobs).await.unwrap();
    }
    assert_eq!(
        f.cards().await,
        0,
        "a source switched off must not place cards"
    );
    let r = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(r.skipped, Some("source_disabled"));
    // Switching it back on brings the card back.
    f.set_pref(f.owner, true).await;
    scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(f.cards().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn one_persons_switch_never_touches_another_persons_cards() {
    let f = fixture(true, open_quiet()).await;
    let other = f.second_owner().await;
    f.set_pref(f.owner, false).await;
    let now = Utc::now();
    let off = scan(
        &f.jobs,
        f.owner,
        "tasks",
        "source-sync",
        f.fake.as_ref(),
        now,
    )
    .await
    .unwrap();
    assert_eq!(off.skipped, Some("source_disabled"));
    scan(&f.jobs, other, "tasks", "source-sync", f.fake.as_ref(), now)
        .await
        .unwrap();
    assert_eq!(f.cards_of(f.owner).await, 0);
    assert_eq!(
        f.cards_of(other).await,
        1,
        "the other account's source is still on"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_lower_case_zone_scans_in_that_zone_and_an_unknown_one_in_the_default() {
    let f = fixture(true, open_quiet()).await;
    let seen = Arc::new(Zone(Mutex::new(None)));
    let locale = |zone: &str| json!({"timezone": zone, "region": "en-US", "dateFormat": "24"});
    for (saved, expected) in [
        ("asia/tokyo", "asia/tokyo"),
        ("Asia/Tokyo", "Asia/Tokyo"),
        ("nowhere/land", "America/Los_Angeles"),
    ] {
        f.root
            .execute(
                "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'locale',$2)
                 ON CONFLICT(owner_user_id,key) DO UPDATE SET value_json=$2",
                &[&f.owner, &locale(saved)],
            )
            .await
            .unwrap();
        scan(
            &f.jobs,
            f.owner,
            "tasks",
            "source-sync",
            seen.as_ref(),
            Utc::now(),
        )
        .await
        .unwrap();
        assert_eq!(
            seen.0.lock().unwrap().as_deref(),
            Some(expected),
            "saved {saved}"
        );
    }
}
