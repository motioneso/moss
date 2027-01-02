//! Approved devices through the network front door on real PostgreSQL: sign-in sets the device
//! cookie, and every rule of [`safety_core::devices`] is exercised with the cookies a browser
//! would send. Test names carry the row numbers of the B2 devices spec, section 9.2. Run through
//! `scripts/run-gate.sh` (`pnpm test:rust-devices-gate`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderValue, Request};
use axum::Router;
use portability::password::hash_password;
use portability::secrets::Env;
use safety_core::auth::SessionCookies;
use safety_core::db::{Database, RuntimeRole};
use safety_core::devices;
use safety_core::http::Platform;
use safety_core::origin::TrustedOrigins;
use safety_core::secret::SecretCipher;
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;
use uuid::Uuid;

const LOCAL: &str = "https://localhost:4466";
const ORIGIN: &str = "https://moss.example:4466";
const PASSWORD: &str = "a-long-gate-password";
const FIREFOX: &str = "Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0";
const PHONE: &str = "Mozilla/5.0 (Linux; Android 15) Chrome/140.0 MossAndroid/1.0";
/// Only the write-failure test uses this name, so its trigger touches nothing else.
const BROKEN: &str = "Mozilla/5.0 (iPad) Edg/140.0";
const DEVICES: &str = "/api/me/devices";
const REQUEST: &str = "/api/me/devices/request";

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

struct Gate {
    root: Client,
    platform: Arc<Platform>,
    app: Router,
}

async fn gate() -> Gate {
    gate_with_runner(None).await
}

async fn gate_with_runner(runner: Option<PathBuf>) -> Gate {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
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
    let app =
        moss_network::web::router(network, super::routes(platform.clone(), runner), ".".into());
    Gate {
        root,
        platform,
        app,
    }
}

/// The list the server builds from its configured addresses.
fn trusted_origins() -> TrustedOrigins {
    let mut vars = Env::new();
    vars.insert("JARVIS_AUTH_BASE_URL".into(), LOCAL.into());
    vars.insert(
        "JARVIS_AUTH_TRUSTED_ORIGINS".into(),
        format!("{LOCAL},{ORIGIN}"),
    );
    TrustedOrigins::from_env(&vars, 4466).unwrap()
}

/// One browser's cookies and name.
#[derive(Clone)]
struct Browser {
    jar: BTreeMap<String, String>,
    agent: &'static str,
}

impl Browser {
    fn new(agent: &'static str) -> Self {
        Self {
            jar: BTreeMap::new(),
            agent,
        }
    }

    fn cookie(&self) -> String {
        let pairs: Vec<String> = self.jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        pairs.join("; ")
    }

    fn headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("cookie", HeaderValue::from_str(&self.cookie()).unwrap());
        headers.insert("user-agent", HeaderValue::from_static(self.agent));
        headers
    }

    /// This browser with one cookie missing, as after a partial theft.
    fn without(&self, name: &str) -> Self {
        let mut copy = self.clone();
        copy.jar.remove(name);
        copy
    }
}

/// Each request comes from its own address, so the sign-in budget never decides an outcome.
fn peer() -> SocketAddr {
    static NEXT: AtomicU16 = AtomicU16::new(1);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let [high, low] = n.to_be_bytes();
    SocketAddr::from(([10, 1, high, low], 41000))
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

    /// An active account with a password.
    async fn person(&self, admin: bool) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let email = format!("device-{id}@example.test");
        self.root
            .execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin,status) \
                 VALUES($1,$2,$3,$4,'active')",
                &[&id, &email, &format!("Person {id}"), &admin],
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

    async fn sign_in(&self, browser: &mut Browser, email: &str) {
        let body = json!({ "email": email, "password": PASSWORD });
        let (status, reply) = self
            .send(browser, "POST", "/api/auth/sign-in/email", Some(body))
            .await;
        assert_eq!(status, 200, "sign-in: {reply}");
    }

    async fn ask(&self, browser: &mut Browser) -> (u16, Value) {
        self.send(browser, "POST", REQUEST, None).await
    }

    /// A signed-in browser that holds the account's first approval.
    async fn first(&self, email: &str) -> Browser {
        let mut browser = Browser::new(FIREFOX);
        self.sign_in(&mut browser, email).await;
        let (status, reply) = self.ask(&mut browser).await;
        assert_eq!(status, 200, "first request: {reply}");
        assert_eq!(reply["state"], "approved", "{reply}");
        browser
    }

    /// A signed-in browser with a waiting request, and that request's id and code.
    async fn waiting(&self, email: &str) -> (Browser, String, String) {
        let mut browser = Browser::new(PHONE);
        self.sign_in(&mut browser, email).await;
        let (status, reply) = self.ask(&mut browser).await;
        assert_eq!(status, 200, "request: {reply}");
        assert_eq!(reply["state"], "pending", "{reply}");
        (browser, text(&reply["id"]), text(&reply["code"]))
    }

    async fn approve(&self, talker: &mut Browser, id: &str, code: &str) -> (u16, Value) {
        let path = format!("{DEVICES}/{id}/approve");
        self.send(talker, "POST", &path, Some(json!({ "code": code })))
            .await
    }

    async fn level(&self, browser: &mut Browser) -> String {
        let (status, reply) = self.send(browser, "GET", DEVICES, None).await;
        assert_eq!(status, 200, "list: {reply}");
        text(&reply["level"])
    }

    /// `(id, state, session_id, label)` of every row the person has, oldest first.
    async fn rows(&self, user: Uuid) -> Vec<(Uuid, String, Option<Uuid>, String)> {
        self.root
            .query(
                "SELECT id, state, session_id, label FROM app.approved_devices \
                  WHERE owner_user_id = $1 ORDER BY created_at, id",
                &[&user],
            )
            .await
            .unwrap()
            .iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
            .collect()
    }

    /// The device notices in the person's Main chat, oldest first.
    async fn notices(&self, user: Uuid) -> Vec<String> {
        self.root
            .query(
                "SELECT body FROM app.chat_messages \
                  WHERE owner_user_id = $1 \
                    AND model_metadata->'origin'->>'kind' = 'device_approved' \
                  ORDER BY created_at, id",
                &[&user],
            )
            .await
            .unwrap()
            .iter()
            .map(|r| r.get(0))
            .collect()
    }

    async fn count(&self, sql: &str, id: Uuid) -> i64 {
        self.root.query_one(sql, &[&id]).await.unwrap().get(0)
    }

    async fn session_alive(&self, session: Uuid) -> bool {
        let sql = "SELECT count(*) FROM app.better_auth_sessions WHERE id = $1";
        self.count(sql, session).await == 1
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn state_of(rows: &[(Uuid, String, Option<Uuid>, String)], id: &str) -> String {
    let id = Uuid::parse_str(id).unwrap();
    rows.iter().find(|r| r.0 == id).unwrap().1.clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_a_new_device_is_announced_once_without_its_code() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;
    let (_, id, code) = gate.waiting(&email).await;
    assert_eq!(gate.notices(user).await.len(), 1, "the first device");

    assert_eq!(gate.approve(&mut talk, &id, &code).await.0, 200);
    let notices = gate.notices(user).await;
    assert_eq!(notices.len(), 2, "{notices:?}");
    assert!(notices[1].contains("Android app"), "{notices:?}");
    assert!(notices.iter().all(|n| !n.contains(&code)), "{notices:?}");

    // Asking again from an approved browser repairs its tie and adds nothing.
    assert_eq!(gate.ask(&mut talk).await.1["state"], "approved");
    assert_eq!(gate.notices(user).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row3_a_request_needs_a_fresh_sign_in() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut browser = Browser::new(FIREFOX);
    gate.sign_in(&mut browser, &email).await;
    let age = "UPDATE app.better_auth_sessions \
                  SET created_at = now() - make_interval(mins => $2) WHERE user_id = $1";

    gate.root.execute(age, &[&user, &11_i32]).await.unwrap();
    let (status, reply) = gate.ask(&mut browser).await;
    assert_eq!(status, 403, "an old sign-in asked for approval: {reply}");
    assert_eq!(reply["code"], "fresh_sign_in_required");
    assert!(gate.rows(user).await.is_empty());

    gate.root.execute(age, &[&user, &9_i32]).await.unwrap();
    let (status, reply) = gate.ask(&mut browser).await;
    assert_eq!(status, 200, "{reply}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row4_only_one_browser_is_ever_first() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut one = Browser::new(FIREFOX);
    let mut two = Browser::new(PHONE);
    gate.sign_in(&mut one, &email).await;
    gate.sign_in(&mut two, &email).await;

    // Both pass the checks before either writes.
    let plan_one = devices::plan_request(&gate.platform, &one.headers(), user)
        .await
        .unwrap();
    let plan_two = devices::plan_request(&gate.platform, &two.headers(), user)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        devices::apply_request(&gate.platform, plan_one),
        devices::apply_request(&gate.platform, plan_two),
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_ne!(
        a.code.is_none(),
        b.code.is_none(),
        "exactly one browser is approved: {a:?} {b:?}"
    );
    let approved = "SELECT count(*) FROM app.approved_devices \
                     WHERE owner_user_id = $1 AND state = 'approved'";
    assert_eq!(gate.count(approved, user).await, 1);

    // After the first is removed, nobody else gets to be first.
    let (winner, id) = if a.code.is_none() {
        (&mut one, a.id)
    } else {
        (&mut two, b.id)
    };
    let (status, reply) = gate
        .send(winner, "DELETE", &format!("{DEVICES}/{id}"), None)
        .await;
    assert_eq!(status, 200, "self-removal: {reply}");
    let (_third, _, _) = gate.waiting(&email).await;
    assert_eq!(gate.count(approved, user).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row5_look_changes_nothing() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;
    let (mut look, own, code) = gate.waiting(&email).await;
    let first = gate.rows(user).await[0].0;
    let before = gate.rows(user).await;

    // A waiting browser, and an approved browser that lost its device cookie.
    let mut stolen = talk.without("moss.device");
    for browser in [&mut look, &mut stolen] {
        assert_eq!(gate.level(browser).await, "look");
        for (method, path, body) in [
            (
                "POST",
                format!("{DEVICES}/{own}/approve"),
                Some(json!({ "code": code })),
            ),
            ("POST", format!("{DEVICES}/{own}/deny"), None),
            (
                "PATCH",
                format!("{DEVICES}/{first}"),
                Some(json!({ "label": "Mine now" })),
            ),
            ("DELETE", format!("{DEVICES}/{first}"), None),
            (
                "PATCH",
                format!("{DEVICES}/{own}"),
                Some(json!({ "label": "Mine now" })),
            ),
            ("DELETE", format!("{DEVICES}/{own}"), None),
        ] {
            let (status, reply) = gate.send(browser, method, &path, body).await;
            assert_eq!(status, 403, "{method} {path} from Look: {reply}");
            assert_eq!(reply["code"], "device_approval_required");
            assert_eq!(reply["level"], "look");
        }
    }
    assert_eq!(gate.rows(user).await, before);
    assert_eq!(gate.level(&mut talk).await, "talk");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_a_removed_approver_approves_nothing() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let talk = gate.first(&email).await;
    let (_, own, code) = gate.waiting(&email).await;
    let approver = gate.rows(user).await[0].0;

    // The approver is removed after its request passed the device check.
    let talker = devices::talker(&gate.platform, &talk.headers(), user)
        .await
        .unwrap();
    let remove = "UPDATE app.approved_devices SET state = 'revoked', revoked_at = now() \
                   WHERE id = $1";
    gate.root.execute(remove, &[&approver]).await.unwrap();

    let id = Uuid::parse_str(&own).unwrap();
    let approved = devices::approve(&gate.platform, talker, user, id, &code).await;
    assert!(approved.is_err(), "a removed device approved another");
    assert_eq!(state_of(&gate.rows(user).await, &own), "pending");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row6_an_old_or_lapsed_code_approves_nothing() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;
    let (mut other, _, old) = gate.waiting(&email).await;

    let (_, again) = gate.ask(&mut other).await;
    let (id, code) = (text(&again["id"]), text(&again["code"]));
    assert_ne!(code, old, "a repeat request reused the code");
    let (status, reply) = gate.approve(&mut talk, &id, &old).await;
    assert_eq!(status, 409, "the old code approved: {reply}");

    gate.root
        .execute(
            "UPDATE app.approved_devices SET expires_at = now() - interval '1 second' \
              WHERE owner_user_id = $1 AND state = 'pending'",
            &[&user],
        )
        .await
        .unwrap();
    let (status, reply) = gate.approve(&mut talk, &id, &code).await;
    assert_eq!(status, 409, "a lapsed code approved: {reply}");
    assert_eq!(gate.level(&mut other).await, "look");

    let (_, fresh) = gate.ask(&mut other).await;
    let (status, reply) = gate
        .approve(&mut talk, &text(&fresh["id"]), &text(&fresh["code"]))
        .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(gate.level(&mut other).await, "talk");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row7_removal_signs_out_and_is_final() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;
    let (mut other, id, code) = gate.waiting(&email).await;
    assert_eq!(gate.approve(&mut talk, &id, &code).await.0, 200);
    let session = gate.rows(user).await[1].2.unwrap();

    let (status, reply) = gate
        .send(
            &mut talk,
            "PATCH",
            &format!("{DEVICES}/{id}"),
            Some(json!({ "label": "  Kitchen phone " })),
        )
        .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(gate.rows(user).await[1].3, "Kitchen phone");

    let (status, reply) = gate
        .send(&mut talk, "DELETE", &format!("{DEVICES}/{id}"), None)
        .await;
    assert_eq!(status, 200, "{reply}");
    assert!(
        !gate.session_alive(session).await,
        "removal left the browser signed in"
    );
    assert_eq!(gate.send(&mut other, "GET", DEVICES, None).await.0, 401);

    let undone = gate
        .root
        .execute(
            "UPDATE app.approved_devices SET state = 'approved', revoked_at = NULL \
              WHERE id = $1",
            &[&Uuid::parse_str(&id).unwrap()],
        )
        .await;
    assert!(undone.is_err(), "a revoked row was approved again");

    // Every decision is on the owner's list, with the device that made it.
    let first = gate.rows(user).await[0].0;
    let actions: Vec<(String, Option<Uuid>)> = gate
        .root
        .query(
            "SELECT action, device_id FROM app.agent_action_log \
              WHERE owner_user_id = $1 ORDER BY at, id",
            &[&user],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    let expected: Vec<(String, Option<Uuid>)> = [
        "device_approve",
        "device_approve",
        "device_rename",
        "device_remove",
    ]
    .iter()
    .map(|action| (action.to_string(), Some(first)))
    .collect();
    assert_eq!(actions, expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row8_sign_in_keeps_approval_and_cancels_waiting() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;

    // An approved browser keeps Talk through a new sign-in, and its old sign-in ends.
    let old = gate.rows(user).await[0].2.unwrap();
    gate.sign_in(&mut talk, &email).await;
    assert_ne!(gate.rows(user).await[0].2.unwrap(), old);
    assert!(!gate.session_alive(old).await, "the replaced sign-in lived");
    assert_eq!(gate.level(&mut talk).await, "talk");

    let (mut other, waiting, _) = gate.waiting(&email).await;
    gate.sign_in(&mut other, &email).await;
    assert_eq!(state_of(&gate.rows(user).await, &waiting), "revoked");

    let (_, again) = gate.ask(&mut other).await;
    let (id, code) = (text(&again["id"]), text(&again["code"]));
    assert_eq!(gate.approve(&mut talk, &id, &code).await.0, 200);
    let path = format!("{DEVICES}/{id}");
    assert_eq!(gate.send(&mut talk, "DELETE", &path, None).await.0, 200);
    let before = gate.rows(user).await;
    gate.sign_in(&mut other, &email).await;
    assert_eq!(gate.rows(user).await, before, "a removed row changed");
    assert_eq!(gate.level(&mut other).await, "look");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row9_only_an_admin_lists_everyone() {
    let gate = gate().await;
    let (_admin, admin_email) = gate.person(true).await;
    let (member, member_email) = gate.person(false).await;
    let mut theirs = gate.first(&member_email).await;
    let mut admin_browser = Browser::new(FIREFOX);
    gate.sign_in(&mut admin_browser, &admin_email).await;

    let seen = devices::everyone(&gate.platform, member).await.unwrap();
    assert!(seen.is_empty(), "a member read {} devices", seen.len());
    let path = "/api/admin/approved-devices";
    assert_eq!(gate.send(&mut theirs, "GET", path, None).await.0, 403);

    let (status, reply) = gate.send(&mut admin_browser, "GET", path, None).await;
    assert_eq!(status, 200, "{reply}");
    let name = format!("Person {member}");
    let row = reply["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["ownerName"] == name)
        .expect("the admin list misses the member's device");
    let keys: Vec<&String> = row.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["ownerName", "label", "kind", "lastSeenAt"]);
    assert_eq!(row["label"], "Firefox on Linux");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row21_a_waiting_browser_sees_only_its_own_code() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;
    let (mut one, first_id, first_code) = gate.waiting(&email).await;
    let (_two, second_id, _) = gate.waiting(&email).await;

    let (_, reply) = gate.send(&mut one, "GET", DEVICES, None).await;
    let waiting: Vec<&Value> = reply["devices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["state"] == "pending")
        .collect();
    assert_eq!(waiting.len(), 1, "Look saw another request: {reply}");
    assert_eq!(waiting[0]["id"], first_id.as_str());
    assert_eq!(waiting[0]["kind"], "phone_app");
    assert_eq!(waiting[0]["current"], true);

    let (_, reply) = gate.send(&mut talk, "GET", DEVICES, None).await;
    let count = reply["devices"].as_array().unwrap().len();
    assert_eq!(count, 3, "Talk sees every request: {reply}");
    let written = reply.to_string().to_ascii_lowercase();
    for secret in ["token", "hash", "session"] {
        assert!(!written.contains(secret), "{secret} in {reply}");
    }

    let same = gate
        .root
        .execute(
            "UPDATE app.approved_devices SET code = $2 WHERE id = $1",
            &[&Uuid::parse_str(&second_id).unwrap(), &first_code],
        )
        .await;
    assert!(same.is_err(), "two waiting rows share a code");

    // A turned down browser is gone from the list and may ask again.
    let deny = format!("{DEVICES}/{first_id}/deny");
    assert_eq!(gate.send(&mut talk, "POST", &deny, None).await.0, 200);
    assert_eq!(state_of(&gate.rows(user).await, &first_id), "revoked");
    assert_eq!(gate.ask(&mut one).await.0, 200);
    assert_eq!(gate.send(&mut one, "DELETE", REQUEST, None).await.0, 200);
    let waiting = "SELECT count(*) FROM app.approved_devices \
                    WHERE owner_user_id = $1 AND state = 'pending'";
    assert_eq!(gate.count(waiting, user).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_row22_five_requests_per_sign_in() {
    let gate = gate().await;
    let (_user, email) = gate.person(false).await;
    let _talk = gate.first(&email).await;
    let (mut busy, _, _) = gate.waiting(&email).await;
    for attempt in 2..=5 {
        let (status, reply) = gate.ask(&mut busy).await;
        assert_eq!(status, 200, "request {attempt}: {reply}");
    }
    let (status, reply) = gate.ask(&mut busy).await;
    assert_eq!(status, 429, "a sixth request was accepted: {reply}");
    assert_eq!(reply["code"], "sign_in_again");
    // Another sign-in of the same person is not held back.
    let (_other, _, _) = gate.waiting(&email).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_server_command_approves_a_waiting_request() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut talk = gate.first(&email).await;
    let first = gate.rows(user).await[0].0;
    let path = format!("{DEVICES}/{first}");
    assert_eq!(gate.send(&mut talk, "DELETE", &path, None).await.0, 200);
    let (mut locked_out, id, code) = gate.waiting(&email).await;

    let wrong = if code == "000000" { "000001" } else { "000000" };
    let platform = &gate.platform;
    for (account, code) in [(email.as_str(), wrong), ("nobody@example.test", &code)] {
        let found = devices::approve_by_server_command(platform, account, code)
            .await
            .unwrap();
        assert!(found.is_none(), "approved {account} with {code}");
    }
    let found = devices::approve_by_server_command(platform, &email, &code)
        .await
        .unwrap();
    assert_eq!(found, Some((user, "Android app".into())));
    assert_eq!(gate.level(&mut locked_out).await, "talk");
    let logged = "SELECT count(*) FROM app.agent_action_log \
                   WHERE owner_user_id = $1 AND action = 'device_approve' AND device_id IS NULL";
    assert_eq!(gate.count(logged, user).await, 1);
    assert_eq!(state_of(&gate.rows(user).await, &id), "approved");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_sign_in_still_works_when_the_device_write_fails() {
    let gate = gate().await;
    let (user, email) = gate.person(false).await;
    let mut browser = Browser::new(BROKEN);
    gate.sign_in(&mut browser, &email).await;
    assert_eq!(gate.ask(&mut browser).await.0, 200);
    gate.root
        .batch_execute(
            "CREATE OR REPLACE FUNCTION app.gate_refuse_device() RETURNS trigger \
               LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'gate'; END $$; \
             CREATE TRIGGER gate_refuse_device BEFORE INSERT OR UPDATE \
               ON app.approved_devices FOR EACH ROW WHEN (NEW.label = 'Edge on iPad') \
               EXECUTE FUNCTION app.gate_refuse_device();",
        )
        .await
        .unwrap();

    gate.sign_in(&mut browser, &email).await;
    assert_eq!(gate.level(&mut browser).await, "look");

    // A new account signs up through the same failing write.
    let (admin, _) = gate.person(true).await;
    open_sign_ups(&gate, admin, true).await;
    let mut newcomer = Browser::new(BROKEN);
    let address = format!("device-new-{user}@example.test");
    let body = json!({ "name": "Newcomer", "email": address, "password": PASSWORD });
    let (status, reply) = gate
        .send(&mut newcomer, "POST", "/api/auth/sign-up/email", Some(body))
        .await;
    open_sign_ups(&gate, admin, false).await;
    gate.root
        .batch_execute("DROP TRIGGER gate_refuse_device ON app.approved_devices")
        .await
        .unwrap();
    assert_eq!(status, 200, "sign-up failed: {reply}");
    assert!(newcomer.jar.contains_key("better-auth.session_token"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_the_browser_that_signs_up_is_approved() {
    let gate = gate().await;
    let (admin, _) = gate.person(true).await;
    open_sign_ups(&gate, admin, true).await;
    let mut browser = Browser::new(FIREFOX);
    let email = format!("device-new-{}@example.test", Uuid::new_v4());
    let body = json!({ "name": "Newcomer", "email": email, "password": PASSWORD });
    let (status, reply) = gate
        .send(&mut browser, "POST", "/api/auth/sign-up/email", Some(body))
        .await;
    open_sign_ups(&gate, admin, false).await;
    assert_eq!(status, 200, "sign-up: {reply}");
    gate.root
        .execute(
            "UPDATE app.users SET status = 'active' WHERE email = $1",
            &[&email],
        )
        .await
        .unwrap();
    assert_eq!(gate.level(&mut browser).await, "talk");
    // The device cookie outlives sign-out, and the next sign-in has Talk again.
    let (status, _) = gate
        .send(&mut browser, "POST", "/api/auth/sign-out", Some(json!({})))
        .await;
    assert_eq!(status, 200);
    assert!(browser.jar.contains_key("moss.device"));
    gate.sign_in(&mut browser, &email).await;
    assert_eq!(gate.level(&mut browser).await, "talk");
}

/// Sets the sign-up switch directly. The switch's own route is covered by the People gate.
async fn open_sign_ups(gate: &Gate, admin: Uuid, on: bool) {
    let router = safety_core::admin::routes().with_state(gate.platform.clone());
    let request = Request::builder()
        .method("PUT")
        .uri("/api/admin/registration")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "enabled": on }).to_string()))
        .unwrap();
    let access = safety_core::access::AccessContext::new(admin, "devices-gate");
    let response = router
        .layer(axum::Extension(access))
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200, "switch sign-ups");
    // Sign-up past the first owner needs one to exist.
    gate.root
        .execute(
            "UPDATE app.users SET is_bootstrap_owner = true WHERE id = $1 \
               AND NOT EXISTS (SELECT 1 FROM app.users WHERE is_bootstrap_owner)",
            &[&admin],
        )
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn approved_devices_linked_herdr_service_marks_agents_unboxed() {
    let runner = std::env::temp_dir().join(format!("moss-devices-boxed-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&runner).unwrap();
    moss_agents::confine::record_boundary(&runner, true).unwrap();

    let gate = gate_with_runner(Some(runner.clone())).await;
    // Earlier tests in the same gate database may leave a link behind.
    gate.root
        .execute("DELETE FROM app.agent_links", &[])
        .await
        .unwrap();
    let (owner_id, owner_email) = gate.person(true).await;
    let (_, other_email) = gate.person(false).await;

    let mut owner_browser = gate.first(&owner_email).await;
    let mut other_browser = Browser::new(FIREFOX);
    gate.sign_in(&mut other_browser, &other_email).await;

    // Unlinked on a confined Linux runner: agentsBoxed is true.
    let (status, reply) = gate.send(&mut owner_browser, "GET", DEVICES, None).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply["agentsBoxed"], true,
        "confined runner with no linked Herdr service stays boxed: {reply}"
    );

    // Link a Herdr service via the owning module's public API.
    let access = safety_core::access::AccessContext::new(owner_id, "devices-gate-link");
    let cx = safety_core::db::DataContext::open(&gate.platform.app, &access)
        .await
        .unwrap();
    moss_chat_store::agents::link(
        cx.db(),
        moss_chat_store::agents::BACKEND_HERDR_SERVICE,
        "3.1.2",
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();

    // Linked Herdr service: agentsBoxed is false for both the linked owner and another member.
    let (status, reply) = gate.send(&mut owner_browser, "GET", DEVICES, None).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply["agentsBoxed"], false,
        "linked Herdr service must trigger the warning for the linked owner: {reply}"
    );

    let (status, reply) = gate.send(&mut other_browser, "GET", DEVICES, None).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply["agentsBoxed"], false,
        "linked Herdr service must trigger the warning for other accounts too: {reply}"
    );

    // Unlink and confirm agentsBoxed returns to true.
    let cx = safety_core::db::DataContext::open(&gate.platform.app, &access)
        .await
        .unwrap();
    moss_chat_store::agents::unlink(cx.db()).await.unwrap();
    cx.commit().await.unwrap();

    let (status, reply) = gate.send(&mut owner_browser, "GET", DEVICES, None).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply["agentsBoxed"], true,
        "unlinking Herdr restores boxed status: {reply}"
    );

    let _ = std::fs::remove_dir_all(&runner);
}
