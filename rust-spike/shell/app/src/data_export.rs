//! The owner's data export: start a build, watch it, download the file. The build itself runs
//! as the `export.build` host job. Every query runs as the signed-in person, so row security
//! keeps each person to their own jobs.
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use chrono::{DateTime, Utc};
use moss_host_jobs::export::archive_path;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    error::ApiError,
};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc};
use uuid::Uuid;
use vault::{VaultContext, Vaults};

pub struct Exports {
    pub app: Database,
    pub queue: Arc<moss_platform_jobs::Queue>,
    pub vaults_dir: PathBuf,
}

pub fn routes(state: Arc<Exports>) -> Router {
    Router::new()
        .route(
            "/settings-pane/data",
            get(|| async { Html(include_str!("../assets/export.html")) }),
        )
        .route(
            "/export-screen.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../assets/export.js"),
                )
            }),
        )
        .route(
            "/export-screen.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../assets/export.css"),
                )
            }),
        )
        .route("/api/me/export", post(start))
        .route("/api/me/export/status/{id}", get(status))
        .route("/api/me/export/download/{id}", get(download))
        .with_state(state)
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": "not_found", "message": "Export not found"})),
    )
        .into_response()
}

async fn start(
    State(s): State<Arc<Exports>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Response, ApiError> {
    let owner = access.actor_user_id();
    let cx = DataContext::open(&s.app, &access).await?;
    let active = cx
        .db()
        .query_opt(
            "SELECT id, status FROM app.data_export_jobs WHERE owner_user_id=$1 AND format='json' \
             AND status IN ('pending','building') ORDER BY created_at DESC LIMIT 1",
            &[&owner],
        )
        .await?;
    if let Some(row) = active {
        cx.commit().await?;
        let (id, status): (Uuid, String) = (row.get(0), row.get(1));
        return Ok((
            StatusCode::ACCEPTED,
            Json(json!({"jobId": id, "status": status})),
        )
            .into_response());
    }
    let id: Uuid = cx
        .db()
        .query_one("INSERT INTO app.data_export_jobs(owner_user_id, format) VALUES($1,'json') RETURNING id", &[&owner])
        .await?
        .get(0);
    cx.commit().await?;
    if moss_host_jobs::enqueue_export(&s.queue, owner, id)
        .await
        .is_err()
    {
        let cx = DataContext::open(&s.app, &access).await?;
        cx.db()
            .execute(
                "UPDATE app.data_export_jobs SET status='failed', error_message='The export could not be started.' WHERE id=$1",
                &[&id],
            )
            .await?;
        cx.commit().await?;
        return Err(ApiError::http(503, "The export could not be started."));
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"jobId": id, "status": "pending"})),
    )
        .into_response())
}

type Job = (String, Option<DateTime<Utc>>, Option<String>);

async fn job(s: &Exports, access: &AccessContext, id: Uuid) -> Result<Option<Job>, ApiError> {
    let cx = DataContext::open(&s.app, access).await?;
    let row = cx
        .db()
        .query_opt(
            "SELECT status, expires_at, error_message FROM app.data_export_jobs WHERE id=$1 AND owner_user_id=$2",
            &[&id, &access.actor_user_id()],
        )
        .await?;
    cx.commit().await?;
    Ok(row.map(|r| (r.get(0), r.get(1), r.get(2))))
}

async fn status(
    State(s): State<Arc<Exports>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let Some((status, expires, error)) = job(&s, &access, id).await? else {
        return Ok(not_found());
    };
    let mut body = json!({"jobId": id, "status": status});
    if let Some(t) = expires {
        body["expiresAt"] = Value::String(iso(t));
    }
    if let Some(m) = error {
        body["errorMessage"] = Value::String(m);
    }
    Ok(Json(body).into_response())
}

async fn download(
    State(s): State<Arc<Exports>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let Some((status, expires, _)) = job(&s, &access, id).await? else {
        return Ok(not_found());
    };
    if status != "ready" {
        return Ok(not_found());
    }
    let vaults = Vaults::create(&s.vaults_dir).map_err(|_| ApiError::Internal("vault".into()))?;
    let vault = VaultContext::for_access(&vaults, &access)
        .map_err(|_| ApiError::Internal("vault".into()))?;
    let path = archive_path(id, "json");
    if expires.is_some_and(|t| t <= Utc::now()) {
        let _ = vault.remove(&path);
        return Ok((
            StatusCode::GONE,
            Json(json!({"error": "gone", "message": "This export has expired"})),
        )
            .into_response());
    }
    let Ok(bytes) = vault.read(&path) else {
        return Ok(not_found());
    };
    let name = format!("moss-export-{}.json", Utc::now().format("%Y-%m-%d"));
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}
