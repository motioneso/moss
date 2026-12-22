//! This server / Devices for admins: every linked device on the server, and removing one.
//!
//! The list carries device names, kinds and owner names only. Each request first proves the actor
//! is an admin inside their own row-secured context; only then does the auth role read or delete
//! pairing rows. Members manage their own devices through the owner-scoped Meetings routes.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Extension, Json, Router};
use moss_meetings_host::pairing::PairingStore;
use safety_core::access::AccessContext;
use safety_core::admin::{admin_context, audit_event};
use safety_core::error::ApiError;
use safety_core::http::Platform;
use serde_json::json;
use uuid::Uuid;

pub fn routes(platform: Arc<Platform>) -> Router {
    Router::new()
        .route("/api/admin/devices", get(list))
        .route("/api/admin/devices/{id}", delete(remove))
        .with_state(platform)
}

fn store(p: &Platform) -> PairingStore {
    PairingStore::new(p.auth.clone())
}

fn failed(e: anyhow::Error) -> ApiError {
    ApiError::Internal(format!("admin devices: {e}"))
}

async fn list(
    State(p): State<Arc<Platform>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Response, ApiError> {
    let cx = admin_context(&p.app, &access).await?;
    cx.commit().await?;
    let found = store(&p).list_all().await.map_err(failed)?;
    let mut reply = Json(json!({ "devices": found })).into_response();
    reply
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().expect("header"));
    Ok(reply)
}

async fn remove(
    State(p): State<Arc<Platform>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || ApiError::http(404, "That device is not linked");
    let id = Uuid::parse_str(&id).map_err(|_| missing())?;
    let cx = admin_context(&p.app, &access).await?;
    let Some(owner) = store(&p).remove_any(id).await.map_err(failed)? else {
        return Err(missing());
    };
    audit_event(
        &cx,
        "device.remove",
        "device",
        &id.to_string(),
        json!({ "ownerId": owner }),
    )
    .await?;
    cx.commit().await?;
    Ok(Json(json!({ "success": true })).into_response())
}

#[cfg(test)]
#[path = "admin_devices_gate_tests.rs"]
mod gate_tests;
