//! Approved devices Phase 3 security tests (B2 spec §9.2 rows 10 to 14, 16 and 17) on real
//! PostgreSQL through the real network front door and shell router. Run through
//! `scripts/run-gate.sh` (`pnpm test:rust-devices-gate`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::SystemTime;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::Router;
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::{
    AgentBackend, Artifact, Ask, AskKind, BackendError, Chat, ChatKey, CoordinatorStatus, Machine,
    Message, MessageKind, Overview, OwnerId, Recipe, RecipeBlock, Sender, Space, SpaceId, Status,
    Task,
};
use moss_platform_jobs::Queue;
use portability::password::hash_password;
use portability::secrets::Env;
use safety_core::access::AccessContext;
use safety_core::act_as::{GrantClaim, InternalFrontDoorMark, ACT_AS_HEADER, DEFAULT_GRANT_TTL};
use safety_core::auth::SessionCookies;
use safety_core::db::{DataContext, Database, RuntimeRole};
use safety_core::http::Platform;
use safety_core::origin::TrustedOrigins;
use safety_core::secret::SecretCipher;
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;
use uuid::Uuid;

use crate::agents_backend::{AgentBackendHolder, BackendConnector};
use crate::app_actions::{execute_call_action, AppActionCaller};
use crate::route_catalog::normalize_pattern;
use crate::route_catalog_shell::{build_shipping_catalog, declared_shell_routes};
use crate::{activity_settings, device_routes, shell_routes, Accounts, HOST_JOBS};

const LOCAL: &str = "https://localhost:4466";
const ORIGIN: &str = "https://moss.example:4466";
const PASSWORD: &str = "a-long-gate-password";
const FIREFOX: &str = "Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0";
const PHONE: &str = "Mozilla/5.0 (Linux; Android 15) Chrome/140.0 MossAndroid/1.0";

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

struct StaticConnector(Arc<FakeBackend>);

#[async_trait::async_trait]
impl BackendConnector for StaticConnector {
    async fn connect(&self, _owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        Ok(self.0.clone())
    }
}

fn sample_fake(owner: Uuid) -> Arc<FakeBackend> {
    let overview = Overview {
        machines: vec![Machine {
            id: "m:local".into(),
            label: "This server".into(),
            online: true,
        }],
        spaces: vec![Space {
            id: SpaceId("alpha".into()),
            name: "Alpha Space".into(),
            machine: "m:local".into(),
            coordinator: Some(ChatKey("p:alpha".into())),
            folder: Some(PathBuf::from("/tmp/alpha")),
            coordinator_running: true,
            autopilot: false,
            status: CoordinatorStatus::Idle,
        }],
        tasks: vec![
            Task {
                reference: "AL-1".into(),
                title: "Ready task".into(),
                space: SpaceId("alpha".into()),
                status: Status::Ready,
                status_line: None,
                progress: None,
                needs: None,
                chat: Some(ChatKey("AL-1/worker".into())),
                updated_at: Some(SystemTime::now()),
                done_at: None,
                agent_running: false,
                summary: None,
            },
            Task {
                reference: "AL-2".into(),
                title: "Second ready task".into(),
                space: SpaceId("alpha".into()),
                status: Status::Ready,
                status_line: None,
                progress: None,
                needs: None,
                chat: Some(ChatKey("AL-2/worker".into())),
                updated_at: Some(SystemTime::now()),
                done_at: None,
                agent_running: false,
                summary: None,
            },
            Task {
                reference: "AL-3".into(),
                title: "Working task".into(),
                space: SpaceId("alpha".into()),
                status: Status::Working,
                status_line: Some("Coding".into()),
                progress: Some(50),
                needs: None,
                chat: Some(ChatKey("AL-3/worker".into())),
                updated_at: Some(SystemTime::now()),
                done_at: None,
                agent_running: true,
                summary: None,
            },
        ],
        artifacts: vec![Artifact {
            id: "proof-1".into(),
            title: "AL-1 proof".into(),
            space: SpaceId("alpha".into()),
            at: SystemTime::UNIX_EPOCH,
            by: "worker".into(),
            version: 1,
            machine: None,
        }],
    };
    let chats = vec![
        Chat {
            key: ChatKey("p:alpha".into()),
            program: Some("claude".into()),
            messages: vec![Message {
                id: "m1".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Ready.".into(),
                at: Some(SystemTime::now()),
                settled: true,
            }],
            working: true,
            finished: false,
        },
        Chat {
            key: ChatKey("AL-3/worker".into()),
            program: Some("codex".into()),
            messages: vec![],
            working: true,
            finished: false,
        },
    ];
    let fake = Arc::new(FakeBackend::new(OwnerId(owner), overview, chats));
    fake.set_recipe(
        "proof-1",
        1,
        Recipe {
            version: 1,
            blocks: Vec::<RecipeBlock>::new(),
        },
    );
    fake.set_asks(vec![Ask {
        id: "perm.1.1".into(),
        chat: ChatKey("p:alpha".into()),
        task: None,
        at: None,
        kind: AskKind::Permission,
        text: "Run cargo test".into(),
        questions: vec![],
        cut: false,
        window_only: false,
    }]);
    fake
}

fn trusted_origins() -> TrustedOrigins {
    let mut vars = Env::new();
    vars.insert("JARVIS_AUTH_BASE_URL".into(), LOCAL.into());
    vars.insert(
        "JARVIS_AUTH_TRUSTED_ORIGINS".into(),
        format!("{LOCAL},{ORIGIN}"),
    );
    TrustedOrigins::from_env(&vars, 4466).unwrap()
}

fn peer() -> SocketAddr {
    static NEXT: AtomicU16 = AtomicU16::new(1);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let [high, low] = n.to_be_bytes();
    SocketAddr::from(([10, 2, high, low], 42000))
}

#[derive(Clone)]
struct Browser {
    jar: BTreeMap<String, String>,
    agent: &'static str,
    bearer: Option<String>,
}

impl Browser {
    fn new(agent: &'static str) -> Self {
        Self {
            jar: BTreeMap::new(),
            agent,
            bearer: None,
        }
    }

    fn cookie(&self) -> String {
        let pairs: Vec<String> = self.jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        pairs.join("; ")
    }

    fn without(&self, name: &str) -> Self {
        let mut copy = self.clone();
        copy.jar.remove(name);
        copy
    }
}

struct Gate {
    root: Client,
    platform: Arc<Platform>,
    app: Router,
    caller: AppActionCaller,
    fake: Arc<FakeBackend>,
    owner: Uuid,
    owner_email: String,
}

async fn gate(linked: bool) -> Gate {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let has_queue: bool = root
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !has_queue {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
    // Reset link and import runs so each gate test starts from a clean instance state.
    root.execute("DELETE FROM app.agent_links", &[])
        .await
        .unwrap();
    root.execute("DELETE FROM app.agent_import_runs", &[])
        .await
        .unwrap();

    if HOST_JOBS.get().is_none() {
        static HOST_JOBS_RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        let rt = HOST_JOBS_RT.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap()
        });
        let url = env("JS48_APP_URL");
        let producer = rt
            .spawn(async move {
                Arc::new(
                    Queue::connect(
                        &url,
                        moss_platform_jobs::Role::Producer,
                        moss_host_jobs::queue_specs(),
                    )
                    .await
                    .unwrap(),
                )
            })
            .await
            .unwrap();
        let _ = HOST_JOBS.set(producer);
    }

    let owner = Uuid::new_v4();
    let owner_email = format!("access-{owner}@example.test");
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) \
         VALUES($1,$2,'Access Owner',true,'active')",
        &[&owner, &owner_email],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.auth_accounts \
           (id,account_id,provider_id,user_id,password,created_at,updated_at) \
         VALUES($1,$2,'credential',$3,$4,now(),now())",
        &[
            &Uuid::new_v4(),
            &owner.to_string(),
            &owner,
            &hash_password(PASSWORD),
        ],
    )
    .await
    .unwrap();

    let mut vars = Env::new();
    vars.insert("NODE_ENV".into(), "test".into());
    let platform = Arc::new(Platform {
        app: Database::connect(&env("JS48_APP_URL"), 6, RuntimeRole::App)
            .await
            .unwrap(),
        auth: Database::connect(&env("JS48_AUTH_URL"), 4, RuntimeRole::Auth)
            .await
            .unwrap(),
        sessions: SessionCookies::from_env(&vars).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: trusted_origins(),
        act_as: Default::default(),
    });
    let fake = sample_fake(owner);
    let backend_holder =
        AgentBackendHolder::with_connector(Arc::new(StaticConnector(fake.clone())));
    if linked {
        backend_holder.set(fake.clone()).await;
        root.execute(
            "INSERT INTO app.agent_links (owner_user_id, backend, backend_version) \
             VALUES ($1, 'herdr-service', '1.0.0')",
            &[&owner],
        )
        .await
        .unwrap();
        root.execute(
            "INSERT INTO app.agent_spaces (owner_user_id, space_id, name) \
             VALUES ($1, 'alpha', 'Alpha Space') ON CONFLICT DO NOTHING",
            &[&owner],
        )
        .await
        .unwrap();
    }

    let front_door_slot = Arc::new(OnceLock::new());
    let caller = AppActionCaller {
        catalog: Arc::new(RwLock::new(build_shipping_catalog().unwrap())),
        source_pack: None,
        front_door: front_door_slot.clone(),
        local_origin: LOCAL.into(),
        local_authority: LOCAL.trim_start_matches("https://").into(),
        platform: platform.clone(),
        modules: Arc::new(Mutex::new(None)),
    };
    let accounts = Arc::new(Accounts {
        attachments: None,
        platform: platform.clone(),
        agents: backend_holder.clone(),
        app_actions: caller.clone(),
        can_install_modules: false,
        module_admin: None,
        runner: None,
        modules: Arc::new(Mutex::new(None)),
        data: Mutex::new(std::collections::HashMap::new()),
    });

    let private = shell_routes::router(accounts, PathBuf::from("."))
        .merge(device_routes::routes(platform.clone(), None))
        .merge(activity_settings::routes(
            platform.clone(),
            Some(backend_holder),
        ));
    let config = moss_network::config::Config {
        listen: "127.0.0.1:4466".parse().unwrap(),
        origins: vec![LOCAL.into(), ORIGIN.into()],
        sharing: true,
        redirect_plain_http: false,
        certificate: PathBuf::from("cert.pem"),
        private_key: PathBuf::from("key.pem"),
        credentials: PathBuf::from("creds.json"),
    };
    let network =
        moss_network::web::Network::new(platform.clone(), config, PathBuf::from("network.json"))
            .unwrap();
    let app = moss_network::web::router(network, private, PathBuf::from("."));
    let _ = front_door_slot.set(app.clone());
    Gate {
        root,
        platform,
        app,
        caller,
        fake,
        owner,
        owner_email,
    }
}

impl Gate {
    async fn send(
        &self,
        browser: &mut Browser,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("host", ORIGIN.trim_start_matches("https://"))
            .header("origin", ORIGIN)
            .header("user-agent", browser.agent)
            .header("content-type", "application/json");
        if !browser.jar.is_empty() {
            request = request.header("cookie", browser.cookie());
        }
        if let Some(token) = &browser.bearer {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let mut request = request
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(peer()));
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        for header in response.headers().get_all("set-cookie") {
            let pair = header.to_str().unwrap().split(';').next().unwrap();
            let (name, value) = pair.split_once('=').unwrap();
            if value.is_empty() {
                browser.jar.remove(name);
            } else {
                browser.jar.insert(name.into(), value.into());
            }
        }
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn sign_in(&self, browser: &mut Browser, email: &str) {
        let body = json!({ "email": email, "password": PASSWORD });
        let (status, reply) = self
            .send(browser, "POST", "/api/auth/sign-in/email", Some(body))
            .await;
        assert_eq!(status, 200, "sign-in: {reply}");
    }

    /// First approved browser for the owner, plus its `approved_devices.id`.
    async fn approved_browser(&self) -> (Browser, Uuid) {
        let mut browser = Browser::new(FIREFOX);
        self.sign_in(&mut browser, &self.owner_email).await;
        let (status, reply) = self
            .send(&mut browser, "POST", "/api/me/devices/request", None)
            .await;
        assert_eq!(status, 200, "first device request: {reply}");
        assert_eq!(reply["state"], "approved", "{reply}");
        let id = Uuid::parse_str(reply["id"].as_str().unwrap()).unwrap();
        (browser, id)
    }

    async fn look_browser(&self) -> Browser {
        let mut browser = Browser::new(PHONE);
        self.sign_in(&mut browser, &self.owner_email).await;
        browser
    }

    async fn person(&self, admin: bool) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let email = format!("other-{id}@example.test");
        self.root
            .execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin,status) \
                 VALUES($1,$2,$3,$4,'active')",
                &[&id, &email, &format!("Other {id}"), &admin],
            )
            .await
            .unwrap();
        self.root
            .execute(
                "INSERT INTO app.auth_accounts \
                   (id,account_id,provider_id,user_id,password,created_at,updated_at) \
                 VALUES($1,$2,'credential',$3,$4,now(),now())",
                &[
                    &Uuid::new_v4(),
                    &id.to_string(),
                    &id,
                    &hash_password(PASSWORD),
                ],
            )
            .await
            .unwrap();
        (id, email)
    }

    async fn action_rows(&self, user: Uuid) -> Vec<(String, Option<String>, Option<Uuid>, String)> {
        self.root
            .query(
                "SELECT action, target_ref, device_id, outcome FROM app.agent_action_log \
                  WHERE owner_user_id = $1 ORDER BY at ASC, id ASC",
                &[&user],
            )
            .await
            .unwrap()
            .iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
            .collect()
    }
}

/// Every non-GET `/api/agents/` route declared in the shell route catalog.
fn catalog_agent_writes() -> Vec<(String, String)> {
    let writes: Vec<(String, String)> = declared_shell_routes()
        .into_iter()
        .filter(|r| {
            let pat = normalize_pattern(r.pattern);
            (pat == "/api/agents" || pat.starts_with("/api/agents/"))
                && !matches!(r.method, "GET" | "HEAD")
        })
        .map(|r| (r.method.to_owned(), normalize_pattern(r.pattern)))
        .collect();
    assert!(
        !writes.is_empty(),
        "route catalog must list agent write routes"
    );
    writes
}

/// Concrete sample path, valid JSON body, and expected `agent_action_log.action` for every
/// non-GET `/api/agents/` route in the catalog. Panics if a new write route is added without a
/// sample, so rows 10 and 17 never silently skip it.
fn sample_agent_write(method: &str, pattern: &str) -> (&'static str, Option<Value>, &'static str) {
    match (method, pattern) {
        ("POST", "/api/agents/link") => ("/api/agents/link", None, "link"),
        ("PUT", "/api/agents/spaces/{id}") => (
            "/api/agents/spaces/alpha",
            Some(json!({ "learn_facts": true })),
            "space_settings",
        ),
        ("POST", "/api/agents/spaces/{id}/tasks") => (
            "/api/agents/spaces/alpha/tasks",
            Some(json!({ "title": "Gate sample task", "brief": "Check log" })),
            "task_add",
        ),
        ("POST", "/api/agents/chats/{key}/send") => (
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": "Gate hello" })),
            "send",
        ),
        ("POST", "/api/agents/chats/{key}/stop") => {
            ("/api/agents/chats/p%3Aalpha/stop", None, "stop")
        }
        ("POST", "/api/agents/tasks/{task_ref}/change") => (
            "/api/agents/tasks/AL-3/change",
            Some(json!({ "kind": "note", "text": "Gate note" })),
            "task_change",
        ),
        ("PUT", "/api/agents/spaces/{id}/autopilot") => (
            "/api/agents/spaces/alpha/autopilot",
            Some(json!({ "on": true })),
            "autopilot",
        ),
        ("POST", "/api/agents/tasks/{task_ref}/accept") => (
            "/api/agents/tasks/AL-1/accept",
            Some(json!({ "comment": "Looks good" })),
            "task_accept",
        ),
        ("POST", "/api/agents/tasks/{task_ref}/send-back") => (
            "/api/agents/tasks/AL-2/send-back",
            Some(json!({ "comment": "Please check" })),
            "task_send_back",
        ),
        ("POST", "/api/agents/artifacts/{id}/versions/{v}/reply") => (
            "/api/agents/artifacts/proof-1/versions/1/reply",
            Some(json!({ "text": "Looks right" })),
            "artifact_reply",
        ),
        ("POST", "/api/agents/asks/{id}/answer") => (
            "/api/agents/asks/perm.1.1/answer",
            Some(json!({ "decision": "allow" })),
            "answer_ask",
        ),
        ("POST", "/api/agents/import") => (
            "/api/agents/import",
            Some(json!({ "import_notes": false })),
            "import_start",
        ),
        ("POST", "/api/agents/import/pause") => ("/api/agents/import/pause", None, "import_pause"),
        ("POST", "/api/agents/import/resume") => {
            ("/api/agents/import/resume", None, "import_resume")
        }
        ("DELETE", "/api/agents/tasks/{task_ref}") => (
            "/api/agents/tasks/AL-1",
            Some(json!({ "confirmed": true })),
            "task_delete",
        ),
        ("DELETE", "/api/agents/artifacts/{id}") => (
            "/api/agents/artifacts/proof-1",
            Some(json!({ "confirmed": true })),
            "artifact_delete",
        ),
        _ => panic!(
            "missing sample body for catalog agent write {method} {pattern}; \
             add it to sample_agent_write in device_access_gate_tests.rs"
        ),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row10_look_refused_on_every_agent_write_in_catalog() {
    let gate = gate(true).await;
    let (mut talk, _) = gate.approved_browser().await;
    let mut look = gate.look_browser().await;

    // Reads pass for both Look and Talk and carry the right level.
    let (st, ov) = gate
        .send(&mut look, "GET", "/api/agents/overview", None)
        .await;
    assert_eq!(st, 200, "Look overview: {ov}");
    assert_eq!(ov["level"], "look");
    let (st, chat) = gate
        .send(&mut look, "GET", "/api/agents/chats/p%3Aalpha", None)
        .await;
    assert_eq!(st, 200, "Look chat: {chat}");
    assert_eq!(chat["level"], "look");
    assert_eq!(chat["can_send"], false);

    let (st, ov_talk) = gate
        .send(&mut talk, "GET", "/api/agents/overview", None)
        .await;
    assert_eq!(st, 200, "Talk overview: {ov_talk}");
    assert_eq!(ov_talk["level"], "talk");
    let (st, chat_talk) = gate
        .send(&mut talk, "GET", "/api/agents/chats/p%3Aalpha", None)
        .await;
    assert_eq!(st, 200, "Talk chat: {chat_talk}");
    assert_eq!(chat_talk["level"], "talk");
    assert_eq!(chat_talk["can_send"], true);

    // Every non-GET /api/agents/ entry in the route catalog is refused with device_approval_required.
    for (method, pattern) in catalog_agent_writes() {
        let (path, body, _) = sample_agent_write(&method, &pattern);
        let (status, reply) = gate.send(&mut look, &method, path, body).await;
        assert_eq!(
            status, 403,
            "Look reached {method} {pattern} ({path}): {reply}"
        );
        assert_eq!(
            reply["code"], "device_approval_required",
            "{method} {pattern}: {reply}"
        );
        assert_eq!(reply["level"], "look", "{method} {pattern}: {reply}");
    }
    assert!(gate.fake.sent().is_empty());
    assert!(gate.fake.answered_asks().is_empty());
    assert!(gate.fake.artifact_replies().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row11_cookie_session_and_bearer_combinations_are_look() {
    let gate = gate(true).await;
    let (talk, _) = gate.approved_browser().await;
    let other_session = gate.look_browser().await;

    // 1. Approved browser's session cookie without the device cookie.
    let mut no_device = talk.without("moss.device");
    // 2. Approved browser's device cookie with another live session of the same person.
    let mut wrong_session = other_session.clone();
    wrong_session.jar.insert(
        "moss.device".into(),
        talk.jar.get("moss.device").unwrap().clone(),
    );
    // 3. An older bearer token (Authorization: Bearer) with the approved device cookie.
    let legacy_session = Uuid::new_v4();
    gate.root
        .execute(
            "INSERT INTO app.auth_sessions (id, user_id, expires_at) \
             VALUES ($1, $2, now() + interval '1 hour')",
            &[&legacy_session, &gate.owner],
        )
        .await
        .unwrap();
    let mut bearer_with_device = Browser::new(FIREFOX);
    bearer_with_device.bearer = Some(legacy_session.to_string());
    bearer_with_device.jar.insert(
        "moss.device".into(),
        talk.jar.get("moss.device").unwrap().clone(),
    );

    for (label, browser) in [
        ("session without device cookie", &mut no_device),
        ("device cookie with another session", &mut wrong_session),
        ("bearer token with device cookie", &mut bearer_with_device),
    ] {
        let (st, ov) = gate
            .send(browser, "GET", "/api/agents/overview", None)
            .await;
        assert_eq!(st, 200, "{label} overview: {ov}");
        assert_eq!(ov["level"], "look", "{label} overview level: {ov}");

        let (st, reply) = gate
            .send(
                browser,
                "POST",
                "/api/agents/chats/p%3Aalpha/send",
                Some(json!({ "text": "Should fail" })),
            )
            .await;
        assert_eq!(st, 403, "{label} write: {reply}");
        assert_eq!(
            reply["code"], "device_approval_required",
            "{label}: {reply}"
        );
        assert_eq!(reply["level"], "look", "{label}: {reply}");
    }
    assert!(gate.fake.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row12_app_call_action_cannot_write_to_agents() {
    let gate = gate(true).await;
    let (talk, _) = gate.approved_browser().await;
    let access = AccessContext::new(gate.owner, "row12-call-action");

    // 1. Through execute_call_action, the catalog blocks agent writes under SelfAuthority.
    let err = execute_call_action(
        &gate.caller,
        &access,
        Uuid::new_v4(),
        "turn-row12",
        &json!({
            "method": "POST",
            "path": "/api/agents/chats/p%3Aalpha/send",
            "body": { "text": "From main Moss" }
        }),
        false,
    )
    .await
    .expect_err("app_callAction must block agent writes");
    assert_eq!(err["error"], "blocked_action");
    assert_eq!(err["reason"], "self_authority");

    // 2. Even if the catalog check is bypassed and a direct internal act-as grant hits the front
    //    door, guarded() strips cookies (and refuses Cookie + act-as), so device_access returns
    //    403 device_approval_required.
    let token = gate.platform.act_as.issue(
        GrantClaim {
            actor_user_id: gate.owner,
            thread_id: Uuid::new_v4(),
            turn_id: "turn-row12-direct".into(),
            method: axum::http::Method::POST,
            path: "/api/agents/chats/p%3Aalpha/send".into(),
        },
        DEFAULT_GRANT_TTL,
    );
    let mut request = Request::builder()
        .method("POST")
        .uri("/api/agents/chats/p%3Aalpha/send")
        .header("host", LOCAL.trim_start_matches("https://"))
        .header("origin", LOCAL)
        .header("content-type", "application/json")
        .header(ACT_AS_HEADER, token)
        .body(Body::from(
            json!({ "text": "Bypassed catalog" }).to_string(),
        ))
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 42001))));
    request.extensions_mut().insert(InternalFrontDoorMark);
    let response = gate.app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(status, 403, "direct act-as write must be refused: {body}");
    assert_eq!(body["code"], "device_approval_required", "{body}");

    // Combining act-as with an approved browser's cookies is refused at the front door (401).
    let token2 = gate.platform.act_as.issue(
        GrantClaim {
            actor_user_id: gate.owner,
            thread_id: Uuid::new_v4(),
            turn_id: "turn-row12-cookie".into(),
            method: axum::http::Method::POST,
            path: "/api/agents/chats/p%3Aalpha/send".into(),
        },
        DEFAULT_GRANT_TTL,
    );
    let mut request2 = Request::builder()
        .method("POST")
        .uri("/api/agents/chats/p%3Aalpha/send")
        .header("host", LOCAL.trim_start_matches("https://"))
        .header("origin", LOCAL)
        .header("content-type", "application/json")
        .header("cookie", talk.cookie())
        .header(ACT_AS_HEADER, token2)
        .body(Body::from(json!({ "text": "With cookies" }).to_string()))
        .unwrap();
    request2
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 42002))));
    request2.extensions_mut().insert(InternalFrontDoorMark);
    let response2 = gate.app.clone().oneshot(request2).await.unwrap();
    assert_eq!(response2.status().as_u16(), 401);
    assert!(gate.fake.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row13_revoked_device_with_live_session_gets_403() {
    let gate = gate(true).await;
    let (mut talk, device_id) = gate.approved_browser().await;

    let (st, _) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": "Before revoke" })),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(gate.fake.sent().len(), 1);

    // Revoke the row while leaving the session row alive.
    gate.root
        .execute(
            "UPDATE app.approved_devices SET state = 'revoked', revoked_at = now() WHERE id = $1",
            &[&device_id],
        )
        .await
        .unwrap();

    // Session is still signed in (GET works with level look), but write gets 403 immediately.
    let (st, ov) = gate
        .send(&mut talk, "GET", "/api/agents/overview", None)
        .await;
    assert_eq!(st, 200, "{ov}");
    assert_eq!(ov["level"], "look");

    let (st, reply) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": "After revoke" })),
        )
        .await;
    assert_eq!(st, 403, "{reply}");
    assert_eq!(reply["code"], "device_approval_required");
    assert_eq!(reply["level"], "look");
    assert_eq!(gate.fake.sent().len(), 1, "revoked device reached backend");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row14_always_allow_from_talk_gets_drive_required() {
    let gate = gate(true).await;
    let (mut talk, _) = gate.approved_browser().await;

    let before = gate.action_rows(gate.owner).await.len();
    let (st, reply) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/asks/perm.1.1/answer",
            Some(json!({ "decision": "always_allow" })),
        )
        .await;
    assert_eq!(st, 403, "always_allow must be refused: {reply}");
    assert_eq!(reply["code"], "drive_required", "{reply}");
    assert_eq!(reply["level"], "talk", "{reply}");
    assert!(
        gate.fake.answered_asks().is_empty(),
        "fake backend must record nothing for always_allow"
    );
    assert_eq!(gate.action_rows(gate.owner).await.len(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row16_log_failure_blocks_backend_rls_and_no_body_text() {
    let gate = gate(true).await;
    let (mut talk, device_id) = gate.approved_browser().await;
    let (other_id, other_email) = gate.person(true).await;
    let mut other_browser = Browser::new(FIREFOX);
    gate.sign_in(&mut other_browser, &other_email).await;

    // 1. When the log write fails, answer is 503 and backend is NOT called.
    gate.root
        .batch_execute(
            "CREATE OR REPLACE FUNCTION app.gate_fail_action_log() RETURNS trigger \
               LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'gate_log_fail'; END $$; \
             CREATE TRIGGER gate_fail_action_log BEFORE INSERT ON app.agent_action_log \
               FOR EACH ROW WHEN (NEW.action = 'send') \
               EXECUTE FUNCTION app.gate_fail_action_log();",
        )
        .await
        .unwrap();

    let (st, reply) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": "MUST_NOT_RUN_WHEN_LOG_FAILS" })),
        )
        .await;
    gate.root
        .batch_execute("DROP TRIGGER gate_fail_action_log ON app.agent_action_log")
        .await
        .unwrap();
    assert_eq!(st, 503, "log failure must return 503: {reply}");
    assert!(
        gate.fake.sent().is_empty(),
        "backend was called even though action log write failed"
    );

    // 2. Successful write logs one row, and marked text appears in no log column or activity reply.
    let secret_marker = "SECRET_MARKER_XYZ_999";
    let (st, reply) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": secret_marker })),
        )
        .await;
    assert_eq!(st, 200, "{reply}");
    assert_eq!(gate.fake.sent().len(), 1);

    let raw_rows: Vec<String> = gate
        .root
        .query(
            "SELECT row_to_json(t)::text FROM app.agent_action_log t WHERE owner_user_id = $1",
            &[&gate.owner],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    assert!(
        raw_rows.iter().all(|row| !row.contains(secret_marker)),
        "marked text leaked into agent_action_log: {raw_rows:?}"
    );

    let (st, activity) = gate.send(&mut talk, "GET", "/api/me/activity", None).await;
    assert_eq!(st, 200, "{activity}");
    assert!(!activity.to_string().contains(secret_marker));
    let actions = activity["agentActions"].as_array().unwrap();
    let send_row = actions
        .iter()
        .find(|a| a["action"] == "send")
        .expect("send row in agentActions");
    assert_eq!(send_row["label"], "Sent a message");
    assert_eq!(send_row["target"], "Coordinator, Alpha Space");
    assert_eq!(send_row["device"], "Firefox on Linux");
    assert_eq!(send_row["outcome"], "done");

    // 3. Another person (even an admin) sees none of the owner's rows in DB or /api/me/activity.
    let other_cx = DataContext::open(&gate.platform.app, &AccessContext::new(other_id, "rls"))
        .await
        .unwrap();
    let other_db_rows = moss_chat_store::agents::list_actions(other_cx.db(), 50)
        .await
        .unwrap();
    other_cx.commit().await.unwrap();
    assert!(
        other_db_rows.is_empty(),
        "another account read owner's action rows via RLS"
    );
    let (st, other_act) = gate
        .send(&mut other_browser, "GET", "/api/me/activity", None)
        .await;
    assert_eq!(st, 200);
    assert!(other_act["agentActions"].as_array().unwrap().is_empty());

    // 4. Uncertain backend error records outcome = 'unknown'.
    gate.fake.fail_next(BackendError::Uncertain);
    let (st, _) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": "Uncertain test" })),
        )
        .await;
    assert_eq!(st, 504);
    let rows = gate.action_rows(gate.owner).await;
    let last = rows.last().unwrap();
    assert_eq!(last.0, "send");
    assert_eq!(last.2, Some(device_id));
    assert_eq!(last.3, "unknown");

    // 5. If the second write (UPDATE outcome) fails, the row stays 'started'.
    gate.root
        .batch_execute(
            "CREATE TRIGGER gate_fail_action_update BEFORE UPDATE ON app.agent_action_log \
               FOR EACH ROW WHEN (OLD.action = 'send') \
               EXECUTE FUNCTION app.gate_fail_action_log();",
        )
        .await
        .unwrap();
    let (st, _) = gate
        .send(
            &mut talk,
            "POST",
            "/api/agents/chats/p%3Aalpha/send",
            Some(json!({ "text": "Finish update fails" })),
        )
        .await;
    gate.root
        .batch_execute("DROP TRIGGER gate_fail_action_update ON app.agent_action_log")
        .await
        .unwrap();
    assert_eq!(st, 200);
    let rows = gate.action_rows(gate.owner).await;
    let last = rows.last().unwrap();
    assert_eq!(last.0, "send");
    assert_eq!(last.3, "started");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row17_every_agent_write_in_catalog_logs_one_row_with_device() {
    // Start unlinked so POST /api/agents/link runs and succeeds first.
    let gate = gate(false).await;
    let (mut talk, device_id) = gate.approved_browser().await;

    let mut writes = catalog_agent_writes();
    // Order: link first, then import start -> pause -> resume, then writes, then deletes last.
    writes.sort_by_key(|(m, p)| match (m.as_str(), p.as_str()) {
        ("POST", "/api/agents/link") => 0,
        ("POST", "/api/agents/import") => 1,
        ("POST", "/api/agents/import/pause") => 2,
        ("POST", "/api/agents/import/resume") => 3,
        ("DELETE", _) => 5,
        _ => 4,
    });

    for (method, pattern) in writes {
        let (path, body, expected_action) = sample_agent_write(&method, &pattern);
        let before = gate.action_rows(gate.owner).await.len();
        let (status, reply) = gate.send(&mut talk, &method, path, body).await;
        assert!(
            matches!(status, 200 | 202),
            "approved write {method} {pattern} ({path}) failed with {status}: {reply}"
        );
        let after = gate.action_rows(gate.owner).await;
        assert_eq!(
            after.len(),
            before + 1,
            "{method} {pattern} must add exactly one action log row"
        );
        let added = after.last().unwrap();
        assert_eq!(
            added.0, expected_action,
            "{method} {pattern} logged wrong action"
        );
        assert_eq!(
            added.2,
            Some(device_id),
            "{method} {pattern} logged wrong device_id"
        );
        assert_eq!(added.3, "done", "{method} {pattern} logged wrong outcome");
    }
}
