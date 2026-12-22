//! This server / People and Devices, through the real handlers on real PostgreSQL: a member
//! cannot list or remove another member's device, the last admin cannot step down, the sign-up
//! switch stops a real sign-up, and reject removes only a pending account. The second test goes
//! through the network front door: sign-ups from another device pass only while the switch is
//! on, and the account waits, can do nothing, and once rejected cannot sign in. Run through
//! `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::{Extension, Router};
use chrono::{Duration, Utc};
use moss_meetings_host::device_store::DeviceStore;
use moss_meetings_host::pairing::PairingStore;
use portability::secrets::Env;
use safety_core::access::AccessContext;
use safety_core::auth::SessionCookies;
use safety_core::db::{Database, RuntimeRole};
use safety_core::error::ApiError;
use safety_core::http::Platform;
use safety_core::origin::TrustedOrigins;
use safety_core::secret::SecretCipher;
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;
use uuid::Uuid;

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

struct Revoker(PairingStore);

impl safety_core::admin::DeviceRevoker for Revoker {
    fn revoke_all_for<'a>(
        &'a self,
        user: Uuid,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<u64, ApiError>> + Send + 'a>>
    {
        Box::pin(async move {
            self.0
                .revoke_all_for(user)
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))
        })
    }
}

async fn platform() -> Arc<Platform> {
    let app = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let auth = Database::connect(&env("JS48_AUTH_URL"), 4, RuntimeRole::Auth)
        .await
        .unwrap();
    let mut vars = Env::new();
    vars.insert("NODE_ENV".into(), "test".into());
    safety_core::admin::set_device_revoker(Arc::new(Revoker(PairingStore::new(auth.clone()))));
    Arc::new(Platform {
        app,
        auth,
        sessions: SessionCookies::from_env(&vars).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
        act_as: Default::default(),
    })
}

fn router(platform: &Arc<Platform>) -> Router {
    Router::new()
        .merge(safety_core::admin::routes())
        .merge(safety_core::auth::routes())
        .with_state(platform.clone())
        .merge(super::routes(platform.clone()))
}

/// One request as `actor`, or signed out when `None`. Returns the status and JSON body.
async fn call(
    router: &Router,
    actor: Option<Uuid>,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("origin", "http://localhost:4466")
        .header("content-type", "application/json")
        .body(match body {
            Some(b) => Body::from(b.to_string()),
            None => Body::empty(),
        })
        .unwrap();
    let routed = match actor {
        Some(actor) => router
            .clone()
            .layer(Extension(AccessContext::new(actor, "people-devices-gate"))),
        None => router.clone(),
    };
    let response = routed.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn add_user(root: &Client, name: &str, admin: bool, status: &str) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,$3,$4,$5)",
        &[
            &id,
            &format!("people-{id}@example.test"),
            &name,
            &admin,
            &status,
        ],
    )
    .await
    .unwrap();
    id
}

/// A linked device row. Pairing itself is proven by the Meetings live run; this gate only
/// needs rows owned by known people.
async fn add_device(root: &Client, owner: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    let soon = Utc::now() + Duration::days(30);
    root.execute(
        "INSERT INTO app.companion_devices(id,user_id,credential_hash,display_name,platform,\
         app_version,os_version,expires_at,absolute_expires_at) \
         VALUES($1,$2,$3,$4,'macos','1.0','15.0',$5,$5)",
        &[&id, &owner, &format!("gate-{id}"), &name, &soon],
    )
    .await
    .unwrap();
    id
}

async fn device_exists(root: &Client, id: Uuid) -> bool {
    root.query_one(
        "SELECT count(*) FROM app.companion_devices WHERE id = $1",
        &[&id],
    )
    .await
    .unwrap()
    .get::<_, i64>(0)
        == 1
}

fn ids(list: &Value) -> Vec<String> {
    list["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn people_and_devices_admin_power_is_configuration_only() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    // The server adds the owner-only device view at startup; the gate database has only the
    // core migrations.
    crate::module_install::ensure_device_sql(&env("JS48_BOOTSTRAP_URL"))
        .await
        .unwrap();
    let platform = platform().await;
    let router = router(&platform);

    let admin = add_user(&root, "Gate Admin", true, "active").await;
    let alice = add_user(&root, "Alice", false, "active").await;
    let bob = add_user(&root, "Bob", false, "active").await;
    let alice_mac = add_device(&root, alice, "Alice Mac").await;
    let bob_mac = add_device(&root, bob, "Bob Mac").await;

    // 1. A member cannot list every device, nor remove another member's device, through the
    //    admin routes.
    let (status, _) = call(&router, Some(alice), "GET", "/api/admin/devices", None).await;
    assert_eq!(status, 403, "a member listed every device");
    let path = format!("/api/admin/devices/{bob_mac}");
    let (status, _) = call(&router, Some(alice), "DELETE", &path, None).await;
    assert_eq!(status, 403, "a member removed another member's device");
    assert!(device_exists(&root, bob_mac).await);

    // 2. Through the owner store a member sees and removes only their own device.
    let own = DeviceStore::new(platform.app.clone())
        .list(alice)
        .await
        .unwrap();
    let own: Vec<Uuid> = own.iter().map(|d| d.id).collect();
    assert!(own.contains(&alice_mac) && !own.contains(&bob_mac));
    let pairing = PairingStore::new(platform.auth.clone());
    assert!(!pairing.unlink(alice, bob_mac).await.unwrap());
    assert!(device_exists(&root, bob_mac).await);

    // 3. An admin lists both and removes one; the removal is audited without device content.
    let (status, list) = call(&router, Some(admin), "GET", "/api/admin/devices", None).await;
    assert_eq!(status, 200);
    let listed = ids(&list);
    assert!(listed.contains(&alice_mac.to_string()) && listed.contains(&bob_mac.to_string()));
    let bob_row = list["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == bob_mac.to_string())
        .unwrap();
    let mut keys: Vec<&str> = bob_row
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "createdAt",
            "displayName",
            "id",
            "lastContactAt",
            "ownerId",
            "ownerName",
            "platform"
        ]
    );
    let (status, _) = call(&router, Some(admin), "DELETE", &path, None).await;
    assert_eq!(status, 200);
    assert!(!device_exists(&root, bob_mac).await);
    let (status, _) = call(&router, Some(admin), "DELETE", &path, None).await;
    assert_eq!(status, 404);
    let audited: i64 = root
        .query_one(
            "SELECT count(*) FROM app.admin_audit_events WHERE action = 'device.remove' AND target_id = $1",
            &[&bob_mac.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(audited, 1);

    // 4. The People list carries names, roles and status only, and members cannot read it.
    let (status, _) = call(&router, Some(alice), "GET", "/api/admin/users", None).await;
    assert_eq!(status, 403);
    let (status, people) = call(&router, Some(admin), "GET", "/api/admin/users", None).await;
    assert_eq!(status, 200);
    let me = people["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == admin.to_string())
        .unwrap();
    assert_eq!(me["isYou"], true);
    let mut keys: Vec<&str> = me.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "createdAt",
            "email",
            "emailVerified",
            "id",
            "isBootstrapOwner",
            "isInstanceAdmin",
            "isYou",
            "name",
            "status",
            "updatedAt"
        ]
    );

    // 5. No one can demote or deactivate the last active admin, themselves included. Other gate
    //    runs leave admins behind, so they are set aside for this step and put back after. The
    //    ghost is an inactive admin row that still passes the admin check, so it can act on the
    //    last active admin without counting as another one.
    let ghost = add_user(&root, "Ghost Admin", true, "deactivated").await;
    let others: Vec<Uuid> = root
        .query(
            "UPDATE app.users SET status = 'deactivated' \
             WHERE is_instance_admin AND status = 'active' AND id <> $1 RETURNING id",
            &[&admin],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    let active_admins: i64 = root
        .query_one(
            "SELECT count(*) FROM app.users WHERE is_instance_admin AND status = 'active'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(active_admins, 1);
    let demote = format!("/api/admin/users/{admin}/demote");
    let (demoted, demote_reply) = call(&router, Some(admin), "POST", &demote, None).await;
    let deactivate = format!("/api/admin/users/{admin}/deactivate");
    let (deactivated, _) = call(&router, Some(admin), "POST", &deactivate, None).await;
    let (ghost_deactivated, ghost_reply) =
        call(&router, Some(ghost), "POST", &deactivate, None).await;
    let (ghost_demoted, _) = call(&router, Some(ghost), "POST", &demote, None).await;
    let untouched: (bool, String) = root
        .query_one(
            "SELECT is_instance_admin, status FROM app.users WHERE id = $1",
            &[&admin],
        )
        .await
        .map(|r| (r.get(0), r.get(1)))
        .unwrap();
    // Once a second active admin exists, the first may be demoted.
    let second = add_user(&root, "Second Admin", true, "active").await;
    let (second_ok, _) = call(&router, Some(second), "POST", &demote, None).await;
    root.execute(
        "UPDATE app.users SET status = 'active' WHERE id = ANY($1)",
        &[&others],
    )
    .await
    .unwrap();
    assert_eq!(demoted, 409, "the last admin demoted themselves");
    assert_eq!(demote_reply["error"], "Cannot remove the last active admin");
    assert_eq!(deactivated, 422, "an admin deactivated themselves");
    assert_eq!(
        ghost_deactivated, 409,
        "another admin deactivated the last one: {ghost_reply}"
    );
    assert_eq!(ghost_reply["error"], "Cannot remove the last active admin");
    assert_eq!(ghost_demoted, 409, "another admin demoted the last one");
    assert_eq!(untouched, (true, "active".to_owned()));
    assert_eq!(second_ok, 200);
    let still: (bool, String) = root
        .query_one(
            "SELECT is_instance_admin, status FROM app.users WHERE id = $1",
            &[&admin],
        )
        .await
        .map(|r| (r.get(0), r.get(1)))
        .unwrap();
    assert_eq!(still, (false, "active".to_owned()));

    // 6. Reject removes a pending sign-up and refuses an active account.
    let waiting = add_user(&root, "Waiting", false, "pending").await;
    let (status, _) = call(
        &router,
        Some(alice),
        "POST",
        &format!("/api/admin/users/{waiting}/reject"),
        None,
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) = call(
        &router,
        Some(second),
        "POST",
        &format!("/api/admin/users/{bob}/reject"),
        None,
    )
    .await;
    assert_eq!(status, 409);
    let (status, _) = call(
        &router,
        Some(second),
        "POST",
        &format!("/api/admin/users/{waiting}/reject"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let left: i64 = root
        .query_one(
            "SELECT count(*) FROM app.users WHERE id = ANY($1)",
            &[&vec![waiting, bob]],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 1, "reject removed the wrong account");

    // 7. Members cannot change sign-ups. With the switch off, the sign-up handler beneath the
    //    front door refuses; with it on, the account waits, and reject deletes it.
    ensure_owner(&root).await;
    let (status, _) = call(
        &router,
        Some(alice),
        "PUT",
        REGISTRATION,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(status, 403, "a member opened sign-ups");
    let (status, _) = call(
        &router,
        Some(second),
        "PUT",
        REGISTRATION,
        Some(json!({ "other": true })),
    )
    .await;
    assert_eq!(status, 400);
    let (status, _) = call(
        &router,
        Some(second),
        "PUT",
        REGISTRATION,
        Some(json!({ "enabled": true, "x": 1 })),
    )
    .await;
    assert_eq!(status, 400);
    set_sign_ups(&router, second, false).await;
    let (status, read) = call(&router, Some(second), "GET", REGISTRATION, None).await;
    assert_eq!(
        (status, &read["registration"]["enabled"]),
        (200, &json!(false))
    );
    let email = format!("signup-{}@example.test", Uuid::new_v4());
    let sign_up = json!({ "name": "Newcomer", "email": email, "password": "a-long-gate-password" });
    let (refused, refusal) = call(
        &router,
        None,
        "POST",
        "/api/auth/sign-up/email",
        Some(sign_up.clone()),
    )
    .await;
    assert_eq!(
        refused, 403,
        "sign-up went through with sign-ups off: {refusal}"
    );
    assert_eq!(refusal["code"], "registration_disabled");
    assert_eq!(
        count_email(&root, &email).await,
        0,
        "an account was made with sign-ups off"
    );
    set_sign_ups(&router, second, true).await;
    let (accepted, reply) = call(
        &router,
        None,
        "POST",
        "/api/auth/sign-up/email",
        Some(sign_up),
    )
    .await;
    assert_eq!(accepted, 200, "sign-up refused: {reply}");
    let joined: (Uuid, String) = root
        .query_one(
            "SELECT id, status FROM app.users WHERE email = $1",
            &[&email],
        )
        .await
        .map(|r| (r.get(0), r.get(1)))
        .unwrap();
    assert_eq!(joined.1, "pending");
    let (status, _) = call(
        &router,
        Some(second),
        "POST",
        &format!("/api/admin/users/{}/reject", joined.0),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let gone: i64 = root
        .query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0);
    assert_eq!(gone, 0, "the rejected sign-up is still there");
    set_sign_ups(&router, second, false).await;
}

const REGISTRATION: &str = "/api/admin/registration";
const PASSWORD: &str = "a-long-gate-password";

async fn ensure_owner(root: &Client) {
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,is_bootstrap_owner,status) \
         SELECT $1,$2,'Gate Owner',true,true,'active' \
         WHERE NOT EXISTS (SELECT 1 FROM app.users WHERE is_bootstrap_owner)",
        &[
            &Uuid::new_v4(),
            &format!("owner-{}@example.test", Uuid::new_v4()),
        ],
    )
    .await
    .unwrap();
}

async fn count_email(root: &Client, email: &str) -> i64 {
    root.query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0)
}

async fn set_sign_ups(router: &Router, admin: Uuid, on: bool) {
    let (status, reply) = call(
        router,
        Some(admin),
        "PUT",
        REGISTRATION,
        Some(json!({ "enabled": on })),
    )
    .await;
    assert_eq!(status, 200, "switch sign-ups: {reply}");
    assert_eq!(reply["registration"]["enabled"], on);
}

const LOCAL: &str = "https://localhost:4466";
const LAN: &str = "https://moss.example:4466";

/// The network front door the installed server runs, sharing on, over the admin and People
/// routes.
fn front_door(platform: &Arc<Platform>) -> Router {
    let config = moss_network::config::Config {
        listen: "127.0.0.1:4466".parse().unwrap(),
        origins: vec![LOCAL.into(), LAN.into()],
        sharing: true,
        redirect_plain_http: false,
        certificate: PathBuf::from("cert.pem"),
        private_key: PathBuf::from("key.pem"),
        credentials: PathBuf::from("creds.json"),
    };
    let network =
        moss_network::web::Network::new(platform.clone(), config, PathBuf::from("network.json"))
            .unwrap();
    let private = Router::new()
        .merge(safety_core::admin::routes())
        .with_state(platform.clone())
        .merge(super::routes(platform.clone()));
    moss_network::web::router(network, private, PathBuf::from("."))
}

struct Reply {
    status: u16,
    body: Value,
    cookie: Option<String>,
}

/// One request from `peer`, as a browser on that device would send it. Each call uses its own
/// peer so the per-address sign-in budget never decides an outcome.
async fn knock(
    app: &Router,
    peer: [u8; 4],
    method: &str,
    path: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let origin = if peer[0] == 127 { LOCAL } else { LAN };
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", origin.trim_start_matches("https://"))
        .header("origin", origin)
        .header("content-type", "application/json");
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie);
    }
    let mut request = request
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from((peer, 41000))));
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(str::to_owned);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        cookie,
    }
}

fn person(name: &str, email: &str) -> Value {
    json!({ "name": name, "email": email, "password": PASSWORD })
}

/// Every way a waiting account could reach data or act is refused as waiting.
async fn assert_waiting(app: &Router, peer: [u8; 4], cookie: &str, how: &str) {
    for (method, path, body) in [
        ("GET", "/api/me", None),
        ("GET", "/api/admin/users", None),
        ("GET", "/api/admin/devices", None),
        ("PUT", REGISTRATION, Some(json!({ "enabled": false }))),
        (
            "DELETE",
            "/api/admin/devices/00000000-0000-0000-0000-000000000000",
            None,
        ),
    ] {
        let reply = knock(app, peer, method, path, Some(cookie), body).await;
        assert_eq!(
            (reply.status, reply.body["code"].as_str()),
            (403, Some("account_pending_approval")),
            "{how}: a waiting account reached {method} {path}: {}",
            reply.body
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn people_and_devices_open_sign_ups_wait_for_approval() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    crate::module_install::ensure_device_sql(&env("JS48_BOOTSTRAP_URL"))
        .await
        .unwrap();
    let platform = platform().await;
    let inner = router(&platform);
    let app = front_door(&platform);
    ensure_owner(&root).await;
    let admin = add_user(&root, "Door Admin", true, "active").await;
    let phone = [192, 0, 2, 21];
    let laptop = [192, 0, 2, 22];
    // Settings carried over from the old app never open the door or skip approval.
    for (key, value) in [
        ("registration.enabled", true),
        ("registration.requires_approval", false),
    ] {
        root.execute(
            "INSERT INTO app.instance_settings (key, value, updated_by_user_id) VALUES ($1, $2, $3) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
            &[&key, &json!({ "value": value }), &admin],
        )
        .await
        .unwrap();
    }

    // 1. Switch off: a sign-up from another device, and one from this computer, are refused at
    //    the front door exactly as before, and no account is made.
    set_sign_ups(&inner, admin, false).await;
    let status = knock(
        &app,
        [192, 0, 2, 11],
        "GET",
        "/api/sign-up/status",
        None,
        None,
    )
    .await;
    assert_eq!(status.body, json!({ "open": false }));
    let email = format!("door-off-{}@example.test", Uuid::new_v4());
    let remote = knock(
        &app,
        [192, 0, 2, 12],
        "POST",
        "/api/auth/sign-up/email",
        None,
        Some(person("Off", &email)),
    )
    .await;
    assert_eq!(
        (remote.status, remote.body["code"].as_str()),
        (403, Some("setup_is_local_only")),
        "{}",
        remote.body
    );
    let local = knock(
        &app,
        [127, 0, 0, 1],
        "POST",
        "/api/auth/sign-up/email",
        None,
        Some(person("Off", &email)),
    )
    .await;
    assert_eq!(
        (local.status, local.body["code"].as_str()),
        (403, Some("setup_is_complete")),
        "{}",
        local.body
    );
    assert_eq!(
        count_email(&root, &email).await,
        0,
        "an account was made with sign-ups off"
    );

    // 2. Switch on: a sign-up from a phone passes and the account waits. Its own session, and a
    //    later sign-in from a laptop, can neither read nor change anything.
    set_sign_ups(&inner, admin, true).await;
    let status = knock(
        &app,
        [192, 0, 2, 13],
        "GET",
        "/api/sign-up/status",
        None,
        None,
    )
    .await;
    assert_eq!(status.body, json!({ "open": true }));
    let email = format!("door-on-{}@example.test", Uuid::new_v4());
    let joined = knock(
        &app,
        phone,
        "POST",
        "/api/auth/sign-up/email",
        None,
        Some(person("Phone Person", &email)),
    )
    .await;
    assert_eq!(
        joined.status, 200,
        "sign-up from a phone refused: {}",
        joined.body
    );
    let (id, state, is_admin): (Uuid, String, bool) = root
        .query_one(
            "SELECT id, status, is_instance_admin FROM app.users WHERE email = $1",
            &[&email],
        )
        .await
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .unwrap();
    assert_eq!(
        (state.as_str(), is_admin),
        ("pending", false),
        "a new account did not wait"
    );
    let signup_cookie = joined.cookie.expect("sign-up sets a session cookie");
    assert_waiting(&app, phone, &signup_cookie, "sign-up session").await;
    let page = knock(&app, phone, "GET", "/today", Some(&signup_cookie), None).await;
    assert_eq!(page.status, 303, "a waiting account opened a page");
    let signed_in = knock(
        &app,
        laptop,
        "POST",
        "/api/auth/sign-in/email",
        None,
        Some(json!({ "email": email, "password": PASSWORD })),
    )
    .await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    let laptop_cookie = signed_in.cookie.expect("sign-in sets a session cookie");
    assert_waiting(&app, laptop, &laptop_cookie, "sign-in session").await;

    // 3. Approval lets the same session in.
    let (status, _) = call(
        &inner,
        Some(admin),
        "POST",
        &format!("/api/admin/users/{id}/approve"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let me = knock(&app, laptop, "GET", "/api/me", Some(&laptop_cookie), None).await;
    assert_eq!(
        me.status, 200,
        "an approved account was still held: {}",
        me.body
    );

    // 4. A rejected account cannot sign in, and the session it already held is dead.
    let email = format!("door-reject-{}@example.test", Uuid::new_v4());
    let joined = knock(
        &app,
        [192, 0, 2, 31],
        "POST",
        "/api/auth/sign-up/email",
        None,
        Some(person("Rejected", &email)),
    )
    .await;
    assert_eq!(joined.status, 200, "{}", joined.body);
    let held = joined.cookie.expect("sign-up sets a session cookie");
    let rejected: Uuid = root
        .query_one("SELECT id FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0);
    let (status, _) = call(
        &inner,
        Some(admin),
        "POST",
        &format!("/api/admin/users/{rejected}/reject"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let again = knock(
        &app,
        [192, 0, 2, 32],
        "POST",
        "/api/auth/sign-in/email",
        None,
        Some(json!({ "email": email, "password": PASSWORD })),
    )
    .await;
    assert_eq!(
        again.status, 401,
        "a rejected account signed in: {}",
        again.body
    );
    let me = knock(&app, [192, 0, 2, 33], "GET", "/api/me", Some(&held), None).await;
    assert_eq!(
        me.status, 401,
        "a rejected account's session still works: {}",
        me.body
    );

    // 5. Turning the switch off closes the door again.
    set_sign_ups(&inner, admin, false).await;
    let email = format!("door-closed-{}@example.test", Uuid::new_v4());
    let closed = knock(
        &app,
        [192, 0, 2, 41],
        "POST",
        "/api/auth/sign-up/email",
        None,
        Some(person("Closed", &email)),
    )
    .await;
    assert_eq!(
        (closed.status, closed.body["code"].as_str()),
        (403, Some("setup_is_local_only"))
    );
    assert_eq!(count_email(&root, &email).await, 0);
}
