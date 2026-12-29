//! Database proofs for module job durability across updates and transactional commits.
//! Run only through scripts/run-gate.sh.
mod common;
use access_context::AccessContext;
use moss_module_host::{
    ai::Intelligence,
    application::{Application, Configuration},
    jobs::{manifest_hash, module_key, specs},
    manifest::{Manifest, ParameterKind, Route},
    registry::{Artifact, Index, Source},
    runtime::{CallScope, Request},
};
use moss_module_sdk::query::Query;
use moss_platform_contracts::Actor;
use moss_platform_jobs::{Queue, Role};
use safety_core::{
    db::{Database, RuntimeRole},
    secret::{Secret, SecretCipher},
};
use serde_json::{json, Value};
use std::{fs, path::Path, sync::Arc};
use uuid::Uuid;

struct NoAi;
impl Intelligence for NoAi {
    fn generate(&self, _: &CallScope, _: &Request) -> anyhow::Result<Value> {
        anyhow::bail!("No AI")
    }
    fn embed(&self, _: &CallScope, _: &Request) -> anyhow::Result<Value> {
        anyhow::bail!("No AI")
    }
}

/// Publishes one version whose `tick` job saves a value and succeeds.
fn publish(keys: &common::Keys, folder: &Path, version: &str, serial: u64) -> (Artifact, Manifest) {
    let mut artifact = keys.write(folder, version, serial, vec![]);
    let mut manifest = common::manifest(version);
    manifest.jobs.insert("tick".into(), Default::default());
    manifest.capabilities.push(
        serde_json::from_value(json!({
            "port": "jobs", "operations": ["enqueue"], "resources": ["tick"],
        }))
        .unwrap(),
    );
    let set = r#"{"operation":"set","resource":"counter","parameters":{"worker":"ran"}}"#;
    let encoded: String = set.bytes().map(|b| format!("\\{b:02x}")).collect();
    let mut source = include_str!("../sample/module.wat").replace(
        "(data (i32.const 128) \"healthy\")",
        &format!("(data (i32.const 128) \"healthy\") (data (i32.const 1024) \"{encoded}\")"),
    );
    let start = source.find("      local.get $kind i32.load8_u").unwrap();
    let end = source[start..].find("      i32.const 32))").unwrap() + start;
    source.replace_range(
        start..end,
        &format!(
            r#"
      i32.const 32 i32.const 0 i32.store
      i32.const 36 i32.const 128 i32.store
      i32.const 40 i32.const 7 i32.store
      local.get $kind i32.load8_u i32.const 106 i32.eq if
        i32.const 1024 i32.const {} i32.const 32 call $kv
      end
"#,
            set.len()
        ),
    );
    let mut files = common::files(&manifest);
    files.insert("code/module.wasm".into(), wat::parse_str(source).unwrap());
    let bytes = moss_module_host::archive::pack(&files).unwrap();
    artifact.digest = moss_module_host::trust::digest(&bytes);
    artifact.size = bytes.len() as u64;
    artifact.capabilities = manifest.capabilities.clone();
    artifact.signature = common::Keys::sign(&keys.publisher, artifact.digest.as_bytes());
    fs::write(
        folder.join(format!("packages/{}.mosspkg", artifact.digest)),
        bytes,
    )
    .unwrap();
    let index = Index {
        publish_reviews: Default::default(),
        serial,
        expires: chrono::Utc::now() + chrono::Duration::days(1),
        signing_key: "online".into(),
        modules: vec![artifact.clone()],
        revoked: vec![],
    };
    let bytes = serde_json::to_vec(&index).unwrap();
    fs::write(folder.join("index.json"), &bytes).unwrap();
    fs::write(
        folder.join("index.json.sig"),
        common::Keys::sign(&keys.index, &bytes),
    )
    .unwrap();
    (artifact, manifest)
}

async fn ensure_schema(db: &tokio_postgres::Client) {
    let catalog_exists: bool = db
        .query_one(
            "SELECT to_regclass('moss_modules.catalog') IS NOT NULL",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    if !catalog_exists {
        for sql in [
            moss_module_host::postgres::MIGRATION,
            moss_module_host::migrations::MIGRATION,
        ] {
            db.batch_execute(sql).await.unwrap();
        }
    }
    let queue_exists: bool = db
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !queue_exists {
        for sql in [
            moss_platform_jobs::MIGRATION,
            moss_module_host::jobs::MIGRATION,
        ] {
            db.batch_execute(sql).await.unwrap();
        }
    }

    // The tests share one database, but each has its own module folder.
    db.batch_execute("DELETE FROM moss_queue.jobs; DELETE FROM moss_modules.catalog")
        .await
        .unwrap();
}

#[test]
#[ignore = "Only through scripts/run-gate.sh"]
fn a_job_cut_off_by_an_update_runs_on_the_new_version() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env = |name: &str| std::env::var(name).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let owner = AccessContext::new(Uuid::new_v4(), "state-machines");
    let (db, database) = rt.block_on(async {
        let (db, connection) =
            tokio_postgres::connect(&env("JS43_BOOTSTRAP_URL"), tokio_postgres::NoTls)
                .await
                .unwrap();
        tokio::spawn(async move { connection.await.unwrap() });
        ensure_schema(&db).await;
        db.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin)
             VALUES($1,$2,'Owner',true)",
            &[
                &owner.actor_user_id(),
                &format!("owner-{}@example.test", owner.actor_user_id()),
            ],
        )
        .await
        .unwrap();
        let database = Database::connect(&env("JS43_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        (db, database)
    });
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    let app = Application::open_extended(
        data.path(),
        database,
        owner.clone(),
        Configuration {
            migrations: Secret::new(env("JS43_BOOTSTRAP_URL")),
            producer: Secret::new(env("JS43_APP_URL")),
            cipher: Arc::new(SecretCipher::connectors(&Default::default()).unwrap()),
            intelligence: Arc::new(NoAi),
            version: "0.1.0".parse().unwrap(),
            compiled_cache: None,
            fuel_ceiling: None,
            browser_dir: None,
        },
    )
    .unwrap();
    let install = |artifact: &Artifact| {
        let root = common::Keys::public(&keys.root);
        let source = Source::Folder(registry.path().into());
        let index = app
            .installer
            .refresh(&owner, source, &root, &root, "sample-registry")
            .unwrap();
        app.installer
            .install(&owner, &index, artifact, true)
            .unwrap();
    };
    let (first, manifest) = publish(&keys, registry.path(), "1.0.0", 1);
    install(&first);

    let queues = specs(&manifest);
    let connect = |url: &str, role| {
        rt.block_on(Queue::connect(&env(url), role, queues.clone()))
            .unwrap()
    };
    let producer = connect("JS43_APP_URL", Role::Producer);
    let enqueue = || {
        let payload = json!({
            "actorUserId": owner.actor_user_id(), "moduleId": module_key(&manifest.id),
            "manifestHash": manifest_hash(&manifest), "jobKind": queues[0].name, "params": {},
        });
        let actor = Actor::from_authenticated_session(owner.actor_user_id(), Uuid::new_v4());
        rt.block_on(producer.enqueue(
            actor,
            &queues[0].name,
            payload,
            Uuid::new_v4(),
            chrono::Utc::now(),
        ))
        .unwrap()
        .unwrap()
    };
    let state = |id: &Uuid| -> String {
        rt.block_on(db.query_one("SELECT state FROM moss_queue.jobs WHERE id=$1", &[id]))
            .unwrap()
            .get(0)
    };

    // Moss stops for an update while the first job runs. The second job is still waiting.
    let cut_off = enqueue();
    let crashed = connect("JS43_WORKER_URL", Role::Worker);
    assert!(rt.block_on(crashed.claim()).unwrap().is_some());
    drop(crashed);
    let waiting = enqueue();
    assert_eq!(state(&cut_off), "running");
    let (second, _) = publish(&keys, registry.path(), "1.1.0", 2);
    install(&second);

    let worker = Secret::new(env("JS43_WORKER_URL"));
    for _ in 0..12 {
        // Skip the lease and the retry delays.
        rt.block_on(db.batch_execute(
            "UPDATE moss_queue.jobs SET lease_until=now()-interval '1 second' WHERE state='running';
             UPDATE moss_queue.jobs SET run_at=now()-interval '1 second' WHERE state='pending'",
        ))
        .unwrap();
        if let Err(error) = app.installer.run_job(&worker) {
            println!("worker pass: {error:#}");
        }
    }
    assert_eq!(
        state(&waiting),
        "completed",
        "control: the waiting job runs"
    );
    assert_eq!(
        state(&cut_off),
        "completed",
        "the interrupted job must run too"
    );
}

/// One route of the deferred-job module: the row it inserts, the job it queues and its answer.
struct Deferred {
    path: &'static str,
    status: u16,
    item: Uuid,
    key: Uuid,
}
impl Deferred {
    fn new(path: &'static str, status: u16) -> Self {
        Self {
            path,
            status,
            item: Uuid::new_v4(),
            key: Uuid::new_v4(),
        }
    }
}

/// How much longer the request body of each route is than the one before. See `deferred_component`.
const PAD: usize = 1000;

/// A module whose routes insert a row, call `jobs/enqueue-after-commit`, ignore what both calls
/// answer and return a fixed reply. The guest tells the routes apart by the payload length only,
/// so a request to the route at index N carries N * PAD bytes of padding.
fn deferred_component(table: &str, routes: &[Deferred]) -> Vec<u8> {
    let esc = |text: &str| -> String { text.bytes().map(|c| format!("\\{c:02x}")).collect() };
    let (mut data, mut choose) = (String::new(), String::new());
    // Due at once. The queue deletes a job that is more than 14 days overdue.
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    for (index, route) in routes.iter().enumerate() {
        let row = json!({
            "operation": "query",
            "resource": table,
            "parameters": Query::insert(
                [("id".into(), json!(route.item)), ("label".into(), json!(route.path))].into(),
            ),
        })
        .to_string();
        let job = json!({
            "operation": "enqueue-after-commit",
            "resource": "work",
            "parameters": {
                "params": {"item-id": route.item},
                "idempotencyKey": route.key,
                "availableAt": now
            }
        })
        .to_string();
        let reply = json!({"status": route.status, "body": {}}).to_string();
        let page = 1024 + index * 4096;
        let (row_at, job_at, reply_at) = (page, page + 1024, page + 2048);
        for (at, text) in [(row_at, &row), (job_at, &job), (reply_at, &reply)] {
            assert!(text.len() <= 1024);
            data += &format!("(data (i32.const {at}) \"{}\")\n", esc(text));
        }
        let (row, job, reply) = (row.len(), job.len(), reply.len());
        choose += &format!(
            "local.get $plen i32.const {} i32.ge_u if
               i32.const {row_at} local.set $row i32.const {row} local.set $row_len
               i32.const {job_at} local.set $job i32.const {job} local.set $job_len
               i32.const {reply_at} local.set $reply i32.const {reply} local.set $reply_len
             end\n",
            index * PAD,
        );
    }
    // Only a route call, whose kind starts with "r", reaches the ports.
    wat::parse_str(format!(
        r#"(component
      (type $t (func (param "request" string) (result (result string (error string)))))
      (import "moss:module/db@1.0.0" (instance $db (export "call" (func (type $t)))))
      (import "moss:module/jobs@1.0.0" (instance $jobs (export "call" (func (type $t)))))
      (alias export $db "call" (func $db_call))
      (alias export $jobs "call" (func $jobs_call))
      (core module $mem (memory (export "memory") 4 1024)
        (global $heap (mut i32) (i32.const 65536))
        (func (export "realloc") (param i32 i32 i32 i32) (result i32) (local $old i32)
          global.get $heap local.tee $old local.get 3 i32.add global.set $heap local.get $old)
        (data (i32.const 128) "healthy")
        {data})
      (core instance $m (instantiate $mem))
      (alias core export $m "memory" (core memory $memory))
      (alias core export $m "realloc" (core func $realloc))
      (core func $lower_db (canon lower (func $db_call) (memory $memory) (realloc (func $realloc))))
      (core func $lower_jobs (canon lower (func $jobs_call) (memory $memory) (realloc (func $realloc))))
      (core module $g
        (import "host" "memory" (memory 4 1024))
        (import "host" "db" (func $db (param i32 i32 i32)))
        (import "host" "jobs" (func $jobs (param i32 i32 i32)))
        (func (export "handle") (param $kind i32) (param $klen i32) (param $payload i32) (param $plen i32) (result i32)
          (local $row i32) (local $row_len i32) (local $job i32) (local $job_len i32)
          (local $reply i32) (local $reply_len i32)
          i32.const 128 local.set $reply i32.const 7 local.set $reply_len
          local.get $kind i32.load8_u i32.const 114 i32.eq if
            {choose}
            local.get $row local.get $row_len i32.const 64 call $db
            local.get $job local.get $job_len i32.const 64 call $jobs
          end
          i32.const 32 i32.const 0 i32.store
          i32.const 36 local.get $reply i32.store
          i32.const 40 local.get $reply_len i32.store
          i32.const 32))
      (core instance $guest (instantiate $g (with "host" (instance
        (export "memory" (memory $memory))
        (export "db" (func $lower_db))
        (export "jobs" (func $lower_jobs))))))
      (alias core export $guest "handle" (core func $handle))
      (func (export "handle") (param "kind" string) (param "payload" string) (result (result string (error string)))
        (canon lift (core func $handle) (memory $memory) (realloc (func $realloc)))))"#
    ))
    .unwrap()
}

#[test]
#[ignore = "Only through scripts/run-gate.sh"]
fn a_deferred_job_commits_with_its_rows_even_when_the_producer_connection_is_broken() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env = |name: &str| std::env::var(name).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let owner = AccessContext::new(Uuid::new_v4(), "deferred-atomic");
    let (db, database) = rt.block_on(async {
        let (db, connection) =
            tokio_postgres::connect(&env("JS43_BOOTSTRAP_URL"), tokio_postgres::NoTls)
                .await
                .unwrap();
        tokio::spawn(async move { connection.await.unwrap() });
        ensure_schema(&db).await;
        db.execute("DELETE FROM moss_modules.catalog", &[])
            .await
            .unwrap();
        db.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin)
             VALUES($1,$2,'Owner',true)",
            &[
                &owner.actor_user_id(),
                &format!("deferred-{}@example.test", owner.actor_user_id()),
            ],
        )
        .await
        .unwrap();
        let database = Database::connect(&env("JS43_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap();
        (db, database)
    });
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    // Point the separate producer URL at an unreachable port so any post-commit publish on a
    // separate connection fails. A deferred job saved in the same commit as its rows still lands.
    let app = Application::open_extended(
        data.path(),
        database,
        owner.clone(),
        Configuration {
            migrations: Secret::new(env("JS43_BOOTSTRAP_URL")),
            producer: Secret::new("postgres://127.0.0.1:1/unreachable"),
            cipher: Arc::new(SecretCipher::connectors(&Default::default()).unwrap()),
            intelligence: Arc::new(NoAi),
            version: "0.1.0".parse().unwrap(),
            compiled_cache: None,
            fuel_ceiling: None,
            browser_dir: None,
        },
    )
    .unwrap();

    let table = "app.sample_deferred_entries";
    let deferred = [
        Deferred::new("/save", 200),
        Deferred::new("/roll-back", 409),
        Deferred::new("/save-without-job", 200),
    ];
    let [save, roll_back, refused] = &deferred;
    let mut manifest = common::manifest("1.0.0");
    manifest.id = "sample.deferred".into();
    manifest.database.owned_tables = vec![table.into()];
    manifest.database.migrations = vec!["sql/0001_init.sql".into()];
    manifest.routes = deferred
        .iter()
        .map(|route| Route {
            method: "POST".into(),
            path: route.path.into(),
            sign_in: true,
            chat: None,
        })
        .collect();
    manifest.jobs.insert(
        "work".into(),
        [("item-id".into(), ParameterKind::Id)].into(),
    );
    manifest.capabilities = serde_json::from_value(json!([
        {"port": "db", "operations": ["query"], "resources": [table]},
        {"port": "jobs", "operations": ["enqueue-after-commit", "enqueue-options"], "resources": ["work"]},
    ]))
    .unwrap();
    let mut files = common::files(&manifest);
    files.insert(
        "sql/0001_init.sql".into(),
        format!(
            "CREATE TABLE {table} (\n\
             id uuid PRIMARY KEY,\n\
             owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,\n\
             label text NOT NULL\n\
             );\n"
        )
        .into_bytes(),
    );
    files.insert(
        "code/module.wasm".into(),
        deferred_component(table, &deferred),
    );
    let bytes = moss_module_host::archive::pack(&files).unwrap();
    let mut artifact = keys.write(registry.path(), "1.0.0", 1, vec![]);
    artifact.id = manifest.id.clone();
    artifact.digest = moss_module_host::trust::digest(&bytes);
    artifact.size = bytes.len() as u64;
    artifact.capabilities = manifest.capabilities.clone();
    artifact.migrations = manifest.database.migrations.clone();
    artifact.signature = common::Keys::sign(&keys.publisher, artifact.digest.as_bytes());
    fs::write(
        registry
            .path()
            .join(format!("packages/{}.mosspkg", artifact.digest)),
        bytes,
    )
    .unwrap();
    let index = Index {
        publish_reviews: Default::default(),
        serial: 1,
        expires: chrono::Utc::now() + chrono::Duration::days(1),
        signing_key: "online".into(),
        modules: vec![artifact.clone()],
        revoked: vec![],
    };
    let index_bytes = serde_json::to_vec(&index).unwrap();
    fs::write(registry.path().join("index.json"), &index_bytes).unwrap();
    fs::write(
        registry.path().join("index.json.sig"),
        common::Keys::sign(&keys.index, &index_bytes),
    )
    .unwrap();

    let root = common::Keys::public(&keys.root);
    let index = app
        .installer
        .refresh(
            &owner,
            Source::Folder(registry.path().into()),
            &root,
            &root,
            "sample-registry",
        )
        .unwrap();
    app.installer
        .install(&owner, &index, &artifact, true)
        .unwrap();

    let call = |route: &Deferred| -> u64 {
        let index = deferred.iter().position(|r| r.key == route.key).unwrap();
        let reply = app
            .dispatch_extended(
                owner.clone(),
                "POST",
                &format!("/api/m/sample.deferred{}", route.path),
                &json!({"pad": "x".repeat(index * PAD)}).to_string(),
            )
            .expect("the call must not depend on the separate queue connection");
        serde_json::from_str::<Value>(&reply).unwrap()["status"]
            .as_u64()
            .unwrap()
    };
    let rows = |route: &Deferred| -> i64 {
        rt.block_on(db.query_one(
            &format!("SELECT count(*) FROM {table} WHERE id=$1"),
            &[&route.item],
        ))
        .unwrap()
        .get(0)
    };
    let job = |route: &Deferred| -> Option<String> {
        rt.block_on(db.query_opt(
            "SELECT state FROM moss_queue.jobs WHERE idempotency_key=$1",
            &[&route.key],
        ))
        .unwrap()
        .map(|row| row.get(0))
    };

    assert_eq!(call(save), 200);
    assert_eq!(rows(save), 1, "the row must be saved");
    assert_eq!(
        job(save).as_deref(),
        Some("pending"),
        "the deferred job must be saved with its row"
    );
    assert!(app
        .installer
        .run_job(&Secret::new(env("JS43_WORKER_URL")))
        .unwrap());
    assert_eq!(job(save).as_deref(), Some("completed"));

    // A failed call saves neither.
    assert_eq!(call(roll_back), 409);
    assert_eq!(rows(roll_back), 0, "the row must roll back");
    assert_eq!(job(roll_back), None, "the deferred job must roll back");

    // The database refuses this job. The module ignores the refusal, so its row is still saved.
    rt.block_on(db.batch_execute(&format!(
        "CREATE FUNCTION public.refuse_test_job() RETURNS trigger LANGUAGE plpgsql
           AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$;
         CREATE TRIGGER refuse_test_job BEFORE INSERT ON moss_queue.jobs FOR EACH ROW
           WHEN (NEW.idempotency_key = '{}') EXECUTE FUNCTION public.refuse_test_job()",
        refused.key
    )))
    .unwrap();
    let status = call(refused);
    rt.block_on(db.batch_execute(
        "DROP TRIGGER refuse_test_job ON moss_queue.jobs; DROP FUNCTION public.refuse_test_job()",
    ))
    .unwrap();
    assert_eq!(status, 200);
    assert_eq!(rows(refused), 1, "a refused job must not undo the row");
    assert_eq!(job(refused), None);
}
