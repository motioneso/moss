//! The check-in settings, status and mute routes.
//!
//! The old paths live under `/api/me/heartbeat`. The Briefings settings page runs in a module
//! frame that can only reach `/api/m/briefings/...`, so the same handlers answer there too. Each
//! request opens a data context as the signed-in person and commits only when the handler
//! succeeded.
use axum::{
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::{delete, get},
    Extension, Router,
};
use moss_module_host::heartbeat_settings as handlers;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    error::{json_reply, ApiError},
};
use serde_json::Value;
use std::sync::Arc;

pub struct Routes {
    pub database: Database,
}

pub fn routes(state: Arc<Routes>) -> Router {
    let mut router = Router::new();
    for prefix in ["/api/me/heartbeat", "/api/m/briefings/heartbeat"] {
        router = router
            .route(&format!("{prefix}/settings"), get(settings).put(save))
            .route(&format!("{prefix}/status"), get(status))
            .route(&format!("{prefix}/mutes"), get(mutes).post(mute))
            .route(&format!("{prefix}/mutes/{{id}}"), delete(unmute));
    }
    router.with_state(state)
}

async fn run<F>(state: &Routes, access: &AccessContext, call: F) -> Response
where
    F: for<'a> FnOnce(
        &'a DataContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<handlers::Reply, ApiError>> + Send + 'a>,
    >,
{
    let outcome = async {
        let opened = DataContext::open(&state.database, access).await?;
        let reply = call(&opened).await?;
        opened.commit().await?;
        Ok::<_, ApiError>(reply)
    }
    .await;
    match outcome {
        Ok(reply) => json_reply(reply.status, &reply.body),
        Err(error) => axum::response::IntoResponse::into_response(error),
    }
}

fn body_value(bytes: &Bytes) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

async fn settings(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    run(&state, &access, |cx| Box::pin(handlers::get_settings(cx))).await
}

async fn save(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let body = body_value(&body);
    run(&state, &access, move |cx| {
        Box::pin(async move { handlers::put_settings(cx, &body).await })
    })
    .await
}

async fn status(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    run(&state, &access, |cx| Box::pin(handlers::get_status(cx))).await
}

async fn mutes(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    run(&state, &access, |cx| Box::pin(handlers::list_mutes(cx))).await
}

async fn mute(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let body = body_value(&body);
    run(&state, &access, move |cx| {
        Box::pin(async move { handlers::create_mute(cx, &body).await })
    })
    .await
}

async fn unmute(
    State(state): State<Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<String>,
) -> Response {
    run(&state, &access, move |cx| {
        Box::pin(async move { handlers::delete_mute(cx, &id).await })
    })
    .await
}
