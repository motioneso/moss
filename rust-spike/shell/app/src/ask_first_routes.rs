//! The "Ask me first" switch routes, and the two "ask before" switches for deletes and sends.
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
use moss_module_host::chat_tools::AskKind;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    error::json_reply,
};
use serde_json::{json, Value};
use std::sync::Arc;

const DRAFT_POLICY_KEY: &str = "assistant.action_policy.v1.email.email_drafts";

pub struct Routes {
    pub modules: Slot,
    pub database: Database,
}

pub fn routes(state: Arc<Routes>) -> Router {
    Router::new()
        .route("/api/me/ask-before", get(before))
        .route("/api/me/ask-before/{kind}", axum::routing::put(set_before))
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

/// One-time P3 migration: if the signed-in person has not yet had their legacy
/// `assistant.action_policy.v1.email.email_drafts` preference folded, read it under their own
/// RLS `DataContext` and record `save_draft = false` once behind a done marker.
pub(crate) async fn ensure_email_draft_policy_folded(
    database: &Database,
    installer: &Arc<moss_module_host::store::Installer>,
    access: &AccessContext,
) {
    let inst = installer.clone();
    let acc = access.clone();
    let already = tokio::task::spawn_blocking(move || inst.has_folded_email_draft_policy(&acc))
        .await
        .ok()
        .and_then(|r| r.ok())
        .unwrap_or(false);
    if already {
        return;
    }
    let is_trusted_auto = match DataContext::open(database, access).await {
        Ok(cx) => {
            let row = match cx
                .db()
                .query_opt(
                    "SELECT value_json FROM app.preferences WHERE key = $1",
                    &[&DRAFT_POLICY_KEY],
                )
                .await
            {
                Ok(row) => row,
                Err(_) => return,
            };
            let trusted = row
                .map(|r| r.get::<_, Value>(0))
                .is_some_and(|v| v.as_str() == Some("trusted_auto"));
            let _ = cx.commit().await;
            Some(trusted)
        }
        Err(_) => None,
    };
    let Some(trusted) = is_trusted_auto else {
        return;
    };
    let inst = installer.clone();
    let acc = access.clone();
    let _ = tokio::task::spawn_blocking(move || {
        inst.fold_email_draft_policy_once(&acc, trusted)
    })
    .await;
}

/// The two switches that cover every delete and every send.
async fn before(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let Some(installer) = installer(&state) else {
        return unavailable();
    };
    match tokio::task::spawn_blocking(move || installer.ask_before(&access)).await {
        Ok(ask) => json_reply(200, &json!(ask)),
        Err(_) => unavailable(),
    }
}

async fn set_before(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    Path(kind): Path<String>,
    body: Bytes,
) -> Response {
    let kind = match kind.as_str() {
        "delete" => AskKind::Delete,
        "send" => AskKind::Send,
        _ => {
            return json_reply(
                404,
                &json!({"error":"not_found","message":"No such switch."}),
            )
        }
    };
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
        installer
            .set_ask_before(&access, kind, ask)
            .map(|()| installer.ask_before(&access))
    })
    .await;
    match saved {
        Ok(Ok(ask)) => json_reply(200, &json!(ask)),
        _ => unavailable(),
    }
}

async fn list(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    Path(module): Path<String>,
) -> Response {
    let Some(installer) = installer(&state) else {
        return unavailable();
    };
    if module == "email" {
        ensure_email_draft_policy_folded(&state.database, &installer, &access).await;
    }
    let listed =
        tokio::task::spawn_blocking(move || installer.ask_first_switches(&access, &module)).await;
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
    if module == "email" {
        ensure_email_draft_policy_folded(&state.database, &installer, &access).await;
    }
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
