//! Phase 2b PostgreSQL gate: tasks started with a model pick, the rules that refuse them, and the
//! outcomes a person's verdict writes. Drives the real route handlers over a fake agent backend.
use super::gate_tests::spawn_recording_provider;
use super::AiStore;
use crate::agents_backend::{AgentBackendHolder, BackendConnector};
use crate::agents_change_routes::{handle_autopilot, handle_task_change};
use crate::agents_chat_routes::{
    handle_post_accept, handle_post_send, AcceptTaskBody, SendAgentChatBody,
};
use crate::agents_routes::{handle_get_overview, handle_post_link, handle_put_space, AgentsApi};
use crate::agents_task_routes::{
    handle_post_space_task_with, handle_post_task_send_back_with, CreateAgentTaskBody,
    SendBackTaskBody,
};
use axum::{body::to_bytes, http::StatusCode, response::Response, Json};
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::{
    AgentBackend, BackendError, ChatKey, CoordinatorStatus, Health, Machine, Overview, OwnerId,
    Space, SpaceId, SpawnRoutingPlan, Status,
};
use moss_platform_contracts::Actor;
use moss_platform_routing::{router::RetryReason, Capability, Tier, Turn, TurnRole};
use safety_core::{
    access::AccessContext,
    db::{Database, RuntimeRole},
    secret::{Secret as CoreSecret, SecretCipher, SecretFields},
};
use serde_json::{json, Value};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};
use uuid::Uuid;

const SECRET: &str = "SENTINEL-P2B-PROVIDER-KEY-NEVER-LEAK";
const ANTHROPIC: &str = "anthropic";
const OPENAI: &str = "openai-compatible";

struct Fixed(Arc<FakeBackend>);

#[async_trait::async_trait]
impl BackendConnector for Fixed {
    async fn connect(&self, _owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        Ok(self.0.clone())
    }
}

struct Gate {
    root: tokio_postgres::Client,
    api: AgentsApi,
    access: AccessContext,
    owner: Uuid,
    fake: Arc<FakeBackend>,
    overview: Overview,
}

async fn read(reply: Response) -> (StatusCode, Value) {
    let status = reply.status();
    let body = to_bytes(reply.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn space(id: &str) -> Space {
    Space {
        id: SpaceId(id.into()),
        name: id.into(),
        machine: "m1".into(),
        coordinator: None,
        folder: Some(format!("/tmp/{id}").into()),
        coordinator_running: false,
        autopilot: false,
        status: CoordinatorStatus::Offline,
    }
}

impl Gate {
    async fn add(&self, space: &str, retry: Option<(&str, RetryReason)>) -> (StatusCode, Value) {
        let body = CreateAgentTaskBody {
            title: "Gate task".into(),
            brief: "Do the thing".into(),
            retry_of: retry.map(|r| r.0.to_owned()),
            retry_reason: retry.map(|r| r.1),
        };
        read(handle_post_space_task_with(&self.api, &self.access, space, Ok(body)).await).await
    }

    async fn add_ok(&self, space: &str, retry: Option<(&str, RetryReason)>) -> String {
        let (status, body) = self.add(space, retry).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["ref"].as_str().unwrap().to_owned()
    }

    async fn message(&self, chat: &str) -> StatusCode {
        let body = SendAgentChatBody {
            text: "a private note".into(),
        };
        let reply = handle_post_send(&self.api, &self.access, chat, Ok(Json(body))).await;
        read(reply).await.0
    }

    fn last_plan(&self) -> Option<SpawnRoutingPlan> {
        self.fake.added_plans().pop().expect("a task was added")
    }

    async fn set_status(&mut self, task: &str, status: Status) {
        self.overview = self.fake.overview(&OwnerId(self.owner)).await.unwrap();
        let found = self
            .overview
            .tasks
            .iter_mut()
            .find(|t| t.reference == task)
            .unwrap();
        found.status = status;
        self.fake.set_overview(self.overview.clone());
    }

    async fn accept(&self, task: &str) {
        let reply =
            handle_post_accept(&self.api, &self.access, task, Ok(AcceptTaskBody::default())).await;
        let (status, body) = read(reply).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn outcomes(&self, decision: Uuid) -> Vec<(String, Option<i64>, Option<i32>)> {
        self.root
            .query(
                "SELECT outcome, tokens, review_rounds FROM app.ai_task_outcomes \
                 WHERE decision_id = $1 ORDER BY created_at",
                &[&decision],
            )
            .await
            .unwrap()
            .iter()
            .map(|r| (r.get(0), r.get(1), r.get(2)))
            .collect()
    }

    async fn put(&self, space: &str, body: Value) -> (StatusCode, Value) {
        let body = serde_json::from_value(body).unwrap();
        read(handle_put_space(&self.api, &self.access, space, Ok(Json(body))).await).await
    }

    async fn policy(&self, space: &str, rules: Value) -> Value {
        let (status, body) = self.put(space, rules).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["space"]["routing"].clone()
    }

    async fn overview_routing(&self, space: &str) -> Value {
        let (status, body) = read(handle_get_overview(&self.api, &self.access).await).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let spaces = body["spaces"].as_array().unwrap();
        spaces.iter().find(|s| s["id"] == space).unwrap()["routing"].clone()
    }

    /// The receipt behind a plan: provider kind, model, and whether the review preference
    /// had to be skipped.
    async fn receipt(&self, decision: Uuid) -> (String, String, bool, Option<Uuid>) {
        let row = self
            .root
            .query_one(
                "SELECT p.provider_kind::text, r.chosen_provider_model_id, r.diversity_skipped, \
                        r.parent_decision_id \
                 FROM app.ai_decision_receipts r \
                 JOIN app.ai_provider_configs p ON p.id = r.chosen_route_id \
                 WHERE r.decision_id = $1",
                &[&decision],
            )
            .await
            .unwrap();
        (row.get(0), row.get(1), row.get(2), row.get(3))
    }
}

async fn add_route(
    root: &tokio_postgres::Client,
    owner: Uuid,
    kind: &str,
    agent: &str,
    model: &str,
    sealed: &Value,
) {
    let route = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_logical_models \
           (id, family, supported_efforts, score_anchor_effort, benchmarks) \
         VALUES ($1, $1, ARRAY['low','medium','high'], 'medium', '{\"coding\": 60.0}'::jsonb) \
         ON CONFLICT (id) DO NOTHING",
        &[&model],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, encrypted_credential, \
            auth_method, acp_agent_id, purpose, status) \
         VALUES ($1, $2, $3::text::app.ai_provider_kind, $4, $5, 'cli', $4, 'assistant', 'active')",
        &[&route, &owner, &kind, &agent, sealed],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier) \
         VALUES ($1, $2, $3, $4, $4, $4, ARRAY['chat'], 'active', 'interactive')",
        &[&Uuid::new_v4(), &route, &owner, &model],
    )
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn phase2b_postgres_task_routing_rules_and_outcomes() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    for table in ["app.agent_links", "app.ai_provider_configs"] {
        root.execute(&format!("DELETE FROM {table}"), &[])
            .await
            .unwrap();
    }
    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
         VALUES ($1, $2, 'P2b Admin', true, 'active')",
        &[&owner, &format!("p2b-{owner}@example.test")],
    )
    .await
    .unwrap();
    let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let access = AccessContext::new(owner, "p2b");

    let ai_hex = "42".repeat(32);
    let cipher = Arc::new(SecretCipher::ai(&crate::modules::ai_keyring_env(&ai_hex)).unwrap());
    let sealed = cipher.seal(&SecretFields::new().with("apiKey", CoreSecret::new(SECRET)));
    add_route(&root, owner, ANTHROPIC, "claude-acp", "p2b-one", &sealed).await;
    add_route(&root, owner, OPENAI, "codex-acp", "p2b-two", &sealed).await;

    let mut overview = Overview {
        machines: vec![Machine {
            id: "m1".into(),
            label: "Box".into(),
            online: true,
        }],
        spaces: ["open", "private", "pinned"].map(space).to_vec(),
        tasks: vec![],
        artifacts: vec![],
    };
    // The private space has a coordinator that is not running.
    overview.spaces[1].coordinator = Some(ChatKey("coord-private".into()));
    let fake = Arc::new(FakeBackend::new(OwnerId(owner), overview.clone(), vec![]));
    fake.set_health(Health::Up {
        version: "fake".into(),
    });
    let api = AgentsApi {
        database: app_db.clone(),
        backend: AgentBackendHolder::with_connector(Arc::new(Fixed(fake.clone()))),
        queue: None,
    };
    let (status, body) = read(handle_post_link(&api, &access).await).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut gate = Gate {
        root,
        api,
        access,
        owner,
        fake,
        overview,
    };

    // A backend that ignores picks gets the task as before, with no record to learn from.
    let plain = gate.add_ok("open", None).await;
    assert!(gate.last_plan().is_none());
    let receipts: i64 = gate
        .root
        .query_one(
            "SELECT count(*) FROM app.ai_decision_receipts WHERE owner_user_id = $1",
            &[&gate.owner],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(receipts, 0);
    gate.set_status(&plain, Status::Ready).await;
    gate.accept(&plain).await;

    gate.fake.set_applies_routing_plan(true);

    // The plan carries a pick and a review on another model family, and no secret.
    let first = gate.add_ok("open", None).await;
    let plan = gate.last_plan().expect("a plan");
    assert!(!format!("{plan:?}").contains(SECRET));
    let reviewer = plan.reviewer.clone().expect("a reviewer");
    let (kind, model, _, _) = gate.receipt(plan.receipt_id).await;
    let (review_kind, review_model, skipped, _) = gate.receipt(reviewer.receipt_id).await;
    assert_ne!(model, review_model);
    assert_ne!(kind, review_kind);
    assert!(!skipped);

    // Ready writes nothing. Accept writes one verdict with unknown tokens.
    gate.set_status(&first, Status::Ready).await;
    assert!(gate.outcomes(plan.receipt_id).await.is_empty());
    gate.accept(&first).await;
    assert_eq!(
        gate.outcomes(plan.receipt_id).await,
        vec![("accepted".to_owned(), None, Some(0))]
    );

    // A send back makes the later accept count as fixed.
    let fixed = gate.add_ok("open", None).await;
    let fixed_plan = gate.last_plan().unwrap();
    gate.set_status(&fixed, Status::Ready).await;
    let reply = handle_post_task_send_back_with(
        &gate.api,
        &gate.access,
        &fixed,
        Ok(SendBackTaskBody::default()),
    )
    .await;
    assert_eq!(read(reply).await.0, StatusCode::OK);
    gate.set_status(&fixed, Status::Ready).await;
    gate.accept(&fixed).await;
    assert_eq!(
        gate.outcomes(fixed_plan.receipt_id).await,
        vec![("accepted_with_fixes".to_owned(), None, Some(1))]
    );

    // Close marks the pick abandoned.
    let dropped = gate.add_ok("open", None).await;
    let dropped_plan = gate.last_plan().unwrap();
    let reply = handle_task_change(&gate.api, &gate.access, &dropped, br#"{"kind":"close"}"#).await;
    assert_eq!(read(reply).await.0, StatusCode::OK);
    assert_eq!(
        gate.outcomes(dropped_plan.receipt_id).await[0].0,
        "abandoned"
    );

    // A failed model is not picked again at the same effort, and is marked down.
    let failed = gate.add_ok("open", None).await;
    let failed_plan = gate.last_plan().unwrap();
    gate.add_ok("open", Some((&failed, RetryReason::ModelFailed)))
        .await;
    let again = gate.last_plan().unwrap();
    assert_ne!(
        (&again.provider_model_id, &again.effort),
        (&failed_plan.provider_model_id, &failed_plan.effort)
    );
    assert_eq!(
        gate.receipt(again.receipt_id).await.3,
        Some(failed_plan.receipt_id)
    );
    assert_eq!(
        gate.outcomes(failed_plan.receipt_id).await[0].0,
        "escalated"
    );

    // A provider error leaves out the whole route, and judges no model.
    let errored = gate.add_ok("open", None).await;
    let errored_plan = gate.last_plan().unwrap();
    gate.add_ok("open", Some((&errored, RetryReason::ProviderError)))
        .await;
    assert_ne!(gate.last_plan().unwrap().route_id, errored_plan.route_id);
    assert!(gate.outcomes(errored_plan.receipt_id).await.is_empty());

    // A pin holds for the review too, and the receipt says the preference was skipped.
    gate.policy("pinned", json!({"pin_provider": ANTHROPIC}))
        .await;
    let pinned = gate.add_ok("pinned", None).await;
    let pinned_plan = gate.last_plan().unwrap();
    assert_eq!(gate.receipt(pinned_plan.receipt_id).await.0, ANTHROPIC);
    let review = pinned_plan.reviewer.clone().expect("a reviewer");
    let (review_kind, _, skipped, _) = gate.receipt(review.receipt_id).await;
    assert_eq!(review_kind, ANTHROPIC);
    assert!(skipped);

    // A backend that ignores picks must never be handed a pinned or private space.
    gate.fake.set_applies_routing_plan(false);
    let before = gate.fake.added_plans().len();
    let (status, body) = gate.add("pinned", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    gate.policy("private", json!({"max_privacy": "local_only"}))
        .await;
    for applies in [false, true] {
        gate.fake.set_applies_routing_plan(applies);
        let (status, body) = gate.add("private", None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }
    assert_eq!(
        gate.fake.added_plans().len(),
        before,
        "no agent was started"
    );

    // Resume and autopilot start agents, so they follow the same rules.
    gate.set_status(&pinned, Status::Working).await;
    let reply = handle_task_change(&gate.api, &gate.access, &pinned, br#"{"kind":"resume"}"#).await;
    assert_eq!(read(reply).await.0, StatusCode::CONFLICT);
    let reply = handle_autopilot(&gate.api, &gate.access, "private", br#"{"on":true}"#).await;
    assert_eq!(read(reply).await.0, StatusCode::CONFLICT);
    let reply = handle_autopilot(&gate.api, &gate.access, "private", br#"{"on":false}"#).await;
    assert_eq!(read(reply).await.0, StatusCode::OK);

    // A message would start a coordinator that is not running.
    assert_eq!(gate.message("coord-private").await, StatusCode::CONFLICT);

    // With the rule cleared the message reaches the backend, which has no such chat here.
    gate.policy("private", json!({"max_privacy": null})).await;
    assert_eq!(gate.message("coord-private").await, StatusCode::NOT_FOUND);

    // Send back restarts an agent, so a space tightened since the task was added refuses it.
    gate.set_status(&errored, Status::Ready).await;
    gate.policy("open", json!({"max_privacy": "local_only"}))
        .await;
    let reply = handle_post_task_send_back_with(
        &gate.api,
        &gate.access,
        &errored,
        Ok(SendBackTaskBody::default()),
    )
    .await;
    assert_eq!(read(reply).await.0, StatusCode::CONFLICT);
    gate.policy("open", json!({"max_privacy": null})).await;

    // Routes that no rule lets through start nothing, rather than the backend's own default.
    gate.fake.set_applies_routing_plan(true);
    gate.policy("open", json!({"min_effort": "max"})).await;
    let before = gate.fake.added_plans().len();
    let (status, body) = gate.add("open", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(gate.fake.added_plans().len(), before);
    gate.policy("open", json!({"min_effort": null})).await;

    // Space rules change one field at a time, and only `null` clears one.
    let rules = gate.policy("open", json!({"min_effort": "low"})).await;
    assert_eq!(rules["min_effort"], "low");
    let rules = gate
        .policy("open", json!({"learn_facts": true, "pin_effort": "high"}))
        .await;
    assert_eq!(rules["min_effort"], "low");
    assert_eq!(rules["pin_effort"], "high");
    let rules = gate.policy("open", json!({"min_effort": null})).await;
    assert_eq!(rules["min_effort"], Value::Null);
    assert_eq!(rules["pin_effort"], "high");
    assert_eq!(gate.overview_routing("open").await, rules);
    assert_eq!(
        gate.overview_routing("pinned").await["pin_provider"],
        ANTHROPIC
    );
    for bad in [
        json!({}),
        json!({"max_privacy": "public"}),
        json!({"pin_provider": ""}),
        json!({"min_effort": "low", "surprise": 1}),
    ] {
        let (status, body) = gate.put("open", bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let (status, _) = gate.put("nowhere", json!({"min_effort": "low"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A module's model call records how it went.
    let (addr, _, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        json!({
            "choices": [{"message": {"role": "assistant", "content": "ok"}}],
            "usage": {"prompt_tokens": 7, "completion_tokens": 5}
        }),
    );
    gate.root
        .execute("DELETE FROM app.ai_provider_configs", &[])
        .await
        .unwrap();
    // An account with no AI provider is not refused.
    assert_eq!(gate.message("coord-private").await, StatusCode::NOT_FOUND);
    let local = Uuid::new_v4();
    gate.root
        .execute(
            "INSERT INTO app.ai_provider_configs \
               (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
                auth_method, purpose, status) \
             VALUES ($1, $2, 'openai-compatible', 'Local', $3, $4, 'api_key', 'assistant', \
                     'active')",
            &[&local, &gate.owner, &format!("http://{addr}/v1"), &sealed],
        )
        .await
        .unwrap();
    gate.root
        .execute(
            "INSERT INTO app.ai_configured_models \
               (id, provider_config_id, owner_user_id, provider_model_id, display_name, \
                capabilities, status, tier) \
             VALUES ($1, $2, $3, 'local-m', 'Local', ARRAY['summarization'], 'active', 'economy')",
            &[&Uuid::new_v4(), &local, &gate.owner],
        )
        .await
        .unwrap();
    let store = AiStore::new(app_db, Some(cipher));
    let (_, done) = store
        .generate_background(
            Actor::from_authenticated_session(gate.owner, Uuid::new_v4()),
            Capability::Summarization,
            Tier::Economy,
            &[Turn {
                role: TurnRole::User,
                content: "sum".into(),
            }],
            64,
        )
        .await;
    done.expect("the local model answers");
    let row = gate
        .root
        .query_one(
            "SELECT outcome, tokens FROM app.ai_task_outcomes \
             WHERE owner_user_id = $1 AND route_id = $2",
            &[&gate.owner, &local],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "ok");
    assert_eq!(row.get::<_, Option<i64>>(1), Some(12));
}
