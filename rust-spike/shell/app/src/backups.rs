//! M5: authenticated administrator controls over the existing backup engine.
use crate::module_admin::{require_admin, Admin};
use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use safety_core::access::AccessContext;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub fn routes(admin: Arc<Admin>) -> Router {
    Router::new()
        .route("/settings/backups", get(page))
        .route(
            "/backup-screen.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../assets/backups.js"),
                )
            }),
        )
        .route(
            "/backup-screen.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../assets/backups.css"),
                )
            }),
        )
        .route("/api/backups", get(list).post(action))
        .route("/api/backups/settings", axum::routing::put(settings))
        .route("/api/backups/restore", post(restore))
        .with_state(admin)
}
async fn page(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    Html(include_str!("../assets/backups.html")).into_response()
}
fn failure(code: &str) -> Response {
    let message = match code {
        "app_keystore_locked" => "Your key store is locked.",
        "app_keystore_unavailable" => "No key store found.",
        "app_backup_verify_failed" => "Verify failed",
        "app_backup_wrong_key" => "These words do not open this backup.",
        "app_backup_damaged" => "This backup is damaged.",
        "app_backup_busy" => "Reading backups…",
        "app_backup_disk_full" => "The backups drive is full. Free some space and try again.",
        "app_backup_permission" => "Moss is not allowed to write to the backups folder.",
        "app_backup_database" => "Moss could not read its data to back it up.",
        "app_backup_failed" => "The backup failed. The server log says why.",
        _ => "The backups folder is not reachable.",
    };
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({"code":code,"message":message})),
    )
        .into_response()
}
fn operation_error(code: &str) -> Box<Response> {
    Box::new(failure(code))
}
/// Sorts a failed backup into a plain cause. The raw error text can carry file names, so only
/// the stage, the category and the operating system's error number are ever logged.
pub(crate) fn backup_cause(error: &str) -> &'static str {
    let text = error.to_ascii_lowercase();
    // The same number means different things on Windows and Linux.
    let (full, denied): (&[i32], &[i32]) = if cfg!(windows) {
        (&[39, 112], &[5])
    } else {
        (&[28], &[1, 13])
    };
    let os = os_error(&text);
    if os.is_some_and(|n| full.contains(&n))
        || text.contains("no space left")
        || text.contains("not enough space")
        || text.contains("disk full")
    {
        "app_backup_disk_full"
    } else if os.is_some_and(|n| denied.contains(&n))
        || text.contains("permission denied")
        || text.contains("access is denied")
    {
        "app_backup_permission"
    } else if [
        "database",
        "postgres",
        "connection",
        "error connecting",
        "fatal:",
        "error:",
        "lock timeout",
        "app tables",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        "app_backup_database"
    } else {
        "app_backup_failed"
    }
}
fn os_error(text: &str) -> Option<i32> {
    let rest = text.split("os error ").nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}
/// One log line for a failed backup, with no paths, names or contents.
pub(crate) fn failure_line(stage: &str, error: &str) -> String {
    let os = os_error(&error.to_ascii_lowercase())
        .map(|n| format!(" os_error={n}"))
        .unwrap_or_default();
    format!(
        "moss-server: backup failed at {stage}: {}{os}",
        backup_cause(error)
    )
}
fn log_failure(stage: &str, error: &str) -> &'static str {
    eprintln!("{}", failure_line(stage, error));
    backup_cause(error)
}
fn key_status(instance: &Path) -> Result<(), &'static str> {
    use keystore::custody::CustodyError;
    keystore::database_secrets::instance_master(instance)
        .map(|_| ())
        .map_err(|error| match error {
            CustodyError::Locked => "app_keystore_locked",
            _ => "app_keystore_unavailable",
        })
}
fn key_ready(instance: &Path) -> Result<(), Box<Response>> {
    key_status(instance).map_err(operation_error)
}
fn installation() -> Result<PathBuf, Box<Response>> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| operation_error("app_backup_unavailable"))
}
fn listing(instance: &Path) -> Result<Value, Box<Response>> {
    let settings = moss_backup::settings::read(instance)
        .map_err(|_| operation_error("app_backup_unavailable"))?;
    let mut entries = moss_backup::ledger::list(instance)
        .map_err(|_| operation_error("app_backup_unavailable"))?;
    entries.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
    let backups = entries
        .iter()
        .map(|entry| {
            json!({"id":entry.id,"createdAt":entry.created_at,"size":entry.size,
        "verified":entry.verified,"verifyFailed":entry.verify_failed,"pinned":entry.pinned})
        })
        .collect::<Vec<_>>();
    let operation = crate::backup_restore::status(instance).unwrap_or(Value::Null);
    Ok(json!({"backups":backups,"settings":settings.json(instance),"operation":operation}))
}
async fn list(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    let instance = admin.instance.clone();
    match tokio::task::spawn_blocking(move || listing(&instance)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(response)) => *response,
        _ => failure("app_backup_unavailable"),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    action: String,
    id: Option<String>,
}
async fn action(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
    Json(pick): Json<Action>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    let Ok(_gate) = admin.gate.try_lock() else {
        return failure("app_backup_busy");
    };
    let instance = admin.instance.clone();
    let result = tokio::task::spawn_blocking(move || {
        // Shared across processes and the scheduled path. A cancelled HTTP request cannot allow
        // a second operation through while its blocking worker is still running.
        let _operation = operation_lock(&instance)?;
        if pick.action == "backup" || pick.action == "verify" {
            key_ready(&instance)?;
        }
        let bundle = || {
            bundled_db::cluster::Bundle::new(&installation()?.join("postgres"))
                .map_err(|_| operation_error("app_backup_unavailable"))
        };
        match pick.action.as_str() {
            "dismiss-restore" => {
                crate::backup_restore::dismiss(&instance).map_err(operation_error)?
            }
            "backup" => {
                crate::backup_restore::dismiss(&instance).map_err(operation_error)?;
                moss_backup::capture::backup(&instance, &bundle()?, None)
                    .map_err(|e| operation_error(log_failure("capture", &e)))?;
                moss_backup::ledger::prune(&instance)
                    .map_err(|e| operation_error(log_failure("prune", &e)))?;
                let mut saved = moss_backup::settings::read(&instance)
                    .map_err(|_| operation_error("app_backup_unavailable"))?;
                saved.problem = None;
                saved
                    .save(&instance)
                    .map_err(|_| operation_error("app_backup_unavailable"))?;
            }
            "verify" => {
                let id = pick
                    .id
                    .as_deref()
                    .filter(|id| moss_backup::valid_id(id))
                    .ok_or_else(|| operation_error("app_backup_damaged"))?;
                moss_backup::drill::verify(
                    &instance,
                    &bundle()?,
                    id,
                    &moss_backup::drill::default_scratch(),
                    None,
                )
                .map_err(|_| operation_error("app_backup_verify_failed"))?;
            }
            "pin" | "unpin" => {
                moss_backup::ledger::set_pinned(
                    &instance,
                    pick.id.as_deref().unwrap_or(""),
                    pick.action == "pin",
                )
                .map_err(|_| operation_error("app_backup_unavailable"))?;
            }
            _ => return Err(operation_error("app_backup_damaged")),
        }
        listing(&instance)
    })
    .await;
    match result {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(response)) => *response,
        _ => failure("app_backup_unavailable"),
    }
}
pub(crate) fn operation_lock(instance: &Path) -> Result<std::fs::File, Box<Response>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(instance.join("backup-operation.lock"))
        .map_err(|_| operation_error("app_backup_unavailable"))?;
    if !portability::file_lock::try_exclusive(&file).unwrap_or(false) {
        return Err(operation_error("app_backup_busy"));
    }
    Ok(file)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    folder: Option<PathBuf>,
    hour: Option<u32>,
}
async fn settings(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
    Json(pick): Json<Settings>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    let instance = admin.instance.clone();
    match tokio::task::spawn_blocking(move || {
        let _lock = operation_lock(&instance)?;
        if pick.hour.is_some_and(|h| ![3, 23].contains(&h)) {
            return Err(operation_error("app_backup_unavailable"));
        }
        let mut saved = moss_backup::settings::read(&instance)
            .map_err(|_| operation_error("app_backup_unavailable"))?;
        if let Some(parent) = pick.folder {
            moss_backup::settings::relocate(&instance, &parent, &mut saved)
                .map_err(|_| operation_error("app_backup_unavailable"))?;
        } else {
            saved.hour = pick.hour;
        }
        saved
            .save(&instance)
            .map_err(|_| operation_error("app_backup_unavailable"))?;
        listing(&instance)
    })
    .await
    {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(response)) => *response,
        _ => failure("app_backup_unavailable"),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    id: String,
    words: String,
}
async fn restore(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
    Json(pick): Json<Restore>,
) -> Response {
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    let instance = admin.instance.clone();
    match tokio::task::spawn_blocking(move || {
        crate::backup_restore::start(&instance, &pick.id, &pick.words)
    })
    .await
    {
        Ok(Ok(value)) => (StatusCode::ACCEPTED, Json(value)).into_response(),
        Ok(Err(code)) => failure(code),
        _ => failure("app_backup_unavailable"),
    }
}
/// The schedule follows the server computer's local clock, including daylight saving changes.
pub fn schedule(admin: Arc<Admin>, stop: Arc<std::sync::atomic::AtomicBool>) {
    crate::backup_restore::recover_status(&admin.instance);
    tokio::spawn(async move {
        let mut last_attempt = None;
        loop {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let instance = admin.instance.clone();
            last_attempt = tokio::task::spawn_blocking(move || {
                use chrono::{Datelike, Timelike};
                let now = chrono::Local::now();
                let day = now.num_days_from_ce() as u64;
                let attempt = (day, now.hour());
                let Ok(_lock) = operation_lock(&instance) else {
                    return last_attempt;
                };
                if portability::update_fence::check(&instance).is_err() {
                    return last_attempt;
                }
                let Ok(mut settings) = moss_backup::settings::read(&instance) else {
                    return last_attempt;
                };
                if !instance.join(moss_backup::settings::FILE).exists() {
                    // Installing after today's scheduled hour must not race the first visit.
                    // Before that hour, today's first scheduled backup is still ahead.
                    settings.last_day = settings.hour.filter(|h| now.hour() >= *h).map(|_| day);
                    let _ = settings.save(&instance);
                    return last_attempt;
                }
                if settings.hour.is_none_or(|h| now.hour() < h)
                    || settings.last_day == Some(day)
                    || last_attempt == Some(attempt)
                {
                    return last_attempt;
                }
                let captured = key_status(&instance).and_then(|()| {
                    let install = installation().map_err(|_| "app_backup_unavailable")?;
                    let bundle = bundled_db::cluster::Bundle::new(&install.join("postgres"))
                        .map_err(|_| "app_backup_unavailable")?;
                    scheduled_capture(
                        || moss_backup::capture::backup(&instance, &bundle, None).map(|_| ()),
                        || moss_backup::ledger::prune(&instance).map(|_| ()),
                    )
                });
                settings.problem = captured.err();
                if settings.problem.is_none() {
                    settings.last_day = Some(day);
                }
                let _ = settings.save(&instance);
                Some(attempt)
            })
            .await
            .unwrap_or(last_attempt);
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
    });
}
/// Runs the scheduled capture and prune, logging and returning the cause of a failure.
fn scheduled_capture(
    capture: impl FnOnce() -> Result<(), String>,
    prune: impl FnOnce() -> Result<(), String>,
) -> Result<(), &'static str> {
    capture().map_err(|e| log_failure("capture", &e))?;
    prune().map_err(|e| log_failure("prune", &e))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forced_capture_failure_records_its_cause_without_the_path() {
        let error =
            "C:\\Users\\someone\\backups\\x.partial: There is not enough space (os error 112)";
        let result = scheduled_capture(|| Err(error.into()), || Ok(()));
        assert_eq!(result, Err("app_backup_disk_full"));
        let line = failure_line("capture", error);
        assert!(line.contains("app_backup_disk_full") && line.contains("os_error=112"));
        assert!(!line.contains("someone") && !line.contains("partial"));
    }
    #[test]
    fn failure_causes_are_sorted_plainly() {
        assert_eq!(
            backup_cause("x: Permission denied"),
            "app_backup_permission"
        );
        assert_eq!(
            backup_cause("database connection refused"),
            "app_backup_database"
        );
        assert_eq!(
            backup_cause("FATAL: terminating connection"),
            "app_backup_database"
        );
        assert_eq!(
            backup_cause("hold the app tables for the backup: ERROR: lock timeout"),
            "app_backup_database"
        );
        assert_eq!(backup_cause("archive: broken pipe"), "app_backup_failed");
        assert_eq!(backup_cause("write fence: busy"), "app_backup_failed");
    }
    #[test]
    fn a_recorded_cause_survives_saving_and_reading_the_settings() {
        let instance =
            std::env::temp_dir().join(format!("moss-backup-cause-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&instance).unwrap();
        for code in [
            "app_backup_disk_full",
            "app_backup_permission",
            "app_backup_database",
            "app_backup_failed",
        ] {
            let settings = moss_backup::settings::Settings {
                problem: Some(code),
                ..Default::default()
            };
            settings.save(&instance).unwrap();
            let read = moss_backup::settings::read(&instance).unwrap();
            assert_eq!(read.problem, Some(code));
            assert_eq!(read.json(&instance)["problem"], code);
        }
        std::fs::remove_dir_all(instance).unwrap();
    }
}
