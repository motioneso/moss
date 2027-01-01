//! Lets an authenticated instance administrator manage signed modules through a one-shot
//! installer child. The supervisor supplies its database login for that child invocation;
//! management responses project catalog and operation records.
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use moss_launcher::runtime::quiet_command;
use safety_core::{access::AccessContext, db::DataContext, http::Platform};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

pub const REGISTRY_FILE: &str = "registry.json";

pub struct Admin {
    pub(crate) refresh_report: std::sync::Mutex<Option<crate::module_refresh::Report>>,
    pub(crate) refresh_generation: std::sync::atomic::AtomicU64,
    pub platform: Arc<Platform>,
    pub instance: PathBuf,
    /// One install at a time; a second request waits.
    pub(crate) gate: tokio::sync::Mutex<()>,
    pub(crate) active: std::sync::Mutex<std::collections::BTreeSet<String>>,
    /// The folder asked for and the state of the running or last backup folder move.
    pub(crate) folder_move:
        std::sync::Mutex<Option<(std::path::PathBuf, crate::backups::FolderMove)>>,
}

impl Admin {
    pub fn new(platform: Arc<Platform>, instance: PathBuf) -> Self {
        Self {
            refresh_report: Default::default(),
            refresh_generation: Default::default(),
            platform,
            instance,
            gate: tokio::sync::Mutex::new(()),
            active: Default::default(),
            folder_move: Default::default(),
        }
    }
}

pub fn routes(admin: Arc<Admin>) -> Router {
    // An updater's trial must not continue an interrupted module change.
    if crate::trial::data_copy().is_none() {
        crate::module_lifecycle::resume_pending(admin.clone());
    }
    Router::new()
        .route("/api/modules", get(list))
        .route("/api/modules/plan", post(plan))
        .route("/api/modules/install", post(install))
        .merge(crate::module_management::routes())
        .merge(crate::module_catalog_view::routes())
        .merge(crate::module_install_requests::routes())
        .merge(crate::module_updates::routes())
        .merge(crate::module_policy::routes())
        .merge(crate::module_keys::routes())
        .merge(crate::module_registries::routes())
        .merge(crate::module_lists::routes())
        .merge(crate::module_lifecycle::routes())
        .merge(crate::module_local::routes())
        .merge(crate::module_trust::routes())
        .merge(crate::module_package_import::routes())
        .with_state(admin)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pick {
    module: String,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    approve: bool,
    /// The version the owner reviewed. An approved install must name it.
    #[serde(default)]
    version: Option<String>,
}

pub(crate) fn say(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Only the two declared custody codes cross the child boundary. Rebuild the
/// remedy locally rather than reflecting arbitrary child stderr into a response.
pub(crate) fn custody_child_error(stderr: &[u8]) -> Option<keystore::custody::CustodyError> {
    String::from_utf8_lossy(stderr).lines().find_map(|line| {
        let line = line.strip_prefix("moss-server: ").unwrap_or(line);
        if line.starts_with("app_keystore_locked:") {
            Some(keystore::custody::CustodyError::Locked)
        } else if line.starts_with("app_keystore_unavailable:") {
            Some(keystore::custody::CustodyError::Unavailable(String::new()))
        } else {
            None
        }
    })
}

pub(crate) fn custody_response(error: &anyhow::Error) -> Option<Response> {
    error
        .downcast_ref::<keystore::custody::CustodyError>()
        .map(|error| say(StatusCode::UNPROCESSABLE_ENTITY, &error.to_string()))
}

pub(crate) async fn require_admin(admin: &Admin, access: &AccessContext) -> Result<(), Response> {
    require_admin_for(admin, access, "Only the instance owner can manage modules").await
}

/// Same check as `require_admin`, with the refusal worded for the screen that asked.
pub(crate) async fn require_admin_for(
    admin: &Admin,
    access: &AccessContext,
    refusal: &'static str,
) -> Result<(), Response> {
    let refuse = || say(StatusCode::FORBIDDEN, refusal);
    let cx = DataContext::open(&admin.platform.app, access)
        .await
        .map_err(|_| refuse())?;
    let row = cx
        .db()
        .query_opt(
            "SELECT is_instance_admin FROM app.get_user_by_id($1::uuid)",
            &[&access.actor_user_id()],
        )
        .await
        .map_err(|_| refuse())?;
    match row {
        Some(row) if row.get::<_, bool>(0) => Ok(()),
        _ => Err(refuse()),
    }
}

fn program(name: &str) -> Command {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    if cfg!(target_os = "linux") && dir.join("runtime").exists() {
        let mut command = quiet_command(dir.join("moss-run"));
        command.arg(name);
        command
    } else {
        quiet_command(dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
    }
}

/// The elevated database address, read fresh for one run.
pub(crate) fn elevated_url(instance: &Path) -> Result<String, &'static str> {
    // A gate points this at a stand-in; a real install always uses the bundled program.
    let mut supervisor = match std::env::var_os("MOSS_DB_PROGRAM") {
        Some(path) => quiet_command(path),
        None => program("moss-db"),
    };
    let output = supervisor
        .args(["credentials", "--module-install", "--root"])
        .arg(moss_launcher::database::database_root(instance))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "The database program is missing")?;
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "This instance cannot install modules")?;
    value["install_url"]
        .as_str()
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
        .ok_or("This instance cannot install modules")
}

/// Runs the installer child and returns its output. Messages are short and never carry an address.
fn run(
    instance: &Path,
    registry: &crate::module_sources::Registry,
    extra: &[String],
    modules: &[String],
    actor: &str,
) -> Result<String, String> {
    let url = elevated_url(instance).map_err(str::to_owned)?;
    let exe = std::env::current_exe().map_err(|_| "Cannot find the installer".to_owned())?;
    let mut command = quiet_command(exe);
    command
        .arg("install-module")
        .arg("--instance")
        .arg(instance)
        .args(["--registry-id", &registry.id])
        .args(["--actor", actor]);
    match (&registry.folder, &registry.url) {
        (Some(folder), None) => command.arg("--registry-folder").arg(folder),
        (None, Some(url)) => command.args(["--registry-url", url]),
        _ => return Err("The module registry settings are not valid".into()),
    };
    command
        .args(["--root-key", &registry.root_key])
        .args(["--first-party-key", &registry.first_party_key])
        .args(extra)
        .args(modules)
        .env(crate::module_install::INSTALL_URL_VARIABLE, url)
        .stdin(Stdio::null());
    collect(command)
}

/// Installs a reviewed cached module through the same one-shot child, with no registry.
pub(crate) fn run_bundled(
    instance: &Path,
    operation: &str,
    module: &str,
    actor: &str,
) -> Result<String, String> {
    let url = elevated_url(instance).map_err(str::to_owned)?;
    let exe = std::env::current_exe().map_err(|_| "Cannot find the installer".to_owned())?;
    let mut command = quiet_command(exe);
    command
        .arg("install-module")
        .arg("--bundled")
        .arg("--instance")
        .arg(instance)
        .args(["--actor", actor])
        .args(["--operation", operation])
        .arg(module)
        .env(crate::module_install::INSTALL_URL_VARIABLE, url)
        .stdin(Stdio::null());
    collect(command)
}

fn collect(mut command: Command) -> Result<String, String> {
    let kind = if command.get_args().any(|a| a == "--bundled") {
        "bundled"
    } else {
        "registry"
    };
    safety_core::diag::note("modules", "installer-started", &[("kind", kind)]);
    let output = command.output().map_err(|_| {
        safety_core::diag::fail(
            "modules",
            "installer-failed",
            "the installer program could not be started",
        );
        "Cannot start the installer".to_owned()
    })?;
    if output.status.success() {
        safety_core::diag::note("modules", "installer-finished", &[("kind", kind)]);
    } else {
        let code = output
            .status
            .code()
            .map_or_else(|| "signal".to_owned(), |c| c.to_string());
        safety_core::diag::fail_with(
            "modules",
            "installer-failed",
            "the installer program exited with an error; its own message is not logged",
            &[("kind", kind), ("exit", &code)],
        );
    }
    // Real-server fixtures need full helper errors, including successful refreshes
    // reporting individual failures. This private stderr never changes the API error.
    if std::env::var_os("MOSS_TEST_REFRESH_DIAGNOSTICS").is_some() {
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
    }
    if output.status.success() {
        return String::from_utf8(output.stdout).map_err(|_| "Unreadable installer output".into());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let line = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty() && !l.contains("postgres://"))
        .unwrap_or("The installer failed");
    Err(line
        .trim_start_matches("moss-server: ")
        .chars()
        .take(300)
        .collect())
}

/// Failure line for the host log. The public reply stays generic; this names the cause.
pub(crate) fn failure_line(label: &str, error: impl std::fmt::Display) -> String {
    format!("{label}: {error:#}")
}

/// Always-on host log of why a module screen request failed.
pub(crate) fn log_failure(label: &str, error: impl std::fmt::Display) {
    eprintln!("{}", failure_line(label, error));
    safety_core::diag::fail_with(
        "modules",
        "request-failed",
        "a module screen request failed; the line above names the cause",
        &[("what", label)],
    );
}

pub(crate) fn run_json(
    instance: &Path,
    registry: &crate::module_sources::Registry,
    extra: &[String],
    modules: &[String],
    actor: &str,
) -> Result<Value, String> {
    let text = run(instance, registry, extra, modules, actor)?;
    // Legacy installs print a human result; read-only calls and operations print JSON.
    Ok(serde_json::from_str(text.lines().last().unwrap_or("")).unwrap_or(json!({"ok":true})))
}

async fn call(
    admin: Arc<Admin>,
    access: AccessContext,
    source: Option<String>,
    extra: Vec<String>,
    modules: Vec<String>,
) -> Response {
    let _one_at_a_time = admin.gate.lock().await;
    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }
    let registry = match crate::module_sources::select(&admin.instance, source.as_deref()) {
        Ok(registry) => registry,
        Err(_) => {
            return say(
                StatusCode::BAD_REQUEST,
                "The source registry is not configured",
            )
        }
    };
    let instance = admin.instance.clone();
    let actor = access.actor_user_id().to_string();
    match tokio::task::spawn_blocking(move || {
        run_json(&instance, &registry, &extra, &modules, &actor)
    })
    .await
    {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(message)) => say(StatusCode::UNPROCESSABLE_ENTITY, &message),
        Err(_) => say(StatusCode::INTERNAL_SERVER_ERROR, "The installer stopped"),
    }
}

async fn list(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(refused) = require_admin(&admin, &access).await {
        return refused;
    }
    call(admin, access, None, vec!["--list".into()], vec![]).await
}

pub(crate) fn valid_name(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric())
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_')
}

async fn plan(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
    Json(pick): Json<Pick>,
) -> Response {
    if let Err(refused) = require_admin(&admin, &access).await {
        return refused;
    }
    if !valid_name(&pick.module) {
        return say(StatusCode::BAD_REQUEST, "Invalid module name");
    }
    call(
        admin,
        access,
        pick.source,
        vec!["--plan".into()],
        vec![pick.module],
    )
    .await
}

/// Without `approve` the installer refuses a module that asks for permissions, so the owner
/// always sees them (through the plan call) before anything is installed.
async fn install(
    State(admin): State<Arc<Admin>>,
    Extension(access): Extension<AccessContext>,
    Json(pick): Json<Pick>,
) -> Response {
    if let Err(refused) = require_admin(&admin, &access).await {
        return refused;
    }
    if !valid_name(&pick.module) {
        return say(StatusCode::BAD_REQUEST, "Invalid module name");
    }
    let mut extra: Vec<String> = vec![];
    if pick.approve {
        // Approval covers only the version that was previewed.
        let Some(version) = pick.version.as_deref().filter(|v| valid_name(v)) else {
            return say(StatusCode::BAD_REQUEST, "Name the version you reviewed");
        };
        extra.extend([
            "--approve".to_owned(),
            "--version".to_owned(),
            version.to_owned(),
        ]);
    }
    call(admin, access, pick.source, extra, vec![pick.module]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_lines_carry_the_full_cause_chain() {
        let error = anyhow::anyhow!("inner cause").context("outer step");
        assert_eq!(
            failure_line("Module review failed", error),
            "Module review failed: outer step: inner cause"
        );
    }

    #[test]
    fn module_names_cannot_smuggle_options() {
        assert!(valid_name("people"));
        assert!(valid_name("acme.notes-2"));
        assert!(!valid_name("--approve"));
        assert!(!valid_name("-x"));
        assert!(!valid_name(""));
        assert!(!valid_name("a b"));
    }

    #[tokio::test]
    async fn custody_child_failure_reaches_the_http_response_with_its_remedy() {
        for (code, remedy) in [
            ("app_keystore_locked", "Unlock your key store"),
            ("app_keystore_unavailable", "Check your key store"),
        ] {
            let stderr = format!("moss-server: {code}: child-only detail\n");
            let error: anyhow::Error = custody_child_error(stderr.as_bytes()).unwrap().into();
            let response = custody_response(&error.context("child stopped")).unwrap();
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
            let body = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            let message = body["error"].as_str().unwrap();
            assert!(message.contains(code));
            assert!(message.contains(remedy));
            assert!(!message.contains("child-only detail"));
        }
        assert!(custody_child_error(b"untrusted text mentioning app_keystore_locked:").is_none());
        assert!(custody_response(&anyhow::anyhow!("unrelated failure")).is_none());
    }
}
