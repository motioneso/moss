//! Failing proofs for the state machine audit (JS-780) which need the real queue and catalog.
//! Each test asserts the correct behaviour, so it stays ignored until the bug is fixed.
mod common;
use access_context::AccessContext;
use moss_module_host::{
    ai::Intelligence,
    application::{Application, Configuration},
    jobs::{manifest_hash, module_key, specs},
    manifest::Manifest,
    registry::{Artifact, Index, Source},
    runtime::{CallScope, Request},
};
use moss_platform_contracts::Actor;
use moss_platform_jobs::{Queue, Role};
use safety_core::{
    db::{Database, RuntimeRole},
    secret::{Secret, SecretCipher},
};
use serde_json::{json, Value};
use std::{fs, path::Path, sync::Arc};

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

#[test]
#[ignore = "JS-780: F-01-2 a module job cut off by an app update never runs again"]
fn a_job_cut_off_by_an_update_runs_on_the_new_version() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env = |name: &str| std::env::var(name).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let owner = AccessContext::new(uuid::Uuid::new_v4(), "state-machines");
    let (db, database) = rt.block_on(async {
        let (db, connection) =
            tokio_postgres::connect(&env("JS43_BOOTSTRAP_URL"), tokio_postgres::NoTls)
                .await
                .unwrap();
        tokio::spawn(async move { connection.await.unwrap() });
        for sql in [
            moss_module_host::postgres::MIGRATION,
            moss_module_host::migrations::MIGRATION,
            moss_platform_jobs::MIGRATION,
            moss_module_host::jobs::MIGRATION,
        ] {
            db.batch_execute(sql).await.unwrap();
        }
        db.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin)
             VALUES($1,'js780-owner@example.test','Owner',true)",
            &[&owner.actor_user_id()],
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
        let actor = Actor::from_authenticated_session(owner.actor_user_id(), uuid::Uuid::new_v4());
        rt.block_on(producer.enqueue(
            actor,
            &queues[0].name,
            payload,
            uuid::Uuid::new_v4(),
            chrono::Utc::now(),
        ))
        .unwrap()
        .unwrap()
    };
    let state = |id: &uuid::Uuid| -> String {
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
