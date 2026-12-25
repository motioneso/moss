//! Ignored proofs for the state machine audit. Run only through scripts/run-gate.sh, on a fresh
//! database with no accounts. Each asserts the correct outcome, so it fails while its bug exists.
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

/// F-10-2: a sign-up cut off while the account waits for its role must not hold the email.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-10-2: fails while the bug exists"]
async fn sign_up_cut_off_half_way_can_be_tried_again() {
    let root = root().await;
    // Sign-ups are open, so an owner made by another proof does not refuse this one.
    root.execute(
        "INSERT INTO app.instance_settings(key, value) VALUES ('registration.open', '{\"value\": true}') \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        &[],
    )
    .await
    .unwrap();
    let server = server().await;
    let email = "cut-off@example.test";
    root.batch_execute("SELECT pg_advisory_lock(hashtext('jarv1s:first-user-bootstrap')::bigint)")
        .await
        .unwrap();
    let first = tokio::spawn({
        let server = server.clone();
        async move { post(&server, "/api/auth/sign-up/email", person(email)).await }
    });
    // The account row is committed, and the sign-up now waits for the lock.
    let mut saved = false;
    for _ in 0..200 {
        let n: i64 = root
            .query_one("SELECT count(*) FROM app.users WHERE email = $1", &[&email])
            .await
            .unwrap()
            .get(0);
        if n == 1 {
            saved = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(saved, "fixture: the first try never saved the account");
    // The browser goes away, so the server drops the request.
    first.abort();
    assert!(first.await.is_err(), "fixture: the first try finished");
    root.batch_execute(
        "SELECT pg_advisory_unlock(hashtext('jarv1s:first-user-bootstrap')::bigint)",
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let (status, body) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    assert_eq!(status, 200, "second try: {body}");
}

/// F-10-1: a first sign-up that fails while saving the password must leave a way in.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "F-10-1: fails while the bug exists"]
async fn a_failed_first_sign_up_leaves_a_way_to_become_the_owner() {
    let root = root().await;
    let server = server().await;
    assert_eq!(owners(&root).await, 0, "fixture: the database has an owner");
    let email = "first-owner@example.test";
    root.batch_execute(
        "CREATE FUNCTION public.proof_refuse() RETURNS trigger LANGUAGE plpgsql AS \
           $$ BEGIN RAISE EXCEPTION 'proof'; END $$; \
         CREATE TRIGGER proof_refuse BEFORE INSERT ON app.auth_accounts \
           FOR EACH ROW EXECUTE FUNCTION public.proof_refuse();",
    )
    .await
    .unwrap();
    let (failed, _) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    root.batch_execute(
        "DROP TRIGGER proof_refuse ON app.auth_accounts; DROP FUNCTION public.proof_refuse();",
    )
    .await
    .unwrap();
    assert!(failed >= 500, "fixture: the first try gave {failed}");

    let (again, _) = post(&server, "/api/auth/sign-up/email", person(email)).await;
    let (sign_in, _) = post(
        &server,
        "/api/auth/sign-in/email",
        json!({"email": email, "password": PASSWORD}),
    )
    .await;
    let (other, _) = post(
        &server,
        "/api/auth/sign-up/email",
        person("someone-else@example.test"),
    )
    .await;
    assert!(
        [again, sign_in, other].contains(&200),
        "owners: {}, same person again: {again}, sign in: {sign_in}, another person: {other}",
        owners(&root).await
    );
}
