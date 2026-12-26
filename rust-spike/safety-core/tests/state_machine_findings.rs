//! Ignored tests that a sign-up is saved whole or not at all. Run only through
//! scripts/run-gate.sh, on a fresh database with no accounts.
use axum::{body::Body, http::Request, Router};
use portability::secrets::Env;
use safety_core::{
    auth::SessionCookies,
    db::{Database, RuntimeRole},
    http::{app, Platform},
    origin::TrustedOrigins,
    secret::SecretCipher,
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::task::JoinHandle;
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;

const PASSWORD: &str = "state-machine-proof-only";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn root() -> Client {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, connection) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    root
}

async fn server() -> Router {
    let mut settings = Env::new();
    settings.insert("NODE_ENV".into(), "test".into());
    let platform = Platform {
        app: Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
            .await
            .unwrap(),
        auth: Database::connect(&env("JS48_AUTH_URL"), 4, RuntimeRole::Auth)
            .await
            .unwrap(),
        sessions: SessionCookies::from_env(&settings).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
        act_as: Default::default(),
    };
    app(Arc::new(platform), Router::new())
}

async fn post(server: &Router, path: &str, body: Value) -> (u16, String) {
    let request = Request::post(path)
        .header("content-type", "application/json")
        .header("origin", "http://localhost:4466")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = server.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn person(email: &str) -> Value {
    json!({"name": "Proof", "email": email, "password": PASSWORD})
}

async fn owners(root: &Client) -> i64 {
    root.query_one(
        "SELECT count(*) FROM app.users WHERE is_bootstrap_owner",
        &[],
    )
    .await
    .unwrap()
    .get(0)
}

/// Puts the gate's own database back to one that no first person has signed up on.
async fn remove_owner(root: &Client) {
    root.execute("DELETE FROM app.users WHERE is_bootstrap_owner", &[])
        .await
        .unwrap();
    assert_eq!(owners(root).await, 0, "fixture: the database has an owner");
}

/// Signs up while the database refuses every new row of `table`, and returns the status.
async fn refused_sign_up(root: &Client, server: &Router, table: &str, email: &str) -> u16 {
    root.batch_execute(&format!(
        "CREATE FUNCTION public.proof_refuse() RETURNS trigger LANGUAGE plpgsql AS \
           $$ BEGIN RAISE EXCEPTION 'proof'; END $$; \
         CREATE TRIGGER proof_refuse BEFORE INSERT ON {table} \
           FOR EACH ROW EXECUTE FUNCTION public.proof_refuse();"
    ))
    .await
    .unwrap();
    let (status, _) = post(server, "/api/auth/sign-up/email", person(email)).await;
    root.batch_execute(&format!(
        "DROP TRIGGER proof_refuse ON {table}; DROP FUNCTION public.proof_refuse();"
    ))
    .await
    .unwrap();
    status
}

/// Opens sign-ups, so an owner made by another test does not refuse the ones that follow.
async fn open_sign_ups(root: &Client) {
    root.execute(
        "INSERT INTO app.instance_settings(key, value) VALUES ('registration.open', '{\"value\": true}') \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        &[],
    )
    .await
    .unwrap();
}

/// Starts a sign-up that the test can cut off, as when the browser goes away.
fn start_sign_up(server: &Router, email: &'static str) -> JoinHandle<(u16, String)> {
    let server = server.clone();
    tokio::spawn(async move { post(&server, "/api/auth/sign-up/email", person(email)).await })
}

/// Waits until `count` sign-ups are held up on a lock of this type.
async fn until_waiting(root: &Client, lock_type: &str, count: i64) {
    for _ in 0..200 {
        let waiting: i64 = root
            .query_one(
                "SELECT count(*) FROM pg_locks WHERE locktype = $1 AND NOT granted",
                &[&lock_type],
            )
            .await
            .unwrap()
            .get(0);
        if waiting == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("fixture: {count} sign-ups never waited on the {lock_type} lock");
}

const HOLD_SIGN_UPS: &str =
    "SELECT pg_advisory_lock(hashtext('jarv1s:first-user-bootstrap')::bigint)";
const RELEASE_SIGN_UPS: &str =
    "SELECT pg_advisory_unlock(hashtext('jarv1s:first-user-bootstrap')::bigint)";

/// A sign-up cut off while the account waits for its role must not hold the email.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the gate database"]
async fn sign_up_cut_off_half_way_can_be_tried_again() {
    let root = root().await;
    open_sign_ups(&root).await;
    let server = server().await;
    let email = "cut-off@example.test";
    root.batch_execute(HOLD_SIGN_UPS).await.unwrap();
    let first = start_sign_up(&server, email);
    until_waiting(&root, "advisory", 1).await;
    first.abort();
    assert!(first.await.is_err(), "fixture: the first try finished");
    root.batch_execute(RELEASE_SIGN_UPS).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let (status, body) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    assert_eq!(status, 200, "second try: {body}");
}

/// A first sign-up that fails while saving the password must leave a way in.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the gate database"]
async fn a_failed_first_sign_up_leaves_a_way_to_become_the_owner() {
    let root = root().await;
    let server = server().await;
    remove_owner(&root).await;
    let email = "first-owner@example.test";
    let failed = refused_sign_up(&root, &server, "app.auth_accounts", email).await;
    assert!(failed >= 500, "fixture: the first try gave {failed}");

    let (again, _) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    let (sign_in, _) = post(
        &server,
        "/api/auth/sign-in/email",
        json!({"email": email, "password": PASSWORD}),
    )
    .await;
    assert_eq!(
        (again, sign_in, owners(&root).await),
        (200, 200, 1),
        "same person again, sign in, owners"
    );
}

/// The owner's audit entry is part of the same step, so refusing it refuses the sign-up.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the gate database"]
async fn a_first_sign_up_that_fails_on_its_audit_entry_leaves_nothing() {
    let root = root().await;
    let server = server().await;
    remove_owner(&root).await;
    let email = "audited-owner@example.test";
    let failed = refused_sign_up(&root, &server, "app.admin_audit_events", email).await;
    assert_ne!(
        failed, 200,
        "the sign-up went through without its audit entry"
    );
    let left: i64 = root
        .query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 0, "the refused sign-up left an account");

    let (status, body) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    assert_eq!(status, 200, "second try: {body}");
    let row = root
        .query_one(
            "SELECT u.status, u.is_instance_admin AND u.is_bootstrap_owner, \
               (SELECT count(*) FROM app.admin_audit_events a \
                 WHERE a.action = 'bootstrap_owner_created' AND a.target_id = u.id::text) \
             FROM app.users u WHERE u.email = $1",
            &[&email],
        )
        .await
        .unwrap();
    assert_eq!(
        (
            row.get::<_, String>(0),
            row.get::<_, bool>(1),
            row.get::<_, i64>(2)
        ),
        ("active".into(), true, 1),
        "status, owner and admin, audit entries"
    );
}

/// A first sign-up cut off after it wrote the account and the password must undo both.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the gate database"]
async fn a_first_sign_up_cut_off_after_its_writes_leaves_nothing() {
    let root = root().await;
    let server = server().await;
    remove_owner(&root).await;
    let email = "cut-off-late@example.test";
    // Reads still work, but the audit entry has to wait. It is the last write.
    root.batch_execute("BEGIN; LOCK TABLE app.admin_audit_events IN SHARE MODE")
        .await
        .unwrap();
    let first = start_sign_up(&server, email);
    until_waiting(&root, "relation", 1).await;
    first.abort();
    assert!(first.await.is_err(), "fixture: the first try finished");
    root.batch_execute("COMMIT").await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let left: i64 = root
        .query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 0, "the cut-off sign-up left an account");

    let (status, body) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    assert_eq!(status, 200, "second try: {body}");
    assert_eq!(owners(&root).await, 1);
}

/// Two first sign-ups at once make one owner. The other person waits for approval.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the gate database"]
async fn two_first_sign_ups_at_once_make_one_owner() {
    let root = root().await;
    open_sign_ups(&root).await;
    let server = server().await;
    remove_owner(&root).await;
    // Both pass the early check with no owner saved, then go one at a time.
    root.batch_execute(HOLD_SIGN_UPS).await.unwrap();
    let one = start_sign_up(&server, "race-one@example.test");
    let two = start_sign_up(&server, "race-two@example.test");
    until_waiting(&root, "advisory", 2).await;
    root.batch_execute(RELEASE_SIGN_UPS).await.unwrap();
    assert_eq!((one.await.unwrap().0, two.await.unwrap().0), (200, 200));

    let rows = root
        .query(
            "SELECT status, is_instance_admin, is_bootstrap_owner FROM app.users \
             WHERE email LIKE 'race-%@example.test' ORDER BY status",
            &[],
        )
        .await
        .unwrap();
    let saved: Vec<(String, bool, bool)> = rows
        .iter()
        .map(|row| (row.get(0), row.get(1), row.get(2)))
        .collect();
    assert_eq!(
        saved,
        [
            ("active".into(), true, true),
            ("pending".into(), false, false)
        ],
        "status, admin, owner"
    );
}
