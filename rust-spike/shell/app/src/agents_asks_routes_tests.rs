use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use axum::body::to_bytes;
use axum::http::Method;
use axum::routing::post;
use axum::{Json, Router};
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::{AgentBackend, AskQuestion, ChatKey, ChoiceNote, Machine, MAX_TEXT_CHARS};
use moss_module_host::manifest::{BlockedReason, RouteChatClass, RouteContentOrigin};
use portability::secrets::Env;
use safety_core::auth::SessionCookies;
use safety_core::db::{Database, RuntimeRole};
use safety_core::http::Platform;
use safety_core::origin::TrustedOrigins;
use safety_core::secret::SecretCipher;
use uuid::Uuid;

use super::*;
use crate::app_actions::{execute_call_action, AppActionCaller};
use crate::route_catalog_shell::build_shipping_catalog;

struct MemoryEnv {
    owner: Uuid,
    fake: Arc<FakeBackend>,
    logs: Mutex<Vec<(String, Value)>>,
}

#[async_trait::async_trait]
impl TaskRouteEnv for MemoryEnv {
    async fn linked_owner(&self, _access: &AccessContext) -> Result<Option<Uuid>, Response> {
        Ok(Some(self.owner))
    }

    async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
        Some(self.fake.clone())
    }

    async fn log_event(&self, _access: &AccessContext, action: &str, metadata: Value) {
        self.logs
            .lock()
            .unwrap()
            .push((action.to_owned(), metadata));
    }
}

fn space(id: &str, coordinator: &str, status: CoordinatorStatus) -> Space {
    Space {
        id: SpaceId(id.into()),
        name: id.to_uppercase(),
        machine: "m:local".into(),
        coordinator: Some(ChatKey(coordinator.into())),
        folder: None,
        coordinator_running: true,
        autopilot: false,
        status,
    }
}

fn task(reference: &str, status: Status) -> Task {
    Task {
        reference: reference.into(),
        title: format!("Title of {reference}"),
        space: SpaceId("alpha".into()),
        status,
        status_line: None,
        progress: None,
        needs: None,
        chat: Some(ChatKey(format!("{reference}/worker"))),
        updated_at: None,
        done_at: None,
        agent_running: false,
        summary: None,
    }
}

fn ask(id: &str, chat: &str, kind: AskKind) -> Ask {
    Ask {
        id: id.into(),
        chat: ChatKey(chat.into()),
        task: None,
        at: None,
        kind,
        text: format!("Request {id}"),
        questions: vec![],
        cut: false,
        window_only: false,
    }
}

fn sample_asks() -> Vec<Ask> {
    let question = |text: &str| AskQuestion {
        text: text.into(),
        choices: vec!["Yes".into(), "No".into()],
        notes: vec![
            ChoiceNote {
                description: "Goes ahead".into(),
                recommended: true,
            },
            ChoiceNote {
                description: String::new(),
                recommended: false,
            },
        ],
        many: false,
    };
    let mut two = ask("m/term.2.2", "AL-1/worker", AskKind::Question);
    two.task = Some("AL-1".into());
    two.questions = vec![question("First?"), question("Second?")];
    let mut cut = ask("cut.1.1", "p:alpha", AskKind::Permission);
    cut.cut = true;
    let mut window = ask("window.1.1", "p:alpha", AskKind::Question);
    window.questions = vec![question("Which?")];
    window.window_only = true;
    vec![
        ask("perm.1.1", "p:alpha", AskKind::Permission),
        two,
        ask("plan.1.1", "p:alpha", AskKind::Plan),
        ask("secret:p:alpha:TOKEN", "p:alpha", AskKind::Secret),
        cut,
        window,
        ask("stray.1.1", "p:nowhere", AskKind::Permission),
    ]
}

/// The fake takes any answer unchecked, so only the route's own guards can refuse one.
fn env() -> (MemoryEnv, AccessContext) {
    let owner = Uuid::new_v4();
    let overview = Overview {
        machines: vec![Machine {
            id: "m:local".into(),
            label: "This server".into(),
            online: true,
        }],
        spaces: vec![
            space("alpha", "p:alpha", CoordinatorStatus::Idle),
            space("beta", "p:beta", CoordinatorStatus::NeedsYou),
        ],
        tasks: vec![
            task("AL-1", Status::Working),
            task("AL-3", Status::NeedsYou),
        ],
        artifacts: vec![],
    };
    let fake = Arc::new(FakeBackend::new(OwnerId(owner), overview, vec![]));
    fake.set_asks(sample_asks());
    fake.accept_any_answer();
    let env = MemoryEnv {
        owner,
        fake,
        logs: Mutex::new(Vec::new()),
    };
    (env, AccessContext::new(owner, "phase5-owner"))
}

async fn read_json(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn answer(
    env: &MemoryEnv,
    who: &AccessContext,
    id: &str,
    body: Value,
) -> (StatusCode, Value) {
    let bytes = serde_json::to_vec(&body).unwrap();
    read_json(handle_post_ask_answer_with(env, who, id, &bytes).await).await
}

/// Asserts a refusal and that nothing reached the backend.
async fn refused(id: &str, body: Value, status: StatusCode, message: &str) {
    let (env, me) = env();
    let (got, reply) = answer(&env, &me, id, body.clone()).await;
    assert_eq!(got, status, "{id} {body}");
    assert_eq!(reply["error"], message, "{id} {body}");
    assert!(env.fake.answered_asks().is_empty(), "{id} {body}");
    assert!(env.logs.lock().unwrap().is_empty());
}

fn answers(list: Value) -> Value {
    json!({ "decision": "answers", "answers": list })
}

#[tokio::test]
async fn control_1_an_unoffered_choice_is_refused() {
    refused(
        "m/term.2.2",
        answers(json!([{ "picked": [0] }, { "picked": [2] }])),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Choice was not offered.",
    )
    .await;
    refused(
        "perm.1.1",
        json!({ "decision": "choice_2" }),
        StatusCode::BAD_REQUEST,
        "Invalid request body",
    )
    .await;
    // Always allow is refused with 403 drive_required (B2 spec §5.4).
    let (env_aa, me_aa) = env();
    let (got, reply) = answer(
        &env_aa,
        &me_aa,
        "perm.1.1",
        json!({ "decision": "always_allow" }),
    )
    .await;
    assert_eq!(got, StatusCode::FORBIDDEN);
    assert_eq!(reply["code"], "drive_required");
    assert_eq!(reply["level"], "talk");
    assert!(env_aa.fake.answered_asks().is_empty());
    assert!(env_aa.logs.lock().unwrap().is_empty());
    refused(
        "perm.1.1",
        json!({ "decision": "allow", "always": true }),
        StatusCode::BAD_REQUEST,
        "Invalid request body",
    )
    .await;
}

#[tokio::test]
async fn control_2_a_missing_answer_is_refused() {
    refused(
        "m/term.2.2",
        answers(json!([{ "picked": [0] }])),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Answer every question on the card.",
    )
    .await;
    refused(
        "m/term.2.2",
        answers(json!([{ "picked": [0] }, {}])),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Pick at least one offered choice.",
    )
    .await;
    refused(
        "m/term.2.2",
        answers(json!([{ "picked": [0] }, { "typed": "  " }])),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Answer text is required.",
    )
    .await;
    refused(
        "plan.1.1",
        json!({ "decision": "keep_planning", "note": " " }),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Keep planning requires a note.",
    )
    .await;
}

#[tokio::test]
async fn control_3_an_answer_over_4000_characters_is_refused() {
    let long = "a".repeat(MAX_TEXT_CHARS + 1);
    refused(
        "m/term.2.2",
        answers(json!([{ "picked": [0] }, { "typed": long }])),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Answer must be at most 4000 characters.",
    )
    .await;
    refused(
        "plan.1.1",
        json!({ "decision": "keep_planning", "note": long }),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Note must be at most 4000 characters.",
    )
    .await;

    // The service counts an emoji as two characters.
    let wide = "\u{1F600}".repeat(MAX_TEXT_CHARS / 2 + 1);
    refused(
        "plan.1.1",
        json!({ "decision": "keep_planning", "note": wide }),
        StatusCode::UNPROCESSABLE_ENTITY,
        "Note must be at most 4000 characters.",
    )
    .await;

    let (env, me) = env();
    let fits = "é".repeat(MAX_TEXT_CHARS);
    let (status, _) = answer(
        &env,
        &me,
        "m/term.2.2",
        answers(json!([{ "picked": [1] }, { "typed": fits }])),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(env.fake.answered_asks().len(), 1);
}

#[tokio::test]
async fn control_4_a_secret_request_is_refused() {
    for body in [
        json!({ "decision": "allow" }),
        answers(json!([{ "typed": "not-a-real-secret" }])),
    ] {
        refused(
            "secret:p:alpha:TOKEN",
            body,
            StatusCode::UNPROCESSABLE_ENTITY,
            "Secret requests cannot be answered here.",
        )
        .await;
    }
}

#[tokio::test]
async fn a_cut_short_or_window_only_request_is_left_to_herdr() {
    refused(
        "cut.1.1",
        json!({ "decision": "allow" }),
        StatusCode::UNPROCESSABLE_ENTITY,
        "The request is cut short and cannot be approved here.",
    )
    .await;
    refused(
        "window.1.1",
        answers(json!([{ "picked": [0] }])),
        StatusCode::UNPROCESSABLE_ENTITY,
        "This request can only be answered in its terminal.",
    )
    .await;
    refused(
        "stray.1.1",
        json!({ "decision": "allow" }),
        StatusCode::NOT_FOUND,
        "The agent that asked is no longer listed",
    )
    .await;
    let (env, me) = env();
    let (status, _) = answer(&env, &me, "cut.1.1", json!({ "decision": "deny" })).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn control_5_a_second_answer_is_refused() {
    let (env, me) = env();
    let (first, _) = answer(&env, &me, "perm.1.1", json!({ "decision": "allow" })).await;
    let (second, reply) = answer(&env, &me, "perm.1.1", json!({ "decision": "deny" })).await;
    assert_eq!(first, StatusCode::OK);
    assert_eq!(second, StatusCode::CONFLICT);
    assert_eq!(reply["error"], "Already answered.");
    assert_eq!(
        env.fake.answered_asks(),
        vec![("perm.1.1".to_string(), AskAnswer::Allow)]
    );
    assert_eq!(
        env.logs.lock().unwrap().clone(),
        vec![(
            AGENTS_ASK_ANSWER.to_string(),
            json!({ "ask_id": "perm.1.1", "decision": "allow" })
        )]
    );
}

#[tokio::test]
async fn a_late_lost_or_refused_answer_is_reported_and_not_repeated() {
    // The list still shows a request that was answered a moment ago.
    for (error, status, message) in [
        (BackendError::NotFound, StatusCode::CONFLICT, ANSWERED_REPLY),
        (
            BackendError::Uncertain,
            StatusCode::GATEWAY_TIMEOUT,
            UNCERTAIN_REPLY,
        ),
        (
            BackendError::Refused("private service text".into()),
            StatusCode::UNPROCESSABLE_ENTITY,
            REFUSED_REPLY,
        ),
    ] {
        let (env, me) = env();
        env.fake.fail_next(error);
        let (got, reply) = answer(&env, &me, "perm.1.1", json!({ "decision": "allow" })).await;
        assert_eq!(got, status);
        assert_eq!(reply["error"], message);
        assert!(env.fake.answered_asks().is_empty(), "no second try");
        assert!(env.logs.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn control_7_another_account_gets_403() {
    let (env, _) = env();
    let other = AccessContext::new(Uuid::new_v4(), "phase5-other");
    let (status, reply) = read_json(handle_get_asks_with(&env, &other).await).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(reply.get("asks").is_none());
    for body in [&br#"{"decision":"allow"}"#[..], b"not json"] {
        let response = handle_post_ask_answer_with(&env, &other, "perm.1.1", body).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    assert!(env.fake.answered_asks().is_empty());
}

#[tokio::test]
async fn the_list_places_each_request_and_names_who_waits_without_one() {
    let (env, me) = env();
    let (status, body) = read_json(handle_get_asks_with(&env, &me).await).await;
    assert_eq!(status, StatusCode::OK);
    let asks = body["asks"].as_array().unwrap();
    let ids: Vec<&str> = asks.iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        [
            "perm.1.1",
            "m/term.2.2",
            "plan.1.1",
            "secret:p:alpha:TOKEN",
            "cut.1.1",
            "window.1.1"
        ]
    );
    assert_eq!(asks[0]["space_name"], "ALPHA");
    assert_eq!(asks[1]["coordinator"], "p:alpha");
    assert_eq!(asks[0]["task"], Value::Null);
    assert_eq!(asks[0]["answerable"], true);
    assert_eq!(asks[1]["task"], "AL-1");
    assert_eq!(asks[1]["questions"][1]["text"], "Second?");
    let note = &asks[1]["questions"][0]["notes"][0];
    assert_eq!(note["description"], "Goes ahead");
    assert_eq!(note["recommended"], true);
    assert_eq!(asks[3]["answerable"], false);
    assert_eq!(asks[4]["cut"], true);
    assert_eq!(asks[5]["answerable"], false);
    assert_eq!(
        body["waiting"],
        json!([
            { "coordinator": "p:alpha", "task": "AL-3" },
            { "coordinator": "p:beta", "task": null },
        ])
    );
}

/// Ask ids can hold `/` and `:`, so the screen sends them percent-encoded as one segment.
#[tokio::test]
async fn an_encoded_ask_id_reaches_the_handler_whole() {
    let seen = Arc::new(Mutex::new(String::new()));
    let kept = seen.clone();
    let router = Router::new().route(
        "/api/agents/asks/{id}/answer",
        post(move |Path(id): Path<String>| async move {
            *kept.lock().unwrap() = id;
        }),
    );
    let request = axum::http::Request::post("/api/agents/asks/m%2Fterm.2.2/answer")
        .body(axum::body::Body::empty())
        .unwrap();
    tower::ServiceExt::oneshot(router, request).await.unwrap();
    assert_eq!(*seen.lock().unwrap(), "m/term.2.2");
}

#[tokio::test]
async fn control_8_app_call_action_cannot_answer() {
    let catalog = build_shipping_catalog().expect("shipping catalog");
    let (read, _) = catalog
        .match_request(&Method::GET, "/api/agents/asks")
        .expect("GET /api/agents/asks in catalog");
    assert_eq!(read.class, RouteChatClass::Read);
    assert_eq!(read.content, RouteContentOrigin::Outside);
    let path = "/api/agents/asks/perm.1.1/answer";
    let (write, _) = catalog
        .match_request(&Method::POST, path)
        .expect("answer route in catalog");
    assert_eq!(write.class, RouteChatClass::Blocked);
    assert_eq!(write.blocked_because, Some(BlockedReason::SelfAuthority));

    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let front_door = Router::new().route(
        "/api/agents/asks/{id}/answer",
        post(move || async move {
            counted.fetch_add(1, Ordering::SeqCst);
            Json(json!({ "answered": true }))
        }),
    );
    let pool = |role| Database::unconnected("postgres://nobody@127.0.0.1:1/none", role);
    let mut raw_env = Env::new();
    raw_env.insert("NODE_ENV".into(), "test".into());
    let platform = Arc::new(Platform {
        app: pool(RuntimeRole::App),
        auth: pool(RuntimeRole::Auth),
        sessions: SessionCookies::from_env(&raw_env).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
        act_as: Default::default(),
    });
    let lock = Arc::new(std::sync::OnceLock::new());
    let _ = lock.set(front_door);
    let caller = AppActionCaller {
        catalog: Arc::new(std::sync::RwLock::new(catalog)),
        source_pack: None,
        front_door: lock,
        local_origin: "https://localhost:4466".to_owned(),
        local_authority: "localhost:4466".to_owned(),
        platform,
        modules: Arc::new(Mutex::new(None)),
    };
    let outcome = execute_call_action(
        &caller,
        &AccessContext::new(Uuid::new_v4(), "phase5-call-action"),
        Uuid::new_v4(),
        "turn-phase5",
        &json!({ "method": "POST", "path": path, "body": { "decision": "allow" } }),
        false,
    )
    .await
    .expect_err("app_callAction must refuse to answer");
    assert_eq!(outcome["error"], "blocked_action");
    assert_eq!(outcome["reason"], "self_authority");
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}
