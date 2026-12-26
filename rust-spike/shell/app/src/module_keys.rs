//! Keys an administrator saves for an installed module (for example the bank service keys).
//! The value is write-only. Replies carry saved or not saved for each field and nothing else.
use crate::{
    module_admin::{self, Admin},
    modules,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, put},
    Extension, Json, Router,
};
use safety_core::{access::AccessContext, secret::Secret};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewValue {
    value: String,
}

pub fn routes() -> Router<Arc<Admin>> {
    Router::new()
        .route("/api/modules/{module}/keys", get(read))
        .route("/api/modules/{module}/keys/{credential}/{field}", put(save))
}

fn refused() -> Response {
    module_admin::say(
        StatusCode::UNPROCESSABLE_ENTITY,
        "The keys could not be saved or read. Check the module and your permissions, then try again",
    )
}

async fn read(
    State(admin): State<Arc<Admin>>,
    Extension(slot): Extension<modules::Slot>,
    Extension(access): Extension<AccessContext>,
    Path(module): Path<String>,
) -> Response {
    if let Err(response) = module_admin::require_admin(&admin, &access).await {
        return response;
    }
    let Some(host) = modules::host(&slot) else {
        return module_admin::say(
            StatusCode::SERVICE_UNAVAILABLE,
            &modules::starting_message(),
        );
    };
    match tokio::task::spawn_blocking(move || host.installer.instance_keys(&access, &module)).await
    {
        Ok(Ok(keys)) => Json(serde_json::json!({ "keys": keys })).into_response(),
        Ok(Err(error)) => {
            eprintln!("module keys refused: {error:#}");
            refused()
        }
        Err(_) => refused(),
    }
}

async fn save(
    State(admin): State<Arc<Admin>>,
    Extension(slot): Extension<modules::Slot>,
    Extension(access): Extension<AccessContext>,
    Path((module, credential, field)): Path<(String, String, String)>,
    body: Bytes,
) -> Response {
    let _gate = admin.gate.lock().await;
    if let Err(response) = module_admin::require_admin(&admin, &access).await {
        return response;
    }
    // Parsed here so a bad body can never reflect the value back in an error message.
    let Ok(NewValue { value }) = serde_json::from_slice(&body) else {
        return module_admin::say(StatusCode::BAD_REQUEST, "Send the key as a value");
    };
    let value = Secret::new(value);
    let Some(host) = modules::host(&slot) else {
        return module_admin::say(
            StatusCode::SERVICE_UNAVAILABLE,
            &modules::starting_message(),
        );
    };
    let result = tokio::task::spawn_blocking(move || {
        host.installer
            .save_instance_key(&access, &module, &credential, &field, value)?;
        host.installer.instance_keys(&access, &module)
    })
    .await;
    match result {
        Ok(Ok(keys)) => Json(serde_json::json!({ "keys": keys })).into_response(),
        Ok(Err(error)) => {
            eprintln!("module keys refused: {error:#}");
            refused()
        }
        Err(_) => refused(),
    }
}
