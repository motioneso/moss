//! One Talk check in front of every write under `/api/agents/`.
//!
//! `GET` and `HEAD` pass through. Every other method under `/api/agents/` requires an approved
//! device (`Talk`) before the request body is read, returning `403 device_approval_required` for
//! an unapproved browser and `503 device_check_unavailable` when the check cannot reach the
//! database. Link ownership stays inside each handler (`require_linked_owner`), because linking
//! happens before there is an owner.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use safety_core::access::AccessContext;
use safety_core::devices;
use safety_core::error::ApiError;
use safety_core::http::Platform;

fn is_agent_api_path(path: &str) -> bool {
    path == "/api/agents" || path.starts_with("/api/agents/")
}

/// Layer placed around the shell's agent routes so every non-GET/HEAD `/api/agents/` request
/// requires an approved device before the handler reads the body.
pub async fn require_talk_for_agent_writes(
    State(platform): State<Arc<Platform>>,
    mut request: Request,
    next: Next,
) -> Response {
    if !is_agent_api_path(request.uri().path())
        || matches!(*request.method(), Method::GET | Method::HEAD)
    {
        return next.run(request).await;
    }

    let Some(access) = request.extensions().get::<AccessContext>().cloned() else {
        return ApiError::Unauthorized.into_response();
    };

    match devices::talker(&platform, request.headers(), access.actor_user_id()).await {
        Ok(talker) => {
            request.extensions_mut().insert(talker);
            next.run(request).await
        }
        Err(error) => error.into_response(),
    }
}

#[cfg(test)]
#[path = "device_access_gate_tests.rs"]
mod gate_tests;
