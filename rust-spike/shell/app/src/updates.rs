//! This server / Updates, for admins. Checks the signed feed, installs a found release through
//! a detached helper that survives the restart, and reports server health as counts and sizes.
use crate::module_admin::{require_admin_for, say, Admin};
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use moss_launcher::app_update::{message, now, Updates};
use moss_network::config::{private_read, private_write};
use safety_core::{access::AccessContext, db::DataContext};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

/// Durable install state in the program folder, shared by the old and new server.
const INSTALL: &str = "update-install.json";
const INSTALL_LOCK: &str = "update-install.lock";
/// A running record younger than this belongs to a helper that may not hold its lock yet.
const START_GRACE_SECS: u64 = 30;
/// The job loop sleeps 2 s between rounds; a quiet loop this long means it is stuck.
const JOBS_QUIET_SECS: u64 = 60;
/// The loop stamps its beat before each job, so a job running past this reads as stuck.
const JOB_RUN_LIMIT_SECS: u64 = 30 * 60;
const STOPPED: &str = "app_update_stopped";

const ADMIN_ONLY: &str = "Only an admin can see or change updates. Ask an admin.";

async fn require_admin(admin: &Admin, access: &AccessContext) -> Result<(), Response> {
    require_admin_for(admin, access, ADMIN_ONLY).await
}

pub struct Server {
    pub admin: Arc<Admin>,
    /// The chat helper's folder, when this server has one.
    pub runner: Option<PathBuf>,
    /// Unix seconds when this server started.
    pub started: u64,
    /// Held by a check, and by an install while it starts, so the two never overlap.
    busy: Arc<tokio::sync::Mutex<()>>,
    /// True while an install holds `busy`, so a second install can be told apart from a check.
    installing: Arc<std::sync::atomic::AtomicBool>,
}

impl Server {
    pub fn new(admin: Arc<Admin>, runner: Option<PathBuf>) -> Self {
        Self {
            admin,
            runner,
            started: now(),
            busy: Arc::new(tokio::sync::Mutex::new(())),
            installing: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

pub fn routes(server: Arc<Server>) -> Router {
    Router::new()
        .route("/api/updates", get(row))
        .route("/api/updates/check", post(check))
        .route("/api/updates/install", post(install))
        .route("/api/server/health", get(health))
        .with_state(server)
}

/// An installed Moss runs from `programs/versions/<version>`; a build folder has none.
fn updates(instance: &Path) -> Option<Updates> {
    let exe = std::env::current_exe().ok()?;
    Updates::new(exe.parent()?, instance)
}

fn row_for(updates: Option<&Updates>) -> Value {
    let Some(updates) = updates else {
        return json!({"version":null,"checkedAt":null,"latest":null,"failed":false,
                      "checkError":null,"install":null,"canUpdate":false});
    };
    let mut row = updates.version_row();
    row["failed"] = json!(row["failed"].as_bool().unwrap_or(false));
    row["install"] = install_state(updates);
    row["canUpdate"] = json!(updates.config().is_some());
    row
}

async fn row(
    State(server): State<Arc<Server>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&server.admin, &access).await {
        return response;
    }
    let instance = server.admin.instance.clone();
    match tokio::task::spawn_blocking(move || row_for(updates(&instance).as_ref())).await {
        Ok(row) => Json(row).into_response(),
        Err(_) => say(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Couldn't read update status",
        ),
    }
}

async fn check(
    State(server): State<Arc<Server>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&server.admin, &access).await {
        return response;
    }
    let Some(updates) = updates(&server.admin.instance) else {
        return say(
            StatusCode::CONFLICT,
            "This copy of Moss can't update itself.",
        );
    };
    let Ok(_one) = server.busy.clone().try_lock_owned() else {
        return busy_row(&server, "Moss is already checking or installing an update.").await;
    };
    let checked = tokio::task::spawn_blocking(move || {
        // The lock lives as long as the work, even if the request is dropped.
        let _one = _one;
        if install_running(&updates) {
            return Err(row_with_busy(&updates, "An update is already installing."));
        }
        // A failed check is still a row: it keeps the last release found and carries the cause.
        let _ = updates.run_check();
        Ok(row_for(Some(&updates)))
    })
    .await;
    match checked {
        Ok(Ok(row)) | Ok(Err(row)) => Json(row).into_response(),
        Err(_) => say(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Couldn't check for updates.",
        ),
    }
}

fn row_with_busy(updates: &Updates, text: &str) -> Value {
    let mut row = row_for(Some(updates));
    row["busy"] = json!(text);
    row
}

/// The answer to a second check: the saved row plus the reason nothing ran.
async fn busy_row(server: &Server, text: &'static str) -> Response {
    let instance = server.admin.instance.clone();
    match tokio::task::spawn_blocking(move || {
        let updates = updates(&instance);
        let mut row = row_for(updates.as_ref());
        row["busy"] = json!(text);
        row
    })
    .await
    {
        Ok(row) => Json(row).into_response(),
        Err(_) => say(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Couldn't check for updates.",
        ),
    }
}

async fn install(
    State(server): State<Arc<Server>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&server.admin, &access).await {
        return response;
    }
    use std::sync::atomic::Ordering::SeqCst;
    let instance = server.admin.instance.clone();
    // The flag is the install gate, so no gap lets a second install look like a check.
    if server.installing.swap(true, SeqCst) {
        let answer = tokio::task::spawn_blocking(move || {
            let updates = updates(&instance)?;
            Some(already_running(&updates).unwrap_or_else(|| synthetic_running(&updates)))
        })
        .await;
        return match answer {
            Ok(Some(state)) => (StatusCode::ACCEPTED, Json(state)).into_response(),
            _ => say(StatusCode::CONFLICT, "An update is already installing."),
        };
    }
    let Ok(one) = server.busy.clone().try_lock_owned() else {
        server.installing.store(false, SeqCst);
        return say(
            StatusCode::CONFLICT,
            "Moss is checking for updates. Try again in a moment.",
        );
    };
    let installing = server.installing.clone();
    let started = tokio::task::spawn_blocking(move || {
        let _one = one;
        let state = start(&instance);
        installing.store(false, SeqCst);
        state
    })
    .await;
    match started {
        Ok(Ok(state)) => (StatusCode::ACCEPTED, Json(state)).into_response(),
        Ok(Err(text)) => say(StatusCode::CONFLICT, text),
        Err(_) => say(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Couldn't start the update.",
        ),
    }
}

/// Process creation flags for the Windows install helper: no console (detached, no window), its
/// own process group, and optionally a breakaway from the server's job object.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_flags(breakaway: bool) -> u32 {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let base = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
    if breakaway {
        base | CREATE_BREAKAWAY_FROM_JOB
    } else {
        base
    }
}

/// Starts the install helper. The release comes from the saved check, never the request.
fn start(instance: &Path) -> Result<Value, &'static str> {
    let updates = updates(instance).ok_or("This copy of Moss can't update itself.")?;
    updates
        .config()
        .ok_or("Updates aren't set up on this server.")?;
    let from = updates.current();
    let row = updates.version_row();
    if row["latest"].as_str().is_none_or(|latest| latest == from) {
        return Err("Check for updates first.");
    }
    let Ok(held) = lock(&updates.programs) else {
        return already_running(&updates).ok_or("An update is already installing.");
    };
    if install_running(&updates) {
        return already_running(&updates).ok_or("An update is already installing.");
    }
    let executable = std::env::current_exe().map_err(|_| "Couldn't start the update.")?;
    // A systemd service kills remaining members of its cgroup when its main process exits.
    // Move the helper into its own scope before the updater stops this server.
    #[cfg(target_os = "linux")]
    let mut command = if std::env::var_os("INVOCATION_ID").is_some() {
        let mut command = Command::new("systemd-run");
        command
            .args(["--user", "--scope", "--quiet"])
            .arg(&executable);
        command
    } else {
        Command::new(&executable)
    };
    #[cfg(not(target_os = "linux"))]
    let mut command = Command::new(&executable);
    // Positional folder, never `--instance`: the helper must not hold the consumer guard the
    // updater drains.
    command
        .arg("update-install")
        .arg(instance)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    // Try to leave the server's job object first, so a job that kills its members on close
    // cannot take the helper down with the server it is about to stop.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_flags(true));
    }
    let state = json!({"state":"running","from":from,"startedAt":now(),"finished":0});
    write_install(&updates.programs, &state).map_err(|_| "Couldn't start the update.")?;
    // The helper takes the lock itself; the start grace covers the gap.
    drop(held);
    let spawned = command.spawn();
    // A job that forbids breakaway refuses the flag; start without it rather than not at all.
    #[cfg(windows)]
    let spawned = match spawned {
        Ok(child) => Ok(child),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            use std::os::windows::process::CommandExt;
            command.creation_flags(windows_flags(false));
            command.spawn()
        }
        Err(error) => Err(error),
    };
    let mut child = spawned.map_err(|_| {
        let _ = write_install(
            &updates.programs,
            &json!({"state":"failed","from":from,"code":STOPPED}),
        );
        "Couldn't start the update."
    })?;
    // Reap without keeping the request alive.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(public(&state))
}

/// The answer to an install asked for while one runs: that install's own saved state.
fn already_running(updates: &Updates) -> Option<Value> {
    let mut state = install_state(updates);
    (state["state"] == "running").then(|| {
        state["alreadyRunning"] = json!(true);
        state
    })
}

/// A running state for an install that has claimed the gate but not yet written its record.
fn synthetic_running(updates: &Updates) -> Value {
    json!({"state":"running","from":updates.current(),"startedAt":now(),"finished":0,
           "alreadyRunning":true})
}

/// The `moss-server update-install <instance>` helper. Runs the updater and records progress
/// where the restarted server can read it.
pub fn installer(instance: PathBuf) -> bool {
    let Some(updates) = updates(&instance) else {
        return false;
    };
    let Ok(_held) = lock(&updates.programs) else {
        return false;
    };
    let saved = read_install(&updates.programs).unwrap_or(Value::Null);
    let from = saved["from"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| updates.current());
    let started = saved["startedAt"].as_u64().unwrap_or_else(now);
    let programs = updates.programs.clone();
    let result = updates.run_apply(|done| {
        let _ = write_install(
            &programs,
            &json!({"state":"running","from":from,"startedAt":started,"finished":done}),
        );
    });
    let end = match &result {
        Ok(version) => json!({"state":"done","from":from,"version":version,"finishedAt":now()}),
        Err(failure) => json!({"state":"failed","from":from,"code":failure.code}),
    };
    write_install(&programs, &end).is_ok() && result.is_ok()
}

fn lock(programs: &Path) -> Result<fs::File, ()> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(programs.join(INSTALL_LOCK)).map_err(|_| ())?;
    match portability::file_lock::try_exclusive(&file) {
        Ok(true) => Ok(file),
        _ => Err(()),
    }
}

fn read_install(programs: &Path) -> Option<Value> {
    serde_json::from_slice(&private_read(&programs.join(INSTALL)).ok()?).ok()
}

fn write_install(programs: &Path, state: &Value) -> Result<(), String> {
    private_write(&programs.join(INSTALL), state.to_string().as_bytes())
}

fn install_running(updates: &Updates) -> bool {
    install_state(updates)["state"] == "running"
}

/// The saved install state, settled when its helper is gone without a final word.
fn install_state(updates: &Updates) -> Value {
    let Some(mut saved) = read_install(&updates.programs) else {
        return Value::Null;
    };
    let old = now().saturating_sub(saved["startedAt"].as_u64().unwrap_or(0)) > START_GRACE_SECS;
    if saved["state"] == "running" && old {
        if let Ok(_free) = lock(&updates.programs) {
            let current = updates.current();
            saved = if saved["from"].as_str().is_some_and(|from| from != current) {
                json!({"state":"done","from":saved["from"],"version":current,"finishedAt":now()})
            } else {
                json!({"state":"failed","from":saved["from"],"code":STOPPED})
            };
            let _ = write_install(&updates.programs, &saved);
        }
    }
    public(&saved)
}

/// Rebuilds the public projection rather than returning a file's arbitrary fields.
fn public(saved: &Value) -> Value {
    match saved["state"].as_str() {
        Some("running") => json!({"state":"running","from":saved["from"],
            "startedAt":saved["startedAt"],"finished":saved["finished"].as_u64().unwrap_or(0)}),
        Some("done") => json!({"state":"done","from":saved["from"],"version":saved["version"],
            "finishedAt":saved["finishedAt"]}),
        Some("failed") => {
            let code = saved["code"].as_str().unwrap_or(STOPPED);
            let text = match code {
                STOPPED => "The update stopped before it finished.",
                "app_update_check_failed" => "Couldn't start the update.",
                code => message(code),
            };
            json!({"state":"failed","from":saved["from"],"message":text})
        }
        _ => Value::Null,
    }
}

async fn health(
    State(server): State<Arc<Server>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(response) = require_admin(&server.admin, &access).await {
        return response;
    }
    let database = match DataContext::open(&server.admin.platform.app, &access).await {
        Ok(cx) => cx
            .db()
            .query_one("SELECT pg_database_size(current_database())", &[])
            .await
            .ok()
            .map(|row| row.get::<_, i64>(0)),
        Err(_) => None,
    };
    let instance = server.admin.instance.clone();
    let runner = server.runner.clone();
    let local = tokio::task::spawn_blocking(move || {
        let backups = moss_backup::settings::read(&instance)
            .ok()
            .and_then(|s| s.folder)
            .unwrap_or_else(|| instance.join(moss_backup::BACKUPS_FOLDER));
        let version = updates(&instance).map(|u| u.current());
        json!({
            "version": version,
            "disks": [disk("Data folder", &instance), disk("Backup folder", &backups)],
            "chatHelper": chat_helper(runner.as_deref()),
        })
    })
    .await
    .unwrap_or(Value::Null);
    Json(json!({
        "version": local["version"],
        "startedAt": server.started,
        "now": now(),
        "disks": local["disks"],
        "database": database.map_or(json!({"error":true}), |bytes| json!({"bytes":bytes})),
        "helpers": [
            {"name":"Background jobs","state":jobs_state(crate::HOST_JOBS.get().is_some())},
            {"name":"Chat helper","state":local["chatHelper"]},
        ],
    }))
    .into_response()
}

/// Free and total bytes on the drive that holds a folder. Never lists what is inside it.
fn disk(name: &str, folder: &Path) -> Value {
    // A backup folder that does not exist yet lives on its parent's drive.
    let probe = folder.ancestors().find(|p| p.exists()).unwrap_or(folder);
    match (
        portability::disk::free_bytes(probe),
        portability::disk::total_bytes(probe),
    ) {
        (Ok(free), Ok(total)) if total > 0 => json!({"name":name,"free":free,"total":total}),
        _ => json!({"name":name,"error":true}),
    }
}

fn jobs_state(started: bool) -> &'static str {
    if !started {
        return "off";
    }
    read_jobs(moss_host_jobs::liveness::snapshot(), now())
}

fn read_jobs(beat: moss_host_jobs::liveness::Snapshot, now: u64) -> &'static str {
    let Some(last) = beat.last else {
        return "starting";
    };
    let age = now.saturating_sub(last);
    let limit = if beat.busy {
        JOB_RUN_LIMIT_SECS
    } else {
        JOBS_QUIET_SECS
    };
    if age > limit {
        "stuck"
    } else if beat.busy {
        "running"
    } else if !beat.queue_ok {
        "queue"
    } else {
        "running"
    }
}

fn chat_helper(root: Option<&Path>) -> &'static str {
    let Some(root) = root else {
        return "off";
    };
    let ready = fs::read_to_string(root.join("runner.secret")).is_ok()
        && moss_agents::ipc::runner_address(root)
            .is_some_and(|address| moss_agents::ipc::StdStream::connect(&address).is_ok());
    if ready {
        "running"
    } else {
        "stopped"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programs() -> (PathBuf, Updates) {
        let root = std::env::temp_dir().join(format!("moss-updates-{}", uuid::Uuid::new_v4()));
        let install = root.join("versions/7.1.0");
        fs::create_dir_all(&install).unwrap();
        fs::write(root.join("current"), "7.1.0\n").unwrap();
        let updates = Updates::new(&install, &root.join("instance")).unwrap();
        (root, updates)
    }

    #[test]
    fn row_reads_the_version_and_the_saved_check() {
        let (root, updates) = programs();
        let row = row_for(Some(&updates));
        assert_eq!(row["version"], "7.1.0");
        assert!(row["checkedAt"].is_null());
        assert_eq!(row["canUpdate"], false);
        private_write(
            &root.join("update-check.json"),
            br#"{"checkedAt":100,"latest":"7.2.0","failed":false}"#,
        )
        .unwrap();
        let row = row_for(Some(&updates));
        assert_eq!(
            (row["checkedAt"].as_u64(), row["latest"].as_str()),
            (Some(100), Some("7.2.0"))
        );
        assert!(row_for(None)["version"].is_null());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_stale_running_install_settles_once_its_helper_is_gone() {
        let (root, updates) = programs();
        let fresh = json!({"state":"running","from":"7.1.0","startedAt":now(),"finished":2});
        write_install(&root, &fresh).unwrap();
        assert_eq!(install_state(&updates)["state"], "running");

        let stale = json!({"state":"running","from":"7.1.0","startedAt":1,"finished":2});
        write_install(&root, &stale).unwrap();
        let held = lock(&root).unwrap();
        assert_eq!(
            install_state(&updates)["state"],
            "running",
            "helper still holds the lock"
        );
        drop(held);
        let settled = install_state(&updates);
        assert_eq!(settled["state"], "failed");
        assert_eq!(settled["message"], "The update stopped before it finished.");

        write_install(&root, &stale).unwrap();
        fs::write(root.join("current"), "7.2.0\n").unwrap();
        let settled = install_state(&updates);
        assert_eq!(
            (settled["state"].as_str(), settled["version"].as_str()),
            (Some("done"), Some("7.2.0"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_second_install_gets_the_running_one_not_an_error() {
        let (root, updates) = programs();
        let running = json!({"state":"running","from":"7.1.0","startedAt":now(),"finished":3});
        write_install(&root, &running).unwrap();
        let answer = already_running(&updates).unwrap();
        assert_eq!(
            (answer["state"].as_str(), answer["finished"].as_u64()),
            (Some("running"), Some(3))
        );
        assert_eq!(answer["alreadyRunning"], true);
        let idle = json!({"state":"failed","from":"7.1.0","code":STOPPED});
        write_install(&root, &idle).unwrap();
        assert!(
            already_running(&updates).is_none(),
            "no running install, no running answer"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_windows_helper_asks_to_leave_the_servers_job_and_can_fall_back() {
        let with = windows_flags(true);
        let without = windows_flags(false);
        assert_eq!(
            with & 0x0100_0000,
            0x0100_0000,
            "breakaway flag requested first"
        );
        assert_eq!(without & 0x0100_0000, 0, "fallback has no breakaway flag");
        assert_eq!(
            with & !0x0100_0000,
            without,
            "fallback keeps every other flag"
        );
        assert_eq!(without & 0x0000_0008, 0x0000_0008, "detached");
    }

    #[tokio::test]
    async fn a_check_and_an_install_share_one_lock() {
        let busy = Arc::new(tokio::sync::Mutex::new(()));
        let first = busy.clone().try_lock_owned().unwrap();
        assert!(
            busy.clone().try_lock_owned().is_err(),
            "second caller must be refused"
        );
        drop(first);
        assert!(busy.clone().try_lock_owned().is_ok());
    }

    #[test]
    fn the_public_state_never_echoes_the_file() {
        let failed = public(
            &json!({"state":"failed","from":"7.1.0","code":"app_update_verify_failed",
            "stderr":"secret detail"}),
        );
        assert_eq!(failed["message"], "This update is not signed by Moss.");
        assert!(failed.get("stderr").is_none() && failed.get("code").is_none());
        assert!(public(&json!({"state":"other"})).is_null());
    }

    #[test]
    fn a_missing_backup_folder_reports_its_drive() {
        let root = std::env::temp_dir();
        let shown = disk("Backup folder", &root.join("moss-not-made-yet/backups"));
        assert!(shown["total"].as_u64().unwrap() >= shown["free"].as_u64().unwrap());
    }

    #[test]
    fn jobs_that_never_started_read_as_off() {
        assert_eq!(jobs_state(false), "off");
        assert_eq!(chat_helper(None), "off");
    }

    #[test]
    fn a_job_that_never_finishes_reads_as_stuck() {
        use moss_host_jobs::liveness::Snapshot;
        let beat = |busy, queue_ok| Snapshot {
            last: Some(1_000),
            queue_ok,
            busy,
        };
        assert_eq!(
            read_jobs(
                Snapshot {
                    last: None,
                    queue_ok: false,
                    busy: false
                },
                1_000
            ),
            "starting"
        );
        assert_eq!(read_jobs(beat(true, true), 1_000 + 20 * 60), "running");
        assert_eq!(
            read_jobs(beat(true, true), 1_000 + JOB_RUN_LIMIT_SECS + 1),
            "stuck"
        );
        assert_eq!(
            read_jobs(beat(false, true), 1_000 + JOBS_QUIET_SECS + 1),
            "stuck"
        );
        assert_eq!(read_jobs(beat(false, false), 1_010), "queue");
        assert_eq!(read_jobs(beat(false, true), 1_010), "running");
    }
}
