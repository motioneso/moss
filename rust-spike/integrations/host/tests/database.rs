//! Database proofs for the integrations host. Run only through scripts/run-gate.sh.
use std::sync::{Arc, Mutex};

use access_context::AccessContext;
use async_trait::async_trait;
use axum::{body::Body, http::Request, Router};
use http_body_util::BodyExt;
use moss_integrations::{sortmap::SortedBy, tool::Tool};
use moss_integrations_host::{
    jobs::{Op, SortJobs},
    manifest::{queue_specs, PREPARE_QUEUE},
    ports::{DiscoverRequest, Discoverer, Discovery, ModelFailure, SortModel},
    prepare_jobs::{PrepareJobs, PrepareOp},
    routes::{router, Integrations},
};
use moss_platform_jobs::{Queue, Role};
use safety_core::{
    db::{Database, RuntimeRole},
    secret::SecretCipher,
};
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;
use uuid::Uuid;

const CREDENTIAL: &str = "MOSS-SENTINEL-credential-7f3a";
const PRIVATE: &str = "MOSS-SENTINEL-private-description-91c2";

/// Returns fixed tools. One tool's description carries the credential, as a leaky service might.
struct Service {
    fail: bool,
}

#[async_trait]
impl Discoverer for Service {
    async fn discover(&self, _: &DiscoverRequest<'_>) -> Result<Discovery, String> {
        if self.fail {
            return Err("Could not reach the service.".into());
        }
        let tool = |name: &str, description: &str| Tool {
            name: name.into(),
            description: description.into(),
            group: String::new(),
            input_schema: Some(json!({"type": "object"})),
            read_only: Some(true),
            idempotent: None,
            ..Default::default()
        };
        Ok(Discovery {
            tools: vec![
                tool("list_things", &format!("List things. {PRIVATE}")),
                tool("leaky_tool", &format!("Uses key {CREDENTIAL} to call out")),
            ],
            base_url: None,
            spec_pasted: false,
        })
    }
}

/// Records every prompt and answers with an empty tool list.
#[derive(Default)]
struct Recorder {
    prompts: Mutex<Vec<String>>,
}

#[async_trait]
impl SortModel for Recorder {
    async fn select(&self, _: Uuid) -> Option<SortedBy> {
        Some(SortedBy {
            model: "stand-in".into(),
            provider: "test".into(),
        })
    }
    async fn run(&self, _: Uuid, prompt: &str, _: u32) -> Result<String, ModelFailure> {
        self.prompts.lock().unwrap().push(prompt.to_owned());
        Ok("{\"tools\":[]}".into())
    }
}

struct Fixture {
    rt: tokio::runtime::Runtime,
    root: Client,
    app: Router,
    state: Arc<Integrations>,
    worker_db: Database,
    producer: Arc<Queue>,
    worker: Queue,
    model: Arc<Recorder>,
    a: Uuid,
    b: Uuid,
}

/// The leaky tool's own description may echo the credential, since the service said it. Any
/// other appearance in a reply is the stored credential leaking.
fn leaks(text: &str) -> bool {
    text.replace(&format!("Uses key {CREDENTIAL} to call out"), "")
        .contains(CREDENTIAL)
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn provision(root: &Client) {
    root.batch_execute("SELECT pg_advisory_lock(246247)")
        .await
        .unwrap();
    let made: bool = root
        .query_one(
            "SELECT to_regclass('app.integration_connections') IS NOT NULL",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    if !made {
        let dir = format!(
            "{}/../../../packages/integrations/sql",
            env!("CARGO_MANIFEST_DIR")
        );
        for file in [
            "0207_integration_connections.sql",
            "0208_integration_unsuppressed_tools.sql",
            "0209_integration_group_derivation_grandfather.sql",
            "0253_integration_classifier_settings.sql",
            "0268_integration_classifier_sort.sql",
            "0269_integration_classifier_sort_convert.sql",
            "0270_integration_classifier_sort_worker.sql",
            "0272_integration_classifier_prepare_worker.sql",
            "0353_integration_classifier_scan.sql",
        ] {
            root.batch_execute(&std::fs::read_to_string(format!("{dir}/{file}")).unwrap())
                .await
                .unwrap();
        }
    }
    let queue: bool = root
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !queue {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
    root.batch_execute("SELECT pg_advisory_unlock(246247)")
        .await
        .unwrap();
}

impl Fixture {
    fn new(service_fails: bool) -> Self {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let model = Arc::new(Recorder::default());
        let (root, state, worker_db, producer, worker) = rt.block_on(async {
            let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls).await.unwrap();
            tokio::spawn(async move {
                let _ = c.await;
            });
            provision(&root).await;
            root.execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$3,'Int A',false),($2,$4,'Int B',false)",
                &[&a, &b, &format!("{a}@example.test"), &format!("{b}@example.test")],
            )
            .await
            .unwrap();
            let db = Database::connect(&env("JS48_APP_URL"), 8, RuntimeRole::App).await.unwrap();
            let worker_db = Database::connect(&env("JS48_WORKER_URL"), 8, RuntimeRole::Worker).await.unwrap();
            let producer =
                Arc::new(Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs()).await.unwrap());
            let worker = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs()).await.unwrap();
            let state = Arc::new(Integrations {
                db,
                cipher: Some(Arc::new(SecretCipher::integrations(&Default::default()).unwrap())),
                discoverer: Arc::new(Service { fail: service_fails }),
                model: model.clone(),
                queue: Some(producer.clone()),
            });
            (root, state, worker_db, producer, worker)
        });
        let app = router(state.clone());
        Self {
            rt,
            root,
            app,
            state,
            worker_db,
            producer,
            worker,
            model,
            a,
            b,
        }
    }

    fn call(
        &self,
        actor: Uuid,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value, String) {
        self.rt.block_on(async {
            let mut request = Request::builder().method(method).uri(path);
            let payload = match body {
                Some(v) => {
                    request = request.header("content-type", "application/json");
                    v.to_string()
                }
                None => String::new(),
            };
            let mut request = request.body(Body::from(payload)).unwrap();
            request
                .extensions_mut()
                .insert(AccessContext::new(actor, "integrations-proof"));
            let response = self.app.clone().oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let text = String::from_utf8(
                response
                    .into_body()
                    .collect()
                    .await
                    .unwrap()
                    .to_bytes()
                    .to_vec(),
            )
            .unwrap();
            (
                status,
                serde_json::from_str(&text).unwrap_or(Value::Null),
                text,
            )
        })
    }

    /// Turns the connection's waiting jobs into jobs of one kind.
    async fn set_op(&self, id: &str, op: &str) {
        self.root
            .execute(
                "UPDATE moss_queue.jobs SET payload = jsonb_set(payload, '{params,op}', to_jsonb($2::text)) \
                 WHERE payload->'params'->>'connectionId' = $1 AND state = 'pending'",
                &[&id, &op],
            )
            .await
            .unwrap();
    }

    fn create(&self, actor: Uuid, name: &str) -> String {
        let (status, body, _) = self.call(
            actor,
            "POST",
            "/api/integrations",
            Some(json!({"name": name, "kind": "mcp", "url": "http://127.0.0.1:9/mcp", "credential": CREDENTIAL,
                "credentialPlacement": {"kind": "bearer"}})),
        );
        assert_eq!(status, 201, "{body}");
        body["id"].as_str().unwrap().to_owned()
    }

    fn rows_as(&self, actor: Uuid) -> i64 {
        self.rt.block_on(async {
            let cx = safety_core::db::DataContext::open(
                &self.state.db,
                &AccessContext::new(actor, "rows"),
            )
            .await
            .unwrap();
            let n: i64 = cx
                .db()
                .query_one("SELECT count(*) FROM app.integration_connections", &[])
                .await
                .unwrap()
                .get(0);
            cx.commit().await.unwrap();
            n
        })
    }
}

#[test]
#[ignore]
fn routes_keep_the_old_statuses_and_never_return_the_credential() {
    let f = Fixture::new(false);
    let id = f.create(f.a, "svc");
    let base = format!("/api/integrations/{id}");

    let (s, _, text) = f.call(f.a, "GET", "/api/integrations", None);
    assert_eq!(s, 200);
    assert!(!leaks(&text));
    let (s, _, text) = f.call(f.a, "GET", &base, None);
    assert_eq!((s, leaks(&text)), (200, false));
    let (s, _, _) = f.call(f.a, "PATCH", &base, Some(json!({"name": "svc2"})));
    assert_eq!(s, 200);
    let (s, _, _) = f.call(f.a, "POST", &format!("{base}/refresh"), None);
    assert_eq!(s, 200);
    let (s, _, _) = f.call(
        f.a,
        "PUT",
        &format!("{base}/classifier/kept-out"),
        Some(json!({"toolNames": ["list_things"], "keptOut": true})),
    );
    assert_eq!(s, 200);
    let (s, _, _) = f.call(
        f.a,
        "PUT",
        &format!("{base}/classifier/send-without-asking"),
        Some(json!({"toolNames": ["list_things"], "allow": true})),
    );
    // The tool has not been sorted as sending things out, so the old rule refuses.
    assert_eq!(s, 409);
    let (s, _, _) = f.call(
        f.a,
        "POST",
        &format!("{base}/classifier/sort"),
        Some(json!({})),
    );
    assert!(s == 200 || s == 202, "sort gave {s}");
    let (s, _, _) = f.call(
        f.a,
        "POST",
        &format!("{base}/classifier/prepare"),
        Some(json!({})),
    );
    assert!(s == 200 || s == 409, "prepare gave {s}");

    assert_eq!(
        f.call(
            f.a,
            "GET",
            "/api/integrations/00000000-0000-4000-8000-000000000000",
            None
        )
        .0,
        404
    );
    assert_eq!(
        f.call(f.a, "POST", "/api/integrations", Some(json!({"name": ""})))
            .0,
        400
    );
    assert_eq!(f.call(f.a, "DELETE", &base, None).0, 204);
    assert_eq!(f.call(f.a, "GET", &base, None).0, 404);
}

#[test]
#[ignore]
fn an_unreachable_service_gives_422() {
    let f = Fixture::new(true);
    let (s, body, _) = f.call(
        f.a,
        "POST",
        "/api/integrations",
        Some(json!({"name": "x", "kind": "mcp", "url": "http://127.0.0.1:9/mcp"})),
    );
    assert_eq!(
        (s, body["error"].as_str()),
        (422, Some("Could not reach the service."))
    );
}

#[test]
#[ignore]
fn a_second_person_sees_nothing_and_the_test_fails_without_the_policy() {
    let f = Fixture::new(false);
    let id = f.create(f.a, "mine");
    let base = format!("/api/integrations/{id}");

    assert_eq!(f.call(f.b, "GET", &base, None).0, 404);
    assert_eq!(
        f.call(f.b, "PATCH", &base, Some(json!({"name": "stolen"})))
            .0,
        404
    );
    assert_eq!(f.call(f.b, "DELETE", &base, None).0, 404);
    assert_eq!(
        f.call(f.b, "GET", "/api/integrations", None).1["integrations"],
        json!([])
    );
    assert_eq!(f.rows_as(f.b), 0);
    assert_eq!(f.rows_as(f.a), 1);

    // With the owner policy removed, B reads A's row, so the checks above rely on it.
    f.rt.block_on(async {
        f.root.batch_execute("DROP POLICY integration_connections_owner ON app.integration_connections").await.unwrap();
        f.root
            .batch_execute("CREATE POLICY integration_connections_owner_all ON app.integration_connections FOR ALL TO jarvis_app_runtime USING (true)")
            .await
            .unwrap();
    });
    let leaked = f.rows_as(f.b);
    f.rt.block_on(async {
        f.root.batch_execute("DROP POLICY integration_connections_owner_all ON app.integration_connections").await.unwrap();
        f.root
            .batch_execute(
                "CREATE POLICY integration_connections_owner ON app.integration_connections FOR ALL TO jarvis_app_runtime
                 USING (owner_user_id = app.current_actor_user_id()) WITH CHECK (owner_user_id = app.current_actor_user_id())",
            )
            .await
            .unwrap();
    });
    assert!(leaked >= 1, "without the policy B should see A's rows");
    assert_eq!(f.rows_as(f.b), 0);
}

#[test]
#[ignore]
fn the_credential_never_reaches_the_model_or_the_queue() {
    let f = Fixture::new(false);
    let id = f.create(f.a, "svc");
    f.rt.block_on(async {
        let jobs = SortJobs {
            db: f.worker_db.clone(),
            cipher: f.state.cipher.clone(),
            model: f.model.clone(),
            queue: None,
        };
        jobs.run(f.a, &id, Op::Sort).await.unwrap();
    });
    let prompts = f.model.prompts.lock().unwrap().join("\n");
    assert!(
        prompts.contains("list_things"),
        "the ordinary tool is sent: {prompts}"
    );
    assert!(
        !prompts.contains(CREDENTIAL),
        "the credential-holding tool must stay out"
    );

    // Queued payloads hold ids and names only.
    let payloads: Vec<String> = f.rt.block_on(async {
        f.root
            .query("SELECT payload::text FROM moss_queue.jobs", &[])
            .await
            .unwrap()
            .iter()
            .map(|r| r.get(0))
            .collect()
    });
    assert!(!payloads.is_empty());
    for payload in payloads {
        assert!(
            !payload.contains(CREDENTIAL) && !payload.contains(PRIVATE),
            "{payload}"
        );
    }
    let stored: String = f.rt.block_on(async {
        f.root
            .query_one(
                "SELECT credential::text FROM app.integration_connections WHERE id=$1::text::uuid",
                &[&id],
            )
            .await
            .unwrap()
            .get(0)
    });
    assert!(!stored.contains(CREDENTIAL), "stored sealed");
}

#[test]
#[ignore]
fn the_worker_runs_a_queued_sort_through_the_real_queue() {
    let f = Fixture::new(false);
    let id = f.create(f.a, "svc");
    f.rt.block_on(async {
        moss_integrations_host::jobs::enqueue_sort(&f.producer, f.a, &id, Op::Sort)
            .await
            .unwrap();
        let jobs = SortJobs {
            db: f.worker_db.clone(),
            cipher: f.state.cipher.clone(),
            model: f.model.clone(),
            queue: None,
        };
        let mut ran = 0;
        while f.worker.run_one(&jobs).await.unwrap() {
            ran += 1;
            assert!(ran < 200, "jobs from the other tests share this queue");
        }
        assert!(ran >= 1);
    });
    let (_, body, text) = f.call(f.a, "GET", &format!("/api/integrations/{id}"), None);
    assert!(!leaks(&text));
    assert!(
        !f.model.prompts.lock().unwrap().is_empty(),
        "the worker sent a call to the model"
    );
    assert_ne!(body["classifierTools"], Value::Null, "{text}");
}

#[test]
#[ignore]
fn deleting_the_account_removes_its_connections() {
    let f = Fixture::new(false);
    f.create(f.a, "one");
    f.create(f.a, "two");
    let keep = f.create(f.b, "other");
    f.rt.block_on(async {
        f.root
            .execute("DELETE FROM app.users WHERE id=$1", &[&f.a])
            .await
            .unwrap()
    });
    let left: i64 = f.rt.block_on(async {
        f.root
            .query_one(
                "SELECT count(*) FROM app.integration_connections WHERE owner_user_id=$1",
                &[&f.a],
            )
            .await
            .unwrap()
            .get(0)
    });
    assert_eq!(left, 0);
    assert_eq!(
        f.call(f.b, "GET", &format!("/api/integrations/{keep}"), None)
            .0,
        200
    );
}

#[test]
#[ignore]
fn connection_changes_commit_sort_and_prepare_jobs_in_the_same_transaction() {
    let f = Fixture::new(false);
    // Attach a dedicated standalone producer connection and kill only that backend so any
    // post-commit enqueue through Integrations.queue fails while the pool stays healthy.
    let app = f.rt.block_on(async {
        let mut url = env("JS48_APP_URL");
        url.push_str(if url.contains('?') { "&" } else { "?" });
        url.push_str("application_name=integrations-dead-producer");
        let dead_producer = Arc::new(
            Queue::connect(&url, Role::Producer, queue_specs())
                .await
                .unwrap(),
        );
        // Look the backend up first. In one statement Postgres may call pg_terminate_backend on
        // every row, including the connection that runs it.
        let pid: i32 = f
            .root
            .query_one(
                "SELECT pid FROM pg_stat_activity \
                 WHERE application_name = 'integrations-dead-producer'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        let killed: bool = f
            .root
            .query_one("SELECT pg_terminate_backend($1, 5000)", &[&pid])
            .await
            .unwrap()
            .get(0);
        assert!(killed, "must terminate the standalone producer backend");
        router(Arc::new(Integrations {
            db: f.state.db.clone(),
            cipher: f.state.cipher.clone(),
            discoverer: f.state.discoverer.clone(),
            model: f.state.model.clone(),
            queue: Some(dead_producer),
        }))
    });
    let call = |method: &str, path: &str, body: Option<Value>| -> (u16, Value) {
        f.rt.block_on(async {
            let mut request = Request::builder().method(method).uri(path);
            let payload = match body {
                Some(v) => {
                    request = request.header("content-type", "application/json");
                    v.to_string()
                }
                None => String::new(),
            };
            let mut request = request.body(Body::from(payload)).unwrap();
            request
                .extensions_mut()
                .insert(AccessContext::new(f.a, "integrations-atomic"));
            let response = app.clone().oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let text = String::from_utf8(
                response
                    .into_body()
                    .collect()
                    .await
                    .unwrap()
                    .to_bytes()
                    .to_vec(),
            )
            .unwrap();
            (status, serde_json::from_str(&text).unwrap_or(Value::Null))
        })
    };
    let jobs_for = |id: &str, kind: &str| -> i64 {
        f.rt.block_on(async {
            f.root
                .query_one(
                    "SELECT count(*) FROM moss_queue.jobs \
                     WHERE queue = $1 AND payload->'params'->>'connectionId' = $2 AND state = 'pending'",
                    &[&kind, &id],
                )
                .await
                .unwrap()
                .get(0)
        })
    };

    let (status, body) = call(
        "POST",
        "/api/integrations",
        Some(
            json!({"name": "atomic-sort", "kind": "mcp", "url": "http://127.0.0.1:9/mcp",
            "credential": CREDENTIAL, "credentialPlacement": {"kind": "bearer"}}),
        ),
    );
    assert_eq!(status, 201, "{body}");
    let id = body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        jobs_for(&id, moss_integrations_host::manifest::SORT_QUEUE),
        1,
        "creating a connection must commit its sort job with the row"
    );

    let base = format!("/api/integrations/{id}");
    let (s, _) = call("POST", &format!("{base}/refresh"), None);
    assert_eq!(s, 200);
    assert_eq!(
        jobs_for(&id, moss_integrations_host::manifest::SORT_QUEUE),
        2,
        "refreshing a connection must commit its sort job with the updated tools"
    );

    let (s, _) = call(
        "PATCH",
        &base,
        Some(json!({"classifierEnabled": true, "enabledTools": ["list_things"]})),
    );
    assert_eq!(s, 200);
    assert_eq!(
        jobs_for(&id, moss_integrations_host::manifest::SORT_QUEUE),
        3,
        "enabling the classifier must commit a sort job"
    );
    assert_eq!(
        jobs_for(&id, moss_integrations_host::manifest::PREPARE_QUEUE),
        1,
        "changing enabled tools with the classifier on must commit a prepare job"
    );
}

/// Reports that a call has started, then never answers. Dropping the job is Moss stopping.
#[derive(Default)]
struct NeverAnswers {
    started: tokio::sync::Notify,
}

#[async_trait]
impl SortModel for NeverAnswers {
    async fn select(&self, _: Uuid) -> Option<SortedBy> {
        Some(SortedBy {
            model: "stand-in".into(),
            provider: "test".into(),
        })
    }
    async fn run(&self, _: Uuid, _: &str, _: u32) -> Result<String, ModelFailure> {
        self.started.notify_one();
        std::future::pending().await
    }
}

#[test]
#[ignore]
fn an_interrupted_sort_job_runs_again_and_sorts_its_tools() {
    interrupted_sort("interrupted-sort", Op::Sort);
}

/// Opening an integration once a model is set up queues this kind of job.
#[test]
#[ignore]
fn an_interrupted_model_ready_sort_runs_again_and_sorts_its_tools() {
    interrupted_sort("interrupted-ready-sort", Op::ModelReady);
}

fn interrupted_sort(name: &str, op: Op) {
    let f = Fixture::new(false);
    let id = f.create(f.a, name);
    let sort_jobs = |model: Arc<dyn SortModel>| SortJobs {
        db: f.worker_db.clone(),
        cipher: f.state.cipher.clone(),
        model,
        queue: None,
    };
    let job_state = || async {
        f.root
            .query_one(
                "SELECT state FROM moss_queue.jobs WHERE payload->'params'->>'connectionId' = $1",
                &[&id],
            )
            .await
            .unwrap()
            .get::<_, String>(0)
    };
    let tool_entry = || async {
        f.root
            .query_one(
                "SELECT classifier_sort->'entries'->'list_things' \
                 FROM app.integration_connections WHERE id::text = $1",
                &[&id],
            )
            .await
            .unwrap()
            .get::<_, Value>(0)
    };
    f.rt.block_on(async {
        // Jobs left by the other tests share this queue.
        f.root
            .execute(
                "UPDATE moss_queue.jobs SET run_at = now() + interval '1 day' \
                 WHERE payload->'params'->>'connectionId' <> $1 AND state = 'pending'",
                &[&id],
            )
            .await
            .unwrap();
        f.set_op(&id, op.name()).await;

        // Moss stops while the model is working on the call.
        let silent = Arc::new(NeverAnswers::default());
        let stopped = sort_jobs(silent.clone());
        tokio::select! {
            result = f.worker.run_one(&stopped) => panic!("the job ended early: {result:?}"),
            _ = silent.started.notified() => {}
        }
        assert_eq!(job_state().await, "running");
        assert_eq!(tool_entry().await["failure"], "interrupted");

        // An hour passes.
        f.root
            .execute(
                "UPDATE app.integration_connections SET classifier_sort = jsonb_set( \
                 classifier_sort, '{entries,list_things,sortedAt}', '\"2020-01-01T00:00:00.000Z\"') \
                 WHERE id::text = $1",
                &[&id],
            )
            .await
            .unwrap();
        let jobs = sort_jobs(f.model.clone());
        for _ in 0..4 {
            f.root
                .execute(
                    "UPDATE moss_queue.jobs SET run_at = now() - interval '1 second', \
                     lease_until = CASE WHEN state = 'running' THEN now() - interval '1 second' END \
                     WHERE payload->'params'->>'connectionId' = $1 AND state IN ('pending', 'running')",
                    &[&id],
                )
                .await
                .unwrap();
            f.worker.run_one(&jobs).await.unwrap();
        }
        assert_eq!(
            job_state().await,
            "completed",
            "a sort job cut off by a stop must run again"
        );
        assert_eq!(
            tool_entry().await["status"],
            "current",
            "the job that ran again must sort the tool left half done"
        );
    });
}

#[test]
#[ignore]
fn an_interrupted_preparation_runs_again() {
    interrupted_preparation("interrupted-prepare", PrepareOp::Prepare);
}

#[test]
#[ignore]
fn an_interrupted_model_ready_preparation_runs_again() {
    interrupted_preparation("interrupted-ready-prepare", PrepareOp::ModelReady);
}

fn interrupted_preparation(name: &str, op: PrepareOp) {
    let f = Fixture::new(false);
    let id = f.create(f.a, name);
    let (status, body, _) = f.call(
        f.a,
        "PATCH",
        &format!("/api/integrations/{id}"),
        Some(json!({"classifierEnabled": true, "enabledTools": ["list_things"]})),
    );
    assert_eq!(status, 200, "{body}");
    let failure = || async {
        f.root
            .query_one(
                "SELECT classifier_preparation->'failures'->'list_things' \
                 FROM app.integration_connections WHERE id::text = $1",
                &[&id],
            )
            .await
            .unwrap()
            .get::<_, Option<Value>>(0)
            .unwrap_or_default()
    };
    f.rt.block_on(async {
        SortJobs {
            db: f.worker_db.clone(),
            cipher: f.state.cipher.clone(),
            model: f.model.clone(),
            queue: None,
        }
        .run(f.a, &id, Op::Sort)
        .await
        .unwrap();
        // Leaves only the preparation of this connection to run.
        f.root
            .execute(
                "UPDATE moss_queue.jobs SET run_at = now() + interval '1 day' \
                 WHERE NOT (payload->'params'->>'connectionId' = $1 AND queue = $2) \
                 AND state = 'pending'",
                &[&id, &PREPARE_QUEUE],
            )
            .await
            .unwrap();
        f.set_op(&id, op.name()).await;

        // Moss stops while the model is working on the call.
        let silent = Arc::new(NeverAnswers::default());
        let prepare_jobs = |model: Arc<dyn SortModel>| PrepareJobs {
            db: f.worker_db.clone(),
            cipher: f.state.cipher.clone(),
            model,
        };
        let stopped = prepare_jobs(silent.clone());
        tokio::select! {
            result = f.worker.run_one(&stopped) => panic!("the job ended early: {result:?}"),
            _ = silent.started.notified() => {}
        }
        assert_eq!(failure().await["reason"], "interrupted");

        // An hour passes.
        f.root
            .execute(
                "UPDATE app.integration_connections SET classifier_preparation = jsonb_set( \
                 classifier_preparation, '{failures,list_things,failedAt}', \
                 '\"2020-01-01T00:00:00.000Z\"') WHERE id::text = $1",
                &[&id],
            )
            .await
            .unwrap();
        let asked = f.model.prompts.lock().unwrap().len();
        let jobs = prepare_jobs(f.model.clone());
        for _ in 0..4 {
            f.root
                .execute(
                    "UPDATE moss_queue.jobs SET run_at = now() - interval '1 second', \
                     lease_until = CASE WHEN state = 'running' THEN now() - interval '1 second' END \
                     WHERE payload->'params'->>'connectionId' = $1 AND queue = $2 \
                     AND state IN ('pending', 'running')",
                    &[&id, &PREPARE_QUEUE],
                )
                .await
                .unwrap();
            f.worker.run_one(&jobs).await.unwrap();
        }
        assert_eq!(
            f.model.prompts.lock().unwrap().len(),
            asked + 1,
            "the preparation must ask the model again, once"
        );
        // The stand-in answer is not a usable draft, so the tool ends with a settled result.
        assert_eq!(failure().await["reason"], "invalid_draft");
    });
}

#[test]
#[ignore]
fn the_start_sweep_queues_a_sort_for_a_connection_that_lost_its_job() {
    let f = Fixture::new(false);
    let id = f.create(f.a, "lost-job");
    let jobs = || async {
        f.root
            .query_one(
                "SELECT count(*) FROM moss_queue.jobs \
                 WHERE payload->'params'->>'connectionId' = $1 AND actor_user_id = $2",
                &[&id, &f.a],
            )
            .await
            .unwrap()
            .get::<_, i64>(0)
    };
    f.rt.block_on(async {
        f.root
            .execute(
                "DELETE FROM moss_queue.jobs WHERE payload->'params'->>'connectionId' = $1",
                &[&id],
            )
            .await
            .unwrap();
        SortJobs::sweep_at_start(&f.producer, &env("JS48_WORKER_URL"))
            .await
            .unwrap();
        assert_eq!(jobs().await, 1);

        // A sorted connection needs no job.
        SortJobs {
            db: f.worker_db.clone(),
            cipher: f.state.cipher.clone(),
            model: f.model.clone(),
            queue: None,
        }
        .run(f.a, &id, Op::Sort)
        .await
        .unwrap();
        SortJobs::sweep_at_start(&f.producer, &env("JS48_WORKER_URL"))
            .await
            .unwrap();
        assert_eq!(jobs().await, 1);
    });
}
