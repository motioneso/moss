//! Database lifecycle shared by first-run setup and the login service.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};
pub const DATABASE_FOLDER: &str = "database";
const READY_TIMEOUT: Duration = Duration::from_secs(180);
// A fresh Windows VM needed over four minutes for initdb and the first migrations.
// Keep ordinary restarts bounded separately from this one-time database creation.
const FIRST_START_READY_TIMEOUT: Duration = Duration::from_secs(600);
const WATCH_POLL: Duration = Duration::from_secs(3);
const START_POLL: Duration = Duration::from_millis(250);
const FIRST_RESTART_WAIT: Duration = Duration::from_secs(2);
const LONGEST_RESTART_WAIT: Duration = Duration::from_secs(30);
const HEALTHY_AFTER: Duration = Duration::from_secs(60);
const ABANDON_LIMIT: Duration = Duration::from_secs(30);
/// Longest one status answer may take before a start gives up on it.
const STATUS_LIMIT: Duration = Duration::from_secs(60);
/// The same limit for the watcher, which holds up the service loop while it waits.
const WATCH_STATUS_LIMIT: Duration = Duration::from_secs(5);
#[derive(Debug)]
pub enum Failure {
    Other,
    NoDatabaseProgram,
    DatabaseFailed,
}
/// Database supervisors this app started, kept so they are reaped when they exit.
static STARTED: std::sync::Mutex<Vec<Child>> = std::sync::Mutex::new(Vec::new());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SupervisorState {
    /// No supervisor holds the install lock.
    Stopped,
    /// A supervisor holds the lock and is migrated and accepting connections.
    Ready,
    /// A supervisor holds the lock, but is starting, migrating, or stopping.
    NotReady,
}

/// The private Windows database boundary accepts ordinary drive paths, never device
/// namespaces. The service canonicalizes its instance folder (adding `\\?\` on Windows),
/// so remove only that canonical drive prefix before handing the path to moss-db. Its
/// strict ancestor, reparse and private-object checks still run on the ordinary path.
pub fn database_root(folder: &Path) -> PathBuf {
    let root = folder.join(DATABASE_FOLDER);
    #[cfg(windows)]
    if matches!(
        root.components().next(),
        Some(std::path::Component::Prefix(prefix))
            if matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_))
    ) {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let ordinary: Vec<u16> = root.as_os_str().encode_wide().skip(4).collect();
        return PathBuf::from(std::ffi::OsString::from_wide(&ordinary));
    }
    root
}

/// Asks `moss-db status`, for at most `limit`. No answer is `None`.
fn read_status(install: &Path, root: &Path, limit: Duration) -> Option<Value> {
    let mut child = crate::runtime::command(install, "moss-db")
        .args(["status", "--root"])
        .arg(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let clock = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if clock.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().ok()?;
    serde_json::from_slice(&output.stdout).ok()
}

pub fn supervisor_running(install: &Path, root: &Path) -> bool {
    read_status(install, root, STATUS_LIMIT).is_some_and(|v| v["supervisor_pid"].is_u64())
}

fn classify_status(value: &Value, log_path: &Path) -> SupervisorState {
    let Some(pid) = value["supervisor_pid"].as_u64() else {
        return SupervisorState::Stopped;
    };
    if let Some(ready) = value["ready"].as_bool() {
        return if ready {
            SupervisorState::Ready
        } else {
            SupervisorState::NotReady
        };
    }
    // Compatibility path for older `moss-db` binaries and test stand-ins that omit `ready`.
    if value.get("endpoint").is_some_and(Value::is_null) {
        return SupervisorState::NotReady;
    }
    if value.get("postgres").is_some_and(|p| {
        p.is_object()
            && (p["alive"].as_bool() == Some(false)
                || p["status"].as_str().is_some_and(|s| s != "ready"))
    }) {
        return SupervisorState::NotReady;
    }
    if log_shows_ready(log_path, pid) {
        SupervisorState::Ready
    } else {
        SupervisorState::NotReady
    }
}

/// `None` means `moss-db status` gave no answer, so nothing is known about the supervisor.
fn supervisor_state(
    install: &Path,
    root: &Path,
    log_path: &Path,
    limit: Duration,
) -> Option<SupervisorState> {
    read_status(install, root, limit).map(|value| classify_status(&value, log_path))
}

/// Checks whether `database.log` shows the given supervisor reached `ready` without later ending.
fn log_shows_ready(log: &Path, pid: u64) -> bool {
    let Ok(text) = std::fs::read_to_string(log) else {
        return false;
    };
    let mut ready = false;
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(event) = value["event"].as_str() else {
            continue;
        };
        if let Some(event_pid) = value["supervisor_pid"].as_u64() {
            if event_pid != pid {
                continue;
            }
        }
        match event {
            "ready" => ready = true,
            "error" | "stopped" | "database-exited" => ready = false,
            _ => {}
        }
    }
    ready
}

fn reap_started() {
    let mut started = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    started.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
}

fn track_started(child: Child) {
    let mut started = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    started.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
    started.push(child);
}

fn spawn_supervisor(
    install: &Path,
    folder: &Path,
    root: &Path,
    log_path: &Path,
) -> Result<Child, Failure> {
    let log = {
        let mut options = std::fs::OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(log_path).map_err(|_| Failure::Other)?
    };
    let mut command = crate::runtime::command(install, "moss-db");
    command
        .args(["up", "--root"])
        .arg(root)
        .arg("--pg")
        .arg(install.join("postgres"))
        .arg("--repo")
        .arg(install.join("schema"));
    // Windows has no database socket, so the port is part of every saved database address.
    // It is chosen once and reused, so a restart finds the same address.
    #[cfg(windows)]
    {
        let port = database_port(folder).ok_or(Failure::Other)?;
        command.arg("--port-range").arg(format!("{port}-{port}"));
    }
    #[cfg(not(windows))]
    let _ = folder;
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|_| Failure::Other)?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Its own group and no console. Children outlive their parent on Windows.
        // DETACHED_PROCESS would override CREATE_NO_WINDOW.
        command.creation_flags(0x0000_0200 | 0x0800_0000);
    }
    command.spawn().map_err(|_| Failure::NoDatabaseProgram)
}

/// Makes sure the instance's private database is up and migrated. Does nothing for an instance
/// without a database folder, unless `create` says this is the first start.
pub fn ensure_database(install: &Path, folder: &Path, create: bool) -> Result<(), Failure> {
    ensure_database_inner(install, folder, create, false)
}
/// Updater-only database start; consumers remain fenced through the entire cohort switch.
pub fn ensure_database_for_update(install: &Path, folder: &Path) -> Result<(), Failure> {
    ensure_database_inner(install, folder, false, true)
}
fn ensure_database_inner(
    install: &Path,
    folder: &Path,
    create: bool,
    updating: bool,
) -> Result<(), Failure> {
    let root = database_root(folder);
    if create && !root.exists() {
        portability::installed_instances::register(install, folder).map_err(|_| Failure::Other)?;
    }
    portability::installed_instances::check(install, folder, updating)
        .map_err(|_| Failure::Other)?;
    if !create && !root.is_dir() {
        return Ok(());
    }
    let log_path = folder.join("database.log");
    let timeout = if create {
        FIRST_START_READY_TIMEOUT
    } else {
        READY_TIMEOUT
    };
    if root.is_dir() {
        let wait_clock = Instant::now();
        let mut seen_starting = false;
        loop {
            match supervisor_state(install, &root, &log_path, STATUS_LIMIT) {
                Some(SupervisorState::Ready) => return Ok(()),
                Some(SupervisorState::Stopped) => break,
                // With no answer, starting one is safe because the lock allows only one.
                None if !seen_starting => break,
                Some(SupervisorState::NotReady) | None => {
                    seen_starting = true;
                    if wait_clock.elapsed() > timeout {
                        return Err(Failure::DatabaseFailed);
                    }
                    std::thread::sleep(START_POLL);
                }
            }
        }
    }
    let mut child = spawn_supervisor(install, folder, &root, &log_path)?;
    let clock = Instant::now();
    loop {
        let exited = matches!(child.try_wait(), Ok(Some(_)));
        if let Some(result) = startup_result(
            read_event(&log_path).as_deref(),
            exited,
            clock.elapsed(),
            create,
        ) {
            if !exited {
                track_started(child);
            }
            return result;
        }
        std::thread::sleep(START_POLL);
    }
}

/// Watches an instance's private database while the server is running and restarts it if it exits.
/// A tick waits only for one `moss-db status` answer, for at most `WATCH_STATUS_LIMIT`, so the
/// service loop keeps answering Stop and server exit.
pub struct DatabaseWatch {
    install: PathBuf,
    folder: PathBuf,
    root: PathBuf,
    log_path: PathBuf,
    enabled: bool,
    state: WatchState,
    wait: Duration,
    healthy_since: Instant,
    restarted_recently: bool,
}

enum WatchState {
    Running {
        next_check: Instant,
    },
    WaitingExisting {
        started: Instant,
        next_check: Instant,
    },
    Starting {
        child: Child,
        started: Instant,
        next_check: Instant,
    },
    Backoff {
        restart_at: Instant,
    },
}

impl DatabaseWatch {
    pub fn new(install: &Path, folder: &Path) -> Self {
        let root = database_root(folder);
        let enabled = root.is_dir();
        let now = Instant::now();
        Self {
            install: install.to_path_buf(),
            folder: folder.to_path_buf(),
            root,
            log_path: folder.join("database.log"),
            enabled,
            state: WatchState::Running {
                next_check: now + WATCH_POLL,
            },
            wait: FIRST_RESTART_WAIT,
            healthy_since: now,
            restarted_recently: false,
        }
    }

    /// Checks whether the database is still running and restarts it if it exited. Cheap to call
    /// on every iteration of the service loop.
    pub fn tick(&mut self) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        match &mut self.state {
            WatchState::Running { next_check } => {
                if now < *next_check {
                    return;
                }
                reap_started();
                let answer = supervisor_state(
                    &self.install,
                    &self.root,
                    &self.log_path,
                    WATCH_STATUS_LIMIT,
                );
                // The answer can take seconds, and the next wait starts after it.
                let now = Instant::now();
                match answer {
                    Some(SupervisorState::Ready) => {
                        if self.healthy_since.elapsed() >= HEALTHY_AFTER {
                            self.wait = FIRST_RESTART_WAIT;
                            self.restarted_recently = false;
                        }
                        *next_check = now + WATCH_POLL;
                    }
                    None => *next_check = now + WATCH_POLL,
                    Some(SupervisorState::NotReady) => {
                        self.state = WatchState::WaitingExisting {
                            started: now,
                            next_check: now + START_POLL,
                        };
                    }
                    Some(SupervisorState::Stopped) => {
                        if !self.restarted_recently || self.healthy_since.elapsed() >= HEALTHY_AFTER
                        {
                            self.wait = FIRST_RESTART_WAIT;
                            self.restarted_recently = true;
                            self.begin_start(now);
                        } else {
                            self.schedule_backoff(now);
                        }
                    }
                }
            }
            WatchState::WaitingExisting {
                started,
                next_check,
            } => {
                if now < *next_check {
                    return;
                }
                let answer = supervisor_state(
                    &self.install,
                    &self.root,
                    &self.log_path,
                    WATCH_STATUS_LIMIT,
                );
                // The answer can take seconds, and the next wait starts after it.
                let now = Instant::now();
                match answer {
                    Some(SupervisorState::Ready) => {
                        self.healthy_since = now;
                        self.state = WatchState::Running {
                            next_check: now + WATCH_POLL,
                        };
                    }
                    Some(SupervisorState::Stopped) => {
                        self.begin_start(now);
                    }
                    Some(SupervisorState::NotReady) | None => {
                        if started.elapsed() > READY_TIMEOUT {
                            self.schedule_backoff(now);
                        } else {
                            *next_check = now + START_POLL;
                        }
                    }
                }
            }
            WatchState::Starting {
                child,
                started,
                next_check,
            } => {
                if now < *next_check {
                    return;
                }
                let exited = matches!(child.try_wait(), Ok(Some(_)));
                match startup_result(
                    read_event(&self.log_path).as_deref(),
                    exited,
                    started.elapsed(),
                    false,
                ) {
                    Some(Ok(())) => {
                        self.healthy_since = now;
                        let old = std::mem::replace(
                            &mut self.state,
                            WatchState::Running {
                                next_check: now + WATCH_POLL,
                            },
                        );
                        if let WatchState::Starting { child, .. } = old {
                            if !exited {
                                track_started(child);
                            }
                        }
                    }
                    Some(Err(_)) => {
                        let old = std::mem::replace(
                            &mut self.state,
                            WatchState::Backoff { restart_at: now },
                        );
                        if let WatchState::Starting { child, .. } = old {
                            if !exited {
                                track_started(child);
                            }
                        }
                        self.schedule_backoff(now);
                    }
                    None => {
                        *next_check = now + START_POLL;
                    }
                }
            }
            WatchState::Backoff { restart_at } => {
                if now < *restart_at {
                    return;
                }
                reap_started();
                let answer = supervisor_state(
                    &self.install,
                    &self.root,
                    &self.log_path,
                    WATCH_STATUS_LIMIT,
                );
                // The answer can take seconds, and the next wait starts after it.
                let now = Instant::now();
                match answer {
                    Some(SupervisorState::Ready) => {
                        self.healthy_since = now;
                        self.state = WatchState::Running {
                            next_check: now + WATCH_POLL,
                        };
                    }
                    Some(SupervisorState::NotReady) => {
                        self.state = WatchState::WaitingExisting {
                            started: now,
                            next_check: now + START_POLL,
                        };
                    }
                    Some(SupervisorState::Stopped) => {
                        self.begin_start(now);
                    }
                    None => self.schedule_backoff(now),
                }
            }
        }
    }

    fn begin_start(&mut self, now: Instant) {
        if portability::installed_instances::check(&self.install, &self.folder, false).is_err() {
            self.schedule_backoff(now);
            return;
        }
        match spawn_supervisor(&self.install, &self.folder, &self.root, &self.log_path) {
            Ok(child) => {
                self.state = WatchState::Starting {
                    child,
                    started: now,
                    next_check: now + START_POLL,
                };
            }
            Err(_) => self.schedule_backoff(now),
        }
    }

    fn schedule_backoff(&mut self, now: Instant) {
        let delay = self.wait;
        self.wait = (self.wait * 2).min(LONGEST_RESTART_WAIT);
        self.state = WatchState::Backoff {
            restart_at: now + delay,
        };
    }
}

impl Drop for DatabaseWatch {
    fn drop(&mut self) {
        let old = std::mem::replace(
            &mut self.state,
            WatchState::Backoff {
                restart_at: Instant::now(),
            },
        );
        let WatchState::Starting { mut child, .. } = old else {
            return;
        };
        // A supervisor that has not taken its lock yet is invisible to `stop_database`, so keep
        // asking until the process ends. Otherwise it would come up after the service is gone.
        let until = Instant::now() + ABANDON_LIMIT;
        while matches!(child.try_wait(), Ok(None)) {
            if Instant::now() > until {
                track_started(child);
                return;
            }
            let _ = stop_database(&self.install, &self.folder);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// A ready event wins even when the child exits between the process and log reads.
fn startup_result(
    event: Option<&str>,
    exited: bool,
    elapsed: Duration,
    create: bool,
) -> Option<Result<(), Failure>> {
    let timeout = if create {
        FIRST_START_READY_TIMEOUT
    } else {
        READY_TIMEOUT
    };
    match event {
        Some("ready") => Some(Ok(())),
        Some("error") => Some(Err(Failure::DatabaseFailed)),
        _ if exited || elapsed > timeout => Some(Err(Failure::DatabaseFailed)),
        _ => None,
    }
}

/// The instance's fixed database port: read from its folder, or chosen free and saved there.
#[cfg(windows)]
fn database_port(folder: &Path) -> Option<u16> {
    let file = folder.join("database.port");
    if let Some(port) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| t.trim().parse::<u16>().ok())
    {
        return Some(port);
    }
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .ok()?
        .local_addr()
        .ok()?
        .port();
    std::fs::write(&file, port.to_string()).ok()?;
    Some(port)
}

/// The most decisive event in the supervisor's log: "ready" or "error", else the last one.
fn read_event(log: &Path) -> Option<String> {
    let text = std::fs::read_to_string(log).ok()?;
    let mut last = None;
    for line in text.lines() {
        if let Ok(value) = serde_json::from_str::<Value>(line) {
            if let Some(event) = value["event"].as_str() {
                if event == "ready" || event == "error" {
                    return Some(event.to_owned());
                }
                last = Some(event.to_owned());
            }
        }
    }
    last
}

/// Asks the instance's database supervisor to stop and waits for it. Quietly does nothing when
/// the instance has no database folder or it is not running.
pub fn stop_database(install: &Path, folder: &Path) -> Result<(), Failure> {
    let root = database_root(folder);
    if !root.is_dir()
        || !install
            .join(format!("moss-db{}", std::env::consts::EXE_SUFFIX))
            .is_file()
    {
        return Ok(());
    }
    let status = crate::runtime::command(install, "moss-db")
        .args(["stop", "--root"])
        .arg(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| Failure::DatabaseFailed)?;
    status
        .success()
        .then_some(())
        .ok_or(Failure::DatabaseFailed)
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn first_start_waits_for_cold_cluster_initialization_and_migrations() {
        // The fresh Windows VM needed 106s for initdb, 8s to start and 137s to migrate.
        let cold_start = Duration::from_secs(251);
        assert!(startup_result(None, false, cold_start, true).is_none());
        assert!(startup_result(Some("ready"), false, cold_start, true)
            .unwrap()
            .is_ok());
    }

    #[test]
    fn startup_still_bounds_hangs_and_reports_child_failures_immediately() {
        for create in [false, true] {
            assert!(
                startup_result(None, false, Duration::from_secs(601), create)
                    .unwrap()
                    .is_err()
            );
            for (event, exited) in [(Some("error"), false), (None, true)] {
                assert!(startup_result(event, exited, Duration::ZERO, create)
                    .unwrap()
                    .is_err());
            }
        }
        assert!(startup_result(None, false, Duration::from_secs(181), false)
            .unwrap()
            .is_err());
        assert!(startup_result(Some("ready"), true, Duration::ZERO, true)
            .unwrap()
            .is_ok());
    }

    #[test]
    fn classify_status_requires_ready_not_just_a_supervisor_pid() {
        let dir = std::env::temp_dir().join(format!("moss-db-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("database.log");

        assert_eq!(
            classify_status(&serde_json::json!({}), &log),
            SupervisorState::Stopped
        );
        assert_eq!(
            classify_status(
                &serde_json::json!({"supervisor_pid": 77, "ready": false}),
                &log
            ),
            SupervisorState::NotReady
        );
        assert_eq!(
            classify_status(
                &serde_json::json!({"supervisor_pid": 77, "ready": true}),
                &log
            ),
            SupervisorState::Ready
        );

        // Older moss-db without `ready` field: must not report Ready until log confirms ready
        // and neither endpoint nor postgres reports not-ready.
        assert_eq!(
            classify_status(&serde_json::json!({"supervisor_pid": 77}), &log),
            SupervisorState::NotReady
        );
        std::fs::write(&log, "{\"event\":\"ready\",\"supervisor_pid\":77}\n").unwrap();
        assert_eq!(
            classify_status(&serde_json::json!({"supervisor_pid": 77}), &log),
            SupervisorState::Ready
        );
        // A different supervisor pid cannot inherit an earlier supervisor's ready line.
        assert_eq!(
            classify_status(&serde_json::json!({"supervisor_pid": 88}), &log),
            SupervisorState::NotReady
        );
        // Stopping postgres or missing endpoint overrides an earlier ready line.
        assert_eq!(
            classify_status(
                &serde_json::json!({
                    "supervisor_pid": 77,
                    "endpoint": null,
                    "postgres": {"pid": 78, "status": "stopping", "alive": true}
                }),
                &log
            ),
            SupervisorState::NotReady
        );
        // A stopped or error event after ready clears readiness.
        std::fs::write(
            &log,
            "{\"event\":\"ready\",\"supervisor_pid\":77}\n{\"event\":\"stopped\"}\n",
        )
        .unwrap();
        assert_eq!(
            classify_status(&serde_json::json!({"supervisor_pid": 77}), &log),
            SupervisorState::NotReady
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(all(test, windows))]
mod path_tests {
    use super::*;

    #[test]
    fn canonical_drive_folder_uses_the_database_boundarys_ordinary_namespace() {
        let plain = Path::new(r"C:\Moss data\instance");
        let canonical = Path::new(r"\\?\C:\Moss data\instance");
        assert_eq!(database_root(canonical), database_root(plain));
        // UNC/device namespaces stay rejected by the private database's own boundary.
        let unc = Path::new(r"\\?\UNC\host\share\instance");
        assert_eq!(database_root(unc), unc.join(DATABASE_FOLDER));
    }
}
