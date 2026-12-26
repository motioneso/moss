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
        .query_one("SELECT to_regclass('moss_modules.catalog') IS NOT NULL", &[])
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

/// Builds a component whose route inserts a DB row and calls `jobs/enqueue-after-commit`.
/// The first byte of the route payload chooses 200 (`"s"` -> save) vs 409 (`"f"` -> fail/rollback).
fn deferred_component(
    table: &str,
    save_key: Uuid,
    save_item: Uuid,
    fail_key: Uuid,
    fail_item: Uuid,
) -> Vec<u8> {
    let db_save = serde_json::to_vec(&json!({
        "operation": "query",
        "resource": table,
        "parameters": Query::insert([("id".into(), json!(save_item)), ("label".into(), json!("saved"))].into()),
    }))
    .unwrap();
    let job_save = serde_json::to_vec(&json!({
        "operation": "enqueue-after-commit",
        "resource": "work",
        "parameters": {
            "params": {"item-id": save_item},
            "idempotencyKey": save_key,
            "availableAt": "2020-01-01T00:00:00.000Z"
        }
    }))
    .unwrap();
    let db_fail = serde_json::to_vec(&json!({
        "operation": "query",
        "resource": table,
        "parameters": Query::insert([("id".into(), json!(fail_item)), ("label".into(), json!("rolled-back"))].into()),
    }))
    .unwrap();
    let job_fail = serde_json::to_vec(&json!({
        "operation": "enqueue-after-commit",
        "resource": "work",
        "parameters": {
            "params": {"item-id": fail_item},
            "idempotencyKey": fail_key,
            "availableAt": "2020-01-01T00:00:00.000Z"
        }
    }))
    .unwrap();
    let ok_reply = br#"{"status":200,"body":{"ok":true}}"#;
    let err_reply = br#"{"status":409,"body":{"ok":false}}"#;
    let healthy = b"healthy";
    let esc = |b: &[u8]| -> String { b.iter().map(|c| format!("\\{c:02x}")).collect() };
    let (o_ok, l_ok) = (128usize, ok_reply.len());
    let (o_err, l_err) = (256usize, err_reply.len());
    let (o_h, l_h) = (384usize, healthy.len());
    let (o_ds, l_ds) = (1024usize, db_save.len());
    let (o_js, l_js) = (2048usize, job_save.len());
    let (o_df, l_df) = (3072usize, db_fail.len());
    let (o_jf, l_jf) = (4096usize, job_fail.len());

    // Route payload is JSON `{"method":"POST","path":"/save" or "/fail",...}`; byte 26 is `'s'` or `'f'`
    // after `{"method":"POST","path":"/`, or we simply match on `path` length:
    // Actually use `kind`: route has `kind[0]=='r'` (114), job has `kind[0]=='j'` (106).
    // For route, dispatch sends body `"save"` vs `"fail"` inside payload JSON; simpler: pass two routes `/save` (len != `/rollback`) -> check payload length!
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
        (data (i32.const {o_ok}) "{d_ok}")
        (data (i32.const {o_err}) "{d_err}")
        (data (i32.const {o_h}) "{d_h}")
        (data (i32.const {o_ds}) "{d_ds}")
        (data (i32.const {o_js}) "{d_js}")
        (data (i32.const {o_df}) "{d_df}")
        (data (i32.const {o_jf}) "{d_jf}"))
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
          i32.const 32 i32.const 0 i32.store
          i32.const 36 i32.const {o_h} i32.store
          i32.const 40 i32.const {l_h} i32.store
          local.get $kind i32.load8_u i32.const 114 i32.eq if
            ;; Route: "/save" has smaller payload than "/rollback-test"
            local.get $plen i32.const 65 i32.lt_u if
              i32.const {o_ds} i32.const {l_ds} i32.const 64 call $db
              i32.const {o_js} i32.const {l_js} i32.const 64 call $jobs
              i32.const 36 i32.const {o_ok} i32.store
              i32.const 40 i32.const {l_ok} i32.store
            else
              i32.const {o_df} i32.const {l_df} i32.const 64 call $db
              i32.const {o_jf} i32.const {l_jf} i32.const 64 call $jobs
              i32.const 36 i32.const {o_err} i32.store
              i32.const 40 i32.const {l_err} i32.store
            end
          end
          i32.const 32))
      (core instance $guest (instantiate $g (with "host" (instance
        (export "memory" (memory $memory))
        (export "db" (func $lower_db))
        (export "jobs" (func $lower_jobs))))))
      (alias core export $guest "handle" (core func $handle))
      (func (export "handle") (param "kind" string) (param "payload" string) (result (result string (error string)))
        (canon lift (core func $handle) (memory $memory) (realloc (func $realloc)))))"#,
        d_ok = esc(ok_reply),
        d_err = esc(err_reply),
        d_h = esc(healthy),
        d_ds = esc(&db_save),
        d_js = esc(&job_save),
        d_df = esc(&db_fail),
        d_jf = esc(&job_fail),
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
    let (save_key, save_item) = (Uuid::new_v4(), Uuid::new_v4());
    let (fail_key, fail_item) = (Uuid::new_v4(), Uuid::new_v4());
    let mut manifest = common::manifest("1.0.0");
    manifest.id = "sample.deferred".into();
    manifest.database.owned_tables = vec![table.into()];
    manifest.database.migrations = vec!["sql/0001_init.sql".into()];
    manifest.routes = vec![
        Route {
            method: "POST".into(),
            path: "/save".into(),
            sign_in: true,
            chat: None,
        },
        Route {
            method: "POST".into(),
            path: "/rollback-test".into(),
            sign_in: true,
            chat: None,
        },
    ];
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
        deferred_component(table, save_key, save_item, fail_key, fail_item),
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

    let reply = app
        .dispatch_extended(owner.clone(), "POST", "/api/m/sample.deferred/save", "{}")
        .expect("saving rows and a deferred job must succeed in one commit");
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["status"], 200, "{reply}");

    let (row_count, job_state): (i64, Option<String>) = rt.block_on(async {
        let rows: i64 = db
            .query_one(
                &format!("SELECT count(*) FROM {table} WHERE id=$1"),
                &[&save_item],
            )
            .await
            .unwrap()
            .get(0);
        let state = db
            .query_opt(
                "SELECT state FROM moss_queue.jobs WHERE idempotency_key=$1",
                &[&save_key],
            )
            .await
            .unwrap()
            .map(|r| r.get(0));
        (rows, state)
    });
    assert_eq!(row_count, 1, "the saved row must be committed");
    assert_eq!(
        job_state.as_deref(),
        Some("pending"),
        "the deferred job must commit in the same transaction as its row"
    );

    let worker = Secret::new(env("JS43_WORKER_URL"));
    assert!(app.installer.run_job(&worker).unwrap());
    let done: String = rt
        .block_on(db.query_one(
            "SELECT state FROM moss_queue.jobs WHERE idempotency_key=$1",
            &[&save_key],
        ))
        .unwrap()
        .get(0);
    assert_eq!(done, "completed");

    // Control: a 409 response rolls back both the row and the deferred job.
    let conflict = app
        .dispatch_extended(
            owner.clone(),
            "POST",
            "/api/m/sample.deferred/rollback-test",
            "{}",
        )
        .unwrap();
    let conflict: Value = serde_json::from_str(&conflict).unwrap();
    assert_eq!(conflict["status"], 409, "{conflict}");
    let (rolled_rows, rolled_jobs): (i64, i64) = rt.block_on(async {
        let rows: i64 = db
            .query_one(
                &format!("SELECT count(*) FROM {table} WHERE id=$1"),
                &[&fail_item],
            )
            .await
            .unwrap()
            .get(0);
        let jobs: i64 = db
            .query_one(
                "SELECT count(*) FROM moss_queue.jobs WHERE idempotency_key=$1",
                &[&fail_key],
            )
            .await
            .unwrap()
            .get(0);
        (rows, jobs)
    });
    assert_eq!(rolled_rows, 0, "the 409 row must roll back");
    assert_eq!(rolled_jobs, 0, "the 409 deferred job must roll back");
}
