//! The "Ask me first" switch routes.
//!
//! Each person's switches live in the module host's per-person store. The same handlers answer
//! under `/api/me/ask-first/...` and under `/api/m/{module}/ask-first...`, because a module's
//! settings page can reach only its own `/api/m/<id>` routes. Chat can read the switches but never
//! change them: the PUTs are blocked from chat in the route catalog.
use crate::modules::Slot;
use axum::{
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::get,
    Extension, Router,
};
use safety_core::{access::AccessContext, error::json_reply};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Routes {
    pub modules: Slot,
}

pub fn routes(state: Arc<Routes>) -> Router {
    Router::new()
        .route("/api/me/ask-first/{module}", get(list))
        .route("/api/me/ask-first/{module}/{key}", axum::routing::put(save))
        .route("/api/m/{module}/ask-first", get(list))
        .route("/api/m/{module}/ask-first/{key}", axum::routing::put(save))
        .with_state(state)
}

fn installer(state: &Routes) -> Option<Arc<moss_module_host::store::Installer>> {
    state
        .modules
        .lock()
        .ok()?
        .as_ref()
        .map(|m| m.application.installer.clone())
}

fn unavailable() -> Response {
    json_reply(
        503,
        &json!({"error":"unavailable","message":"Settings are not ready yet. Try again shortly."}),
    )
}

/// A body of exactly `{"ask": bool}`. Anything else is refused, never guessed at.
fn parse_ask(body: &Bytes) -> Option<bool> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let object = value.as_object()?;
    if object.len() != 1 {
        return None;
    }
    object.get("ask")?.as_bool()
}

async fn list(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    Path(module): Path<String>,
) -> Response {
    let Some(installer) = installer(&state) else {
        return unavailable();
    };
    let listed = tokio::task::spawn_blocking(move || installer.ask_first_switches(&access, &module))
        .await;
    match listed {
        Ok(Ok(switches)) => json_reply(200, &json!(switches)),
        Ok(Err(_)) => json_reply(
            404,
            &json!({"error":"not_found","message":"No such module."}),
        ),
        Err(_) => unavailable(),
    }
}

async fn save(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    Path((module, key)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let Some(ask) = parse_ask(&body) else {
        return json_reply(
            400,
            &json!({"error":"invalid_body","message":"Send {\"ask\": true} or {\"ask\": false}."}),
        );
    };
    let Some(installer) = installer(&state) else {
        return unavailable();
    };
    let saved = tokio::task::spawn_blocking(move || {
        installer.set_ask_first(&access, &module, &key, ask)
    })
    .await;
    match saved {
        Ok(Ok(())) => json_reply(200, &json!({"ask": ask})),
        Ok(Err(_)) => json_reply(
            404,
            &json!({"error":"not_found","message":"No such switch."}),
        ),
        Err(_) => unavailable(),
    }
}
