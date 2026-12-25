//! Ignored proofs for the state machine audit. Run only through scripts/run-gate.sh. Each asserts
//! the correct outcome, so it fails while its bug exists.
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use access_context::AccessContext;
use async_trait::async_trait;
use axum::{body::Body, http::Request, Router};
use http_body_util::BodyExt;
use moss_integrations::{
    sort::ToolResult,
    sortmap::{tool_sort_state, SortMethod, SortResult, SortedBy, ToolSort},
    tool::{sort_fingerprint, Risk, Tool},
};
use moss_integrations_host::{
    jobs::{Op, SortJobs},
    manifest::{queue_specs, PREPARE_QUEUE},
    ports::{DiscoverRequest, Discoverer, Discovery, ModelFailure, SortModel},
    prepare::{definition_fingerprint, Prepared},
    prepare_jobs::{PrepareJobs, PrepareOp, PrepareOutcome},
    routes::{router, Integrations},
    store::{self, SavedEntry},
};
use moss_platform_jobs::{Queue, Role};
use safety_core::{
    db::{DataContext, Database, RuntimeRole},
    secret::SecretCipher,
};
use serde_json::{json, Map, Value};
use tokio::sync::Notify;
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;
use uuid::Uuid;

const OLD_URL: &str = "http://127.0.0.1:9/old";
const NEW_URL: &str = "http://127.0.0.1:9/new";

/// Offers one tool named after the address it was asked at. While `hold` is set, a request to
/// the old address waits for `release`.
#[derive(Default)]
struct Service {
    hold: AtomicBool,
    waiting: Notify,
    release: Notify,
}

#[async_trait]
impl Discoverer for Service {
    async fn discover(&self, request: &DiscoverRequest<'_>) -> Result<Discovery, String> {
        let old = request.url == OLD_URL;
        if old && self.hold.load(Ordering::SeqCst) {
            self.waiting.notify_one();
            self.release.notified().await;
        }
        Ok(Discovery {
            tools: vec![Tool {
                name: if old { "old_tool" } else { "new_tool" }.into(),
                description: "Look something up".into(),
                input_schema: Some(json!({"type": "object"})),
                read_only: Some(true),
                ..Tool::default()
            }],
            base_url: None,
            spec_pasted: false,
        })
    }
}

/// Counts calls. While `down` is set, a call reports the model as not ready.
#[derive(Default)]
struct Model {
    down: AtomicBool,
    calls: AtomicUsize,
}

#[async_trait]
impl SortModel for Model {
    async fn select(&self, _: Uuid) -> Option<SortedBy> {
        Some(SortedBy {
            model: "stand-in".into(),
            provider: "test".into(),
        })
    }
    async fn run(&self, _: Uuid, _: &str, _: u32) -> Result<String, ModelFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            return Err(ModelFailure::NotReady);
        }
        Ok("{\"tools\":[]}".into())
    }
}

struct Fixture {
    root: Client,
    app: Router,
    service: Arc<Service>,
    model: Arc<Model>,
    cipher: Option<Arc<SecretCipher>>,
    db: Database,
    worker_db: Database,
    actor: Uuid,
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn provision(root: &Client) {
    let missing = |table: &'static str| async move {
        root.query_one("SELECT to_regclass($1::text) IS NULL", &[&table])
            .await
            .unwrap()
            .get::<_, bool>(0)
    };
    if missing("app.integration_connections").await {
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../packages/integrations/sql"
        );
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        files.sort();
        for file in files {
            root.batch_execute(&std::fs::read_to_string(file).unwrap())
                .await
                .unwrap();
        }
    }
    if missing("moss_queue.jobs").await {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
}

impl Fixture {
    async fn new() -> Self {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let (root, connection) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        provision(&root).await;
        let actor = Uuid::new_v4();
        root.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Proof',false)",
            &[&actor, &format!("{actor}@example.test")],
        )
        .await
        .unwrap();
        let db = Database::connect(&env("JS48_APP_URL"), 8, RuntimeRole::App)
            .await
            .unwrap();
        let worker_db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
            .await
            .unwrap();
        let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
            .await
            .unwrap();
        let service = Arc::new(Service::default());
        let model = Arc::new(Model::default());
        let cipher = Some(Arc::new(
            SecretCipher::integrations(&Default::default()).unwrap(),
        ));
        let app = router(Arc::new(Integrations {
            db: db.clone(),
            cipher: cipher.clone(),
            discoverer: service.clone(),
            model: model.clone(),
            queue: Some(Arc::new(producer)),
        }));
        Self {
            root,
            app,
            service,
            model,
            cipher,
            db,
            worker_db,
            actor,
        }
    }

    async fn call(&self, method: &str, path: &str, body: Value) -> Value {
        call(self.app.clone(), self.actor, method, path, body).await
    }

    /// A connection to the old address, with its path.
    async fn create(&self) -> (String, String) {
        let made = self
            .call(
                "POST",
                "/api/integrations",
                json!({"name": "svc", "kind": "mcp", "url": OLD_URL}),
            )
            .await;
        let id = made["id"].as_str().unwrap().to_owned();
        let path = format!("/api/integrations/{id}");
        (id, path)
    }

    fn sorter(&self) -> SortJobs {
        SortJobs {
            db: self.worker_db.clone(),
            cipher: self.cipher.clone(),
            model: self.model.clone(),
            queue: None,
        }
    }

    fn preparer(&self) -> PrepareJobs {
        PrepareJobs {
            db: self.worker_db.clone(),
            cipher: self.cipher.clone(),
            model: self.model.clone(),
        }
    }

    async fn context(&self) -> DataContext {
        DataContext::open(&self.db, &AccessContext::new(self.actor, "proof"))
            .await
            .unwrap()
    }

    async fn prepare_jobs(&self, id: &str) -> i64 {
        self.root
            .query_one(
                "SELECT count(*) FROM moss_queue.jobs \
                 WHERE queue = $1 AND payload->'params'->>'connectionId' = $2",
                &[&PREPARE_QUEUE, &id],
            )
            .await
            .unwrap()
            .get(0)
    }
}

async fn call(app: Router, actor: Uuid, method: &str, path: &str, body: Value) -> Value {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    request
        .extensions_mut()
        .insert(AccessContext::new(actor, "integrations-proof"));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert!(
        status.is_success(),
        "fixture: {method} {path} gave {status}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn tool_names(detail: &Value) -> Vec<&str> {
    detail["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect()
}

/// F-12-1: a sort that stops because the model is not ready must resume when it is.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-12-1: fails while the bug exists"]
async fn a_sort_stopped_by_an_unready_model_runs_again_when_asked() {
    let f = Fixture::new().await;
    let (id, _) = f.create().await;
    let jobs = f.sorter();
    f.model.down.store(true, Ordering::SeqCst);
    let stopped = jobs.run(f.actor, &id, Op::Sort).await.unwrap();
    assert_eq!(
        f.model.calls.load(Ordering::SeqCst),
        1,
        "fixture: {stopped:?}"
    );

    f.model.down.store(false, Ordering::SeqCst);
    let resumed = jobs.run(f.actor, &id, Op::ModelReady).await.unwrap();
    let retried = jobs.run(f.actor, &id, Op::Retry).await.unwrap();
    assert!(
        f.model.calls.load(Ordering::SeqCst) > 1,
        "model ready gave {resumed:?}, and asking to retry gave {retried:?}"
    );
}

/// F-12-2: a slow refresh of the old address must not replace the new address's tools.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-12-2: fails while the bug exists"]
async fn a_slow_refresh_does_not_replace_the_new_addresss_tools() {
    let f = Fixture::new().await;
    let (_, path) = f.create().await;
    f.service.hold.store(true, Ordering::SeqCst);
    let refresh = format!("{path}/refresh");
    let slow = tokio::spawn(call(
        f.app.clone(),
        f.actor,
        "POST",
        Box::leak(refresh.clone().into_boxed_str()),
        json!({}),
    ));
    tokio::time::timeout(Duration::from_secs(10), f.service.waiting.notified())
        .await
        .expect("fixture: the slow refresh never started");

    f.call("PATCH", &path, json!({"url": NEW_URL})).await;
    let current = f.call("POST", &refresh, json!({})).await;
    assert_eq!(tool_names(&current), ["new_tool"], "fixture");
    f.service.release.notify_one();
    slow.await.unwrap();

    let after = f.call("GET", &path, json!({})).await;
    assert_eq!(after["url"], NEW_URL);
    assert_eq!(tool_names(&after), ["new_tool"], "tools of the old address");
}

/// F-12-3: switching a connection back on must queue the preparation that was skipped.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-12-3: fails while the bug exists"]
async fn switching_a_connection_back_on_prepares_its_tools() {
    let f = Fixture::new().await;
    let (id, path) = f.create().await;
    f.call(
        "PATCH",
        &path,
        json!({"classifierEnabled": true, "enabled": false}),
    )
    .await;
    f.sorter().run(f.actor, &id, Op::Sort).await.unwrap();
    let skipped = f
        .preparer()
        .run(f.actor, &id, PrepareOp::Prepare)
        .await
        .unwrap();
    assert_eq!(skipped, PrepareOutcome::SwitchedOff, "fixture");

    let before = f.prepare_jobs(&id).await;
    let on = f.call("PATCH", &path, json!({"enabled": true})).await;
    assert_eq!(on["classifierTools"][0]["classifierState"], "preparing");
    let queued = f.prepare_jobs(&id).await - before;
    assert!(
        queued > 0,
        "the tool reads as preparing and no job was queued"
    );
}

/// F-12-4: tools that are gone must not use up the room for sorting new ones.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-12-4: fails while the bug exists"]
async fn sorts_of_tools_that_are_gone_leave_room_for_new_ones() {
    let f = Fixture::new().await;
    let (id, path) = f.create().await;
    let entry = json!({
        "status": "current", "risk": "read", "readableName": "Gone",
        "sortFingerprint": "sha256:gone", "sortedAt": "2026-12-01T00:00:00.000Z",
    });
    let gone: Map<String, Value> = (0..1000)
        .map(|n| (format!("gone_{n}"), entry.clone()))
        .collect();
    f.root
        .execute(
            "UPDATE app.integration_connections SET classifier_sort = $2 WHERE id = $1::text::uuid",
            &[&id, &json!({"version": 1, "entries": gone})],
        )
        .await
        .unwrap();
    f.call("POST", &format!("{path}/refresh"), json!({})).await;

    let cx = f.context().await;
    let tool = store::get(cx.db(), &id, false)
        .await
        .unwrap()
        .unwrap()
        .discovered_tools
        .remove(0);
    let row = store::save_sorts(
        cx.db(),
        &id,
        &[ToolResult {
            tool_name: tool.name.clone(),
            result: SortResult::Current {
                risk: Risk::Read,
                readable_name: "Look something up".into(),
                fingerprint: sort_fingerprint(&tool),
                sorted_at: "2026-12-24T00:00:00.000Z".into(),
                sorted_by: None,
                method: Some(SortMethod::Local),
            },
        }],
    )
    .await
    .unwrap()
    .unwrap();
    let state = tool_sort_state(&row.classifier_sort, &tool);
    assert!(
        matches!(state, ToolSort::Current { .. }),
        "the saved sort was dropped and the tool reads {state:?}"
    );
}

/// F-12-5: preparations of tools that are gone must not use up the room for new ones.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-12-5: fails while the bug exists"]
async fn preparations_of_tools_that_are_gone_leave_room_for_new_ones() {
    let f = Fixture::new().await;
    let (id, path) = f.create().await;
    let entry = json!({
        "optIn": true, "reviewedRisk": null, "description": "Gone", "arguments": {},
        "replyTemplate": "Done", "definitionFingerprint": "sha256:gone",
        "reviewedAt": "2026-12-01T00:00:00.000Z", "preparationVersion": 1,
    });
    let gone: Map<String, Value> = (0..200)
        .map(|n| (format!("gone_{n}"), entry.clone()))
        .collect();
    f.root
        .execute(
            "UPDATE app.integration_connections SET classifier_preparation = $2 WHERE id = $1::text::uuid",
            &[&id, &json!({"version": 1, "entries": gone})],
        )
        .await
        .unwrap();
    f.call("POST", &format!("{path}/refresh"), json!({})).await;

    let cx = f.context().await;
    let tool = store::get(cx.db(), &id, false)
        .await
        .unwrap()
        .unwrap()
        .discovered_tools
        .remove(0);
    let saved = store::save_prepared_entry(
        cx.db(),
        &id,
        &tool.name,
        &Prepared {
            fingerprint: definition_fingerprint(&tool),
            description: "Look something up.".into(),
            arguments: Map::new(),
            reply_template: "Looked it up.".into(),
        },
        "2026-12-24T00:00:00.000Z",
    )
    .await
    .unwrap();
    assert!(
        !matches!(saved, SavedEntry::TooMany),
        "one live tool is refused as one too many"
    );
    assert!(matches!(saved, SavedEntry::Saved));
}
