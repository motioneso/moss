//! The proactive card routes and the usefulness feedback routes.
//!
//! The host serves these itself. Each request opens a data context as the signed-in person, runs
//! one handler from the module host library, and commits only when the handler succeeded.
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
    routing::{get, patch, post},
    Extension, Router,
};
use moss_module_host::{proactive_cards, proactive_settings, usefulness_feedback};
use moss_platform_jobs::Queue;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    error::{json_reply, ApiError},
};
use serde_json::Value;
use std::sync::Arc;
use std::sync::OnceLock;

/// Scanner sources this server can run, and where a refresh sends its scans.
pub struct Feedback {
    database: Database,
    registered: Vec<String>,
    sink: Arc<dyn proactive_cards::ScanSink>,
    queue: &'static OnceLock<Arc<Queue>>,
}

impl Feedback {
    pub fn new(
        database: Database,
        sink: Arc<dyn proactive_cards::ScanSink>,
        queue: &'static OnceLock<Arc<Queue>>,
    ) -> Self {
        Self {
            database,
            registered: crate::proactive_scan::REGISTERED.map(String::from).to_vec(),
            sink,
            queue,
        }
    }
}

pub fn routes(state: Arc<Feedback>) -> Router {
    Router::new()
        .route("/api/me/proactive-cards", get(cards))
        .route("/api/me/proactive-cards/refresh", post(refresh))
        .route(
            "/api/me/proactive-monitoring-settings",
            get(settings).patch(save_settings),
        )
        // The Briefings settings page runs in a module frame that reaches only /api/m/briefings.
        .route(
            "/api/m/briefings/proactive-monitoring-settings",
            get(settings).patch(save_settings),
        )
        .route("/api/me/usefulness-feedback", get(list).post(create))
        .route("/api/me/usefulness-feedback/signals", post(signal))
        .route("/api/me/usefulness-feedback/{id}/undo", post(undo))
        .route("/api/me/usefulness-feedback/{id}", patch(edit))
        .with_state(state)
}

/// Runs one handler inside the person's own data context and commits only on success.
macro_rules! run {
    ($state:expr, $access:expr, |$cx:ident| $call:expr) => {{
        let outcome = async {
            let opened = DataContext::open(&$state.database, &$access).await?;
            let reply = {
                let $cx = &opened;
                $call.await?
            };
            opened.commit().await?;
            Ok::<_, ApiError>(reply)
        }
        .await;
        reply(outcome)
    }};
}

fn reply(outcome: Result<(u16, Value), ApiError>) -> Response {
    match outcome {
        Ok((status, body)) => json_reply(status, &body),
        Err(error) => axum::response::IntoResponse::into_response(error),
    }
}

fn body_value(bytes: &Bytes) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

async fn cards(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    let limit = query
        .iter()
        .find(|(k, _)| k == "limit")
        .map(|(_, v)| v.clone());
    run!(state, access, |cx| proactive_cards::list(
        cx,
        limit.as_deref()
    ))
}

async fn refresh(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let registered = state.registered.clone();
    let sink = state.sink.clone();
    run!(state, access, |cx| proactive_cards::refresh(
        cx,
        &registered,
        sink.as_ref()
    ))
}

async fn create(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let body = body_value(&body);
    run!(state, access, |cx| usefulness_feedback::create(cx, &body))
}

async fn signal(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let body = body_value(&body);
    run!(state, access, |cx| usefulness_feedback::signal(cx, &body))
}

async fn list(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    run!(state, access, |cx| usefulness_feedback::list(cx, &query))
}

async fn undo(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<String>,
) -> Response {
    run!(state, access, |cx| usefulness_feedback::undo(cx, &id))
}

async fn edit(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let body = body_value(&body);
    run!(state, access, |cx| usefulness_feedback::update_reason(
        cx, &id, &body
    ))
}

/// Runs a settings handler, commits, then rebuilds the person's scan schedules when it asks.
async fn settings_reply(
    state: &Feedback,
    access: AccessContext,
    call: impl for<'a> FnOnce(
        &'a DataContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<proactive_settings::Outcome, ApiError>>
                + Send
                + 'a,
        >,
    >,
) -> Response {
    let outcome = async {
        let opened = DataContext::open(&state.database, &access).await?;
        let outcome = call(&opened).await?;
        opened.commit().await?;
        Ok::<_, ApiError>(outcome)
    }
    .await;
    match outcome {
        Ok(outcome) => {
            if outcome.reconcile {
                if let Some(queue) = state.queue.get() {
                    crate::proactive_scan::reconcile(
                        &state.database,
                        queue,
                        access.actor_user_id(),
                    )
                    .await;
                }
            }
            json_reply(outcome.status, &outcome.body)
        }
        Err(error) => axum::response::IntoResponse::into_response(error),
    }
}

async fn settings(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    settings_reply(&state, access, |cx| Box::pin(proactive_settings::get(cx))).await
}

async fn save_settings(
    State(state): State<Arc<Feedback>>,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let verdict = crate::settings_limit::check(&headers, access.actor_user_id());
    let mut response = if verdict.allowed {
        let body = body_value(&body);
        settings_reply(&state, access, move |cx| {
            Box::pin(async move { proactive_settings::patch(cx, &body).await })
        })
        .await
    } else {
        axum::response::IntoResponse::into_response(ApiError::http(429, &verdict.message()))
    };
    verdict.headers(response.headers_mut());
    response
}
