//! Ignored proofs from docs/architecture/state-machines.md. Each one fails while its bug exists.
//! Run through scripts/run-gate.sh with `test:rust-state-machines`.
#[path = "support/registry.rs"]
mod registry;
mod support;
use moss_module_host::{
    application::{Application, Configuration},
    registry::Source,
};
use safety_core::secret::{Secret, SecretCipher};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

struct Model;
impl moss_module_host::ai::Intelligence for Model {
    fn generate(
        &self,
        _: &moss_module_host::runtime::CallScope,
        _: &moss_module_host::runtime::Request,
    ) -> anyhow::Result<Value> {
        let answer = json!({"outcome":"estimated","missingDetails":null,"clarificationQuestion":null,
            "items":[{"label":"toast","portionNote":"1","caloriesKcal":100,"proteinG":3,
                "carbohydratesG":20,"fatG":1,"fiberG":2,"sugarG":1,"sodiumMg":150}]});
        Ok(json!({"text": answer.to_string()}))
    }
    fn embed(
        &self,
        _: &moss_module_host::runtime::CallScope,
        _: &moss_module_host::runtime::Request,
    ) -> anyhow::Result<Value> {
        anyhow::bail!("Unused")
    }
}

struct World {
    f: support::Fixture,
    app: Application,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

impl World {
    fn new() -> Self {
        let f = support::Fixture::new();
        f.rt.block_on(async {
            let ready: bool = f
                .root
                .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
                .await
                .unwrap()
                .get(0);
            if !ready {
                for migration in [
                    moss_platform_jobs::MIGRATION,
                    moss_module_host::jobs::MIGRATION,
                ] {
                    f.root.batch_execute(migration).await.unwrap();
                }
            }
            f.root
                .execute("DELETE FROM moss_modules.catalog", &[])
                .await
                .unwrap();
        });
        let (dir, reg) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let wasm = std::fs::read(std::env::var("MEALS_COMPONENT_WASM").unwrap()).unwrap();
        let bytes = moss_meals_host::package::pack(&root, &wasm).unwrap();
        let (key, publisher, artifact) = registry::publish(reg.path(), &bytes);
        let app = Application::open_extended_with(
            dir.path(),
            f.db.clone(),
            f.access(f.a),
            Configuration {
                migrations: Secret::new(std::env::var("JS48_BOOTSTRAP_URL").unwrap()),
                producer: Secret::new(std::env::var("JS48_APP_URL").unwrap()),
                cipher: Arc::new(SecretCipher::connectors(&Default::default()).unwrap()),
                intelligence: Arc::new(Model),
                version: "0.1.0".parse().unwrap(),
                browser_dir: None,
                compiled_cache: None,
                fuel_ceiling: Some(250_000_000),
            },
            Ok,
        )
        .unwrap();
        let access = f.access(f.a);
        let source = app
            .installer
            .refresh(
                &access,
                Source::Folder(reg.path().into()),
                &key,
                &publisher,
                "meals-test-registry",
            )
            .unwrap();
        app.installer
            .install(&access, &source, &artifact, true)
            .unwrap();
        Self {
            f,
            app,
            _dirs: (dir, reg),
        }
    }

    fn tool(&self, tool: &str, parameters: Value) -> Value {
        let access = self.f.access(self.f.a);
        self.app
            .services
            .approve_tool(&access, "meals", tool, &parameters)
            .unwrap();
        let reply = self
            .app
            .dispatch_extended(
                access,
                "POST",
                "/api/m/meals/meals/tools/run",
                &json!({"tool":tool,"parameters":parameters}).to_string(),
            )
            .unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["status"], 200, "{reply}");
        reply["body"]["data"].clone()
    }

    fn log_toast(&self) -> String {
        let reply = self.tool(
            "meals.log.add",
            json!({"description":"toast","idempotencyKey":uuid::Uuid::new_v4().to_string()}),
        );
        assert_eq!(reply["entry"]["estimateState"], "pending", "{reply}");
        reply["entry"]["entryId"].as_str().unwrap().to_owned()
    }

    fn run_jobs(&self) {
        let worker = Secret::new(std::env::var("JS48_WORKER_URL").unwrap());
        for _ in 0..4 {
            self.app.installer.run_job(&worker).unwrap();
        }
    }

    fn text(&self, sql: &str, id: &str) -> Option<String> {
        self.f
            .rt
            .block_on(self.f.root.query_opt(sql, &[&id]))
            .unwrap()
            .map(|row| row.get(0))
    }

    fn estimate_state(&self, entry: &str) -> String {
        self.text(
            "SELECT estimate_state::text FROM app.meals_log_entries WHERE entry_id::text=$1",
            entry,
        )
        .unwrap()
    }

    fn job_state(&self, entry: &str) -> Option<String> {
        self.text(
            "SELECT state FROM moss_queue.jobs WHERE payload->'params'->>'entry-id'=$1",
            entry,
        )
    }
}

#[test]
#[ignore = "JS-780: F-01-1 a job can start before the call that queued it has saved its rows"]
fn a_meal_gets_its_estimate_when_the_worker_starts_before_the_save_ends() {
    let w = World::new();
    // The save stays open long enough for a debug build of the worker to run the job.
    w.f.rt
        .block_on(w.f.root.batch_execute(
            "CREATE OR REPLACE FUNCTION app.js780_slow_commit() RETURNS trigger LANGUAGE plpgsql
               AS $$BEGIN PERFORM pg_sleep(12); RETURN NULL; END$$;
             DROP TRIGGER IF EXISTS js780_slow_commit ON app.meals_log_entries;
             CREATE CONSTRAINT TRIGGER js780_slow_commit AFTER INSERT ON app.meals_log_entries
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION app.js780_slow_commit()",
        ))
        .unwrap();
    let worker = Secret::new(std::env::var("JS48_WORKER_URL").unwrap());
    let done = std::sync::atomic::AtomicBool::new(false);
    let entry = std::thread::scope(|threads| {
        threads.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                w.app.installer.run_job(&worker).unwrap();
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let entry = w.log_toast();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        entry
    });
    w.f.rt
        .block_on(
            w.f.root
                .batch_execute("DROP TRIGGER js780_slow_commit ON app.meals_log_entries"),
        )
        .unwrap();
    w.run_jobs();
    assert_eq!(w.job_state(&entry).as_deref(), Some("completed"));
    assert_eq!(
        w.estimate_state(&entry),
        "estimated",
        "The job finished, so the meal must have its estimate"
    );
}

#[test]
#[ignore = "JS-780: F-16-1 Retry on a waiting meal reuses the key of the job that already ended"]
fn retry_on_a_waiting_meal_queues_a_job_when_the_first_one_ended() {
    let w = World::new();
    let entry = w.log_toast();
    let changed =
        w.f.rt
            .block_on(w.f.root.execute(
                "UPDATE moss_queue.jobs SET state='failed',failure_code='lease-expired'
             WHERE payload->'params'->>'entry-id'=$1",
                &[&entry],
            ))
            .unwrap();
    assert_eq!(changed, 1);
    w.tool("meals.log.reestimate", json!({"entryId":entry}));
    w.run_jobs();
    assert_eq!(
        w.estimate_state(&entry),
        "estimated",
        "Retry must queue a new job"
    );
}
