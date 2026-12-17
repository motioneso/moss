//! M6 Version row for Settings. Read-only: the desktop app checks and installs updates.
use crate::module_admin::{require_admin, Admin};
use axum::{
    extract::State,
    http::header,
    response::{Html, IntoResponse, Response},
    routing::get,
    Extension, Json, Router,
};
use safety_core::access::AccessContext;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub fn routes(admin: Arc<Admin>) -> Router {
    Router::new()
        .route("/settings-pane/updates", get(page))
        .route(
            "/updates-screen.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../assets/updates.js"),
                )
            }),
        )
        .route("/api/updates", get(row))
        .with_state(admin)
}

async fn page(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    Html(include_str!("../assets/updates.html")).into_response()
}

async fn row(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    Json(read(programs().as_deref())).into_response()
}

/// An installed Moss runs from `programs/versions/<version>`; a build folder has no program folder.
fn programs() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let versions = exe.parent()?.parent()?;
    (versions.file_name()? == "versions").then(|| versions.parent().unwrap().to_path_buf())
}

fn read(programs: Option<&Path>) -> Value {
    let Some(programs) = programs else {
        return json!({"version":null,"checkedAt":null,"latest":null,"failed":false});
    };
    let version = std::fs::read_to_string(programs.join("current"))
        .map(|v| v.trim().to_owned())
        .ok();
    let saved: Value = std::fs::read(programs.join("update-check.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null);
    json!({"version":version,"checkedAt":saved["checkedAt"],"latest":saved["latest"],
           "failed":saved["failed"].as_bool().unwrap_or(false)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_reads_the_version_and_the_saved_check() {
        let folder = std::env::temp_dir().join(format!("moss-updates-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("current"), "7.1.0\n").unwrap();
        assert_eq!(read(Some(&folder))["version"], "7.1.0");
        assert!(read(Some(&folder))["checkedAt"].is_null());
        std::fs::write(
            folder.join("update-check.json"),
            r#"{"checkedAt":100,"latest":"7.2.0","failed":false}"#,
        )
        .unwrap();
        let row = read(Some(&folder));
        assert_eq!(
            (row["checkedAt"].as_u64(), row["latest"].as_str()),
            (Some(100), Some("7.2.0"))
        );
        assert!(read(None)["version"].is_null());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
