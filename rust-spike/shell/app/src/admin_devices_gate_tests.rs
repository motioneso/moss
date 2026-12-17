//! This server / People and Devices, through the real handlers on real PostgreSQL: a member
//! cannot list or remove another member's device, the last admin cannot step down, the sign-up
//! switch stops a real sign-up, and reject removes only a pending account. Run through
//! `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::Request;
use axum::{Extension, Router};
use chrono::{Duration, Utc};
use moss_meetings_host::device_store::DeviceStore;
use moss_meetings_host::pairing::PairingStore;
use safety_core::access::AccessContext;
use safety_core::auth::SessionCookies;
use safety_core::db::{Database, RuntimeRole};
use portability::secrets::Env;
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
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn add_user(root: &Client, name: &str, admin: bool, status: &str) -> Uuid {
    let id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,$3,$4,$5)",
        &[&id, &format!("people-{id}@example.test"), &name, &admin, &status],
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
    let own = DeviceStore::new(platform.app.clone()).list(alice).await.unwrap();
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
    let mut keys: Vec<&str> = bob_row.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["createdAt", "displayName", "id", "lastContactAt", "ownerId", "ownerName", "platform"]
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
            "createdAt", "email", "emailVerified", "id", "isBootstrapOwner", "isInstanceAdmin",
            "isYou", "name", "status", "updatedAt"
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
    let (ghost_deactivated, ghost_reply) = call(&router, Some(ghost), "POST", &deactivate, None).await;
    let (ghost_demoted, _) = call(&router, Some(ghost), "POST", &demote, None).await;
    let untouched: (bool, String) = root
        .query_one("SELECT is_instance_admin, status FROM app.users WHERE id = $1", &[&admin])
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
    assert_eq!(ghost_deactivated, 409, "another admin deactivated the last one: {ghost_reply}");
    assert_eq!(ghost_reply["error"], "Cannot remove the last active admin");
    assert_eq!(ghost_demoted, 409, "another admin demoted the last one");
    assert_eq!(untouched, (true, "active".to_owned()));
    assert_eq!(second_ok, 200);
    let still: (bool, String) = root
        .query_one("SELECT is_instance_admin, status FROM app.users WHERE id = $1", &[&admin])
        .await
        .map(|r| (r.get(0), r.get(1)))
        .unwrap();
    assert_eq!(still, (false, "active".to_owned()));

    // 6. Reject removes a pending sign-up and refuses an active account.
    let waiting = add_user(&root, "Waiting", false, "pending").await;
    let (status, _) = call(&router, Some(alice), "POST", &format!("/api/admin/users/{waiting}/reject"), None).await;
    assert_eq!(status, 403);
    let (status, _) = call(&router, Some(second), "POST", &format!("/api/admin/users/{bob}/reject"), None).await;
    assert_eq!(status, 409);
    let (status, _) = call(&router, Some(second), "POST", &format!("/api/admin/users/{waiting}/reject"), None).await;
    assert_eq!(status, 200);
    let left: i64 = root
        .query_one("SELECT count(*) FROM app.users WHERE id = ANY($1)", &[&vec![waiting, bob]])
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 1, "reject removed the wrong account");

    // 7. Members cannot change sign-ups. With sign-ups off, a real sign-up is refused.
    let owner_exists: bool = root
        .query_one("SELECT EXISTS(SELECT 1 FROM app.users WHERE is_bootstrap_owner)", &[])
        .await
        .unwrap()
        .get(0);
    if !owner_exists {
        root.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin,is_bootstrap_owner,status) \
             VALUES($1,$2,'Gate Owner',true,true,'active')",
            &[&Uuid::new_v4(), &format!("owner-{}@example.test", Uuid::new_v4())],
        )
        .await
        .unwrap();
    }
    let (status, _) = call(&router, Some(alice), "PUT", "/api/admin/registration", Some(json!({ "enabled": false }))).await;
    assert_eq!(status, 403);
    let (status, _) = call(&router, Some(second), "PUT", "/api/admin/registration", Some(json!({ "other": true }))).await;
    assert_eq!(status, 400);
    let (status, saved) = call(&router, Some(second), "PUT", "/api/admin/registration", Some(json!({ "enabled": false }))).await;
    assert_eq!(status, 200);
    assert_eq!(saved["registration"]["enabled"], false);
    let email = format!("signup-{}@example.test", Uuid::new_v4());
    let sign_up = json!({ "name": "Newcomer", "email": email, "password": "a-long-gate-password" });
    let (refused, refusal) = call(&router, None, "POST", "/api/auth/sign-up/email", Some(sign_up.clone())).await;
    let (status, _) = call(
        &router,
        Some(second),
        "PUT",
        "/api/admin/registration",
        Some(json!({ "enabled": true, "requiresApproval": true })),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(refused, 403, "sign-up went through with sign-ups off: {refusal}");
    assert_eq!(refusal["code"], "registration_disabled");
    let created: i64 = root
        .query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0);
    assert_eq!(created, 0);
    let (accepted, reply) = call(&router, None, "POST", "/api/auth/sign-up/email", Some(sign_up)).await;
    assert_eq!(accepted, 200, "sign-up refused with sign-ups on: {reply}");

    // 8. With approval on, that real sign-up waits, and reject deletes it.
    let joined: (Uuid, String) = root
        .query_one("SELECT id, status FROM app.users WHERE email = $1", &[&email])
        .await
        .map(|r| (r.get(0), r.get(1)))
        .unwrap();
    assert_eq!(joined.1, "pending");
    let (status, _) = call(&router, Some(second), "POST", &format!("/api/admin/users/{}/reject", joined.0), None).await;
    assert_eq!(status, 200);
    let gone: i64 = root
        .query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0);
    assert_eq!(gone, 0, "the rejected sign-up is still there");
}
