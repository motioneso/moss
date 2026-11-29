//! Same-computer restore runs outside the serving process so it can drain that process before
//! selecting a staged root. Recovery input arrives on stdin, never argv or a saved job record.
use moss_network::config::{private_read, private_write, Config};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const STATUS: &str = "backup-restore.json";
const FAILED: &str = "app_restore_failed";
fn record(instance: &Path, step: &str, created: u64) -> Result<(), String> {
    private_write(
        &instance.join(STATUS),
        json!({"step":step,"createdAt":created})
            .to_string()
            .as_bytes(),
    )
}
pub fn status(instance: &Path) -> Option<Value> {
    let v: Value = serde_json::from_slice(&private_read(&instance.join(STATUS)).ok()?).ok()?;
    // Rebuild the public projection rather than returning a file's arbitrary fields.
    Some(if v["code"].is_string() {
        json!({"code":FAILED,"message":"This backup is damaged."})
    } else {
        json!({"step":v["step"],"createdAt":v["createdAt"]})
    })
}
/// Called with the backup operation lock held. A running restore cannot be dismissed.
pub fn dismiss(instance: &Path) -> Result<(), &'static str> {
    if status(instance).is_some_and(|v| v["step"] != "done" && !v["code"].is_string()) {
        return Err("app_backup_busy");
    }
    match fs::remove_file(instance.join(STATUS)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(FAILED),
    }
}
fn failed(instance: &Path) {
    let _ = private_write(
        &instance.join(STATUS),
        json!({"code":FAILED}).to_string().as_bytes(),
    );
}
pub fn recover_status(instance: &Path) {
    if status(instance).is_some_and(|v| v["step"] != "done" && !v["code"].is_string()) {
        if let Ok(_lock) = crate::backups::operation_lock(instance) {
            failed(instance);
        }
    }
}
pub fn start(instance: &Path, id: &str, words: &str) -> Result<Value, &'static str> {
    if !moss_backup::valid_id(id) {
        return Err("app_backup_damaged");
    }
    let _lock = crate::backups::operation_lock(instance).map_err(|_| "app_backup_busy")?;
    let entry = moss_backup::ledger::find(instance, id).map_err(|_| "app_backup_damaged")?;
    let archive =
        moss_backup::ledger::archive_path(instance, id).map_err(|_| "app_backup_damaged")?;
    let typed: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
    // The complete authentication pass runs before scheduling a worker or touching the source.
    moss_backup::restore::check(&archive, &typed).map_err(|e| e.code())?;
    if status(instance).is_some_and(|v| v["step"] != "done" && !v["code"].is_string()) {
        return Err("app_backup_busy");
    }
    let executable = std::env::current_exe().map_err(|_| FAILED)?;
    // A systemd service kills remaining members of its cgroup when its main process exits.
    // Move the worker into its own scope before it drains that service.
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
    command
        .arg("backup-restore")
        .arg(instance)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    }
    record(instance, "archive-checked", entry.created_at).map_err(|_| FAILED)?;
    let mut child = command.spawn().map_err(|_| {
        failed(instance);
        FAILED
    })?;
    let input = json!({"id":id,"words":words});
    if !child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(input.to_string().as_bytes()).is_ok())
    {
        let _ = child.kill();
        let _ = child.wait();
        failed(instance);
        return Err(FAILED);
    }
    // Reap without keeping the request or server lifetime alive.
    let owner = instance.to_path_buf();
    std::thread::spawn(move || {
        if !child.wait().is_ok_and(|status| status.success()) {
            failed(&owner);
        }
    });
    Ok(json!({"step":"archive-checked","createdAt":entry.created_at}))
}
fn lock(path: &Path) -> Result<fs::File, String> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(|_| FAILED)?;
    if !portability::file_lock::try_exclusive(&file).map_err(|_| FAILED)? {
        return Err(FAILED.into());
    }
    Ok(file)
}
fn sync_parent(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    fs::File::open(path.parent().ok_or(FAILED)?)
        .and_then(|f| f.sync_all())
        .map_err(|_| FAILED)?;
    #[cfg(windows)]
    let _ = path;
    Ok(())
}
fn rename(from: &Path, to: &Path) -> Result<(), String> {
    fs::rename(from, to).map_err(|_| FAILED)?;
    sync_parent(from)?;
    sync_parent(to)
}
fn drain_for_rollback(install: &Path, instance: &Path) -> Result<(), String> {
    private_write(
        &instance.join(portability::update_fence::FILE),
        b"Restore in progress\n",
    )?;
    private_write(
        &instance.join(moss_launcher::service::STOPPED),
        b"Restore in progress\n",
    )?;
    if let Ok(running) = moss_network::instance::Running::read(instance) {
        private_write(
            &instance.join(moss_network::tls::STOP_FILE),
            running.pid.to_string().as_bytes(),
        )?;
    }
    let until = Instant::now() + Duration::from_secs(210);
    let (_service, _consumers) = loop {
        if !instance.join(moss_network::instance::RUNNING_FILE).exists() {
            if let Ok(service) = lock(&instance.join("service.lock")) {
                if let Ok(consumers) = lock(&instance.join(portability::update_fence::CONSUMERS)) {
                    break (service, consumers);
                }
            }
        }
        if Instant::now() >= until {
            return Err(FAILED.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    moss_launcher::database::stop_database(install, instance).map_err(|_| FAILED.into())
}

// Ordinary failures after draining must return to the original instance. The journal and
// both data roots remain available if the process itself is interrupted during selection.
struct Rollback {
    instance: PathBuf,
    retained: PathBuf,
    staged: PathBuf,
    install: PathBuf,
    armed: bool,
}
impl Drop for Rollback {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let _ = moss_launcher::database::stop_database(&self.install, &self.staged);
        let recover = || -> Result<(), String> {
            let switched = self.retained.exists();
            if switched {
                if self.instance.exists() {
                    drain_for_rollback(&self.install, &self.instance)?;
                    rename(&self.instance, &self.staged)?;
                }
                let backups = self.staged.join(moss_backup::BACKUPS_FOLDER);
                if backups.exists() && !self.retained.join(moss_backup::BACKUPS_FOLDER).exists() {
                    rename(&backups, &self.retained.join(moss_backup::BACKUPS_FOLDER))?;
                }
                rename(&self.retained, &self.instance)?;
            }
            if !switched && self.instance.is_dir() {
                drain_for_rollback(&self.install, &self.instance)?;
            }
            if !self.instance.is_dir() {
                return Err(FAILED.into());
            }
            for name in [
                portability::update_fence::FILE,
                moss_launcher::service::STOPPED,
                moss_network::tls::STOP_FILE,
            ] {
                match fs::remove_file(self.instance.join(name)) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(FAILED.into()),
                }
            }
            private_write(
                &self.instance.join(STATUS),
                json!({"code":FAILED}).to_string().as_bytes(),
            )?;
            if moss_network::instance::Running::read(&self.instance).is_err() {
                let log = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.instance.join("server.log"))
                    .map_err(|_| FAILED)?;
                let mut command = moss_launcher::runtime::command(&self.install, "moss-launcher");
                command
                    .arg("service-run")
                    .arg(&self.instance)
                    .stdin(Stdio::null())
                    .stdout(log.try_clone().map_err(|_| FAILED)?)
                    .stderr(log);
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt;
                    command.process_group(0);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    command.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
                }
                command.spawn().map_err(|_| FAILED)?;
            }
            Ok(())
        };
        let _ = recover();
    }
}
fn run(instance: &Path, input: Value) -> Result<(), String> {
    let instance = moss_backup::resolve_instance(instance)?;
    // The parent retains this lock until its response is ready. Waiting here transfers
    // ownership without racing a try-lock against the request's final instructions.
    let operation_path = instance.join("backup-operation.lock");
    let until = Instant::now() + Duration::from_secs(210);
    let operation = loop {
        if let Ok(file) = lock(&operation_path) {
            break file;
        }
        if Instant::now() >= until {
            return Err(FAILED.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let install = std::env::current_exe()
        .map_err(|_| FAILED)?
        .parent()
        .ok_or(FAILED)?
        .to_path_buf();
    let _inventory = portability::installed_instances::installation(&install)
        .map_err(|_| FAILED)?
        .map(|(root, _)| portability::installed_instances::freeze(&root))
        .transpose()
        .map_err(|_| FAILED)?;
    portability::installed_instances::check(&install, &instance, false).map_err(|_| FAILED)?;
    let id = input["id"]
        .as_str()
        .filter(|s| moss_backup::valid_id(s))
        .ok_or(FAILED)?;
    let words: Vec<String> = input["words"]
        .as_str()
        .ok_or(FAILED)?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let entry = moss_backup::ledger::find(&instance, id)?;
    let archive = moss_backup::ledger::archive_path(&instance, id)?;
    let parent = instance.parent().ok_or(FAILED)?;
    let work = parent.join(format!("restore-{}", uuid::Uuid::new_v4().simple()));
    moss_backup::create_private_dir(&work).map_err(|_| FAILED)?;
    let destination = work.join(instance.file_name().ok_or(FAILED)?);
    let retained = work.join("previous");
    let mut journal =
        moss_backup::create_private_file(&work.join("journal.jsonl")).map_err(|_| FAILED)?;
    let mut boundary = |step: &str| -> Result<(), String> {
        writeln!(
            journal,
            "{}",
            json!({"step":step,"instance":instance,"staged":destination,"retained":retained})
        )
        .and_then(|_| journal.sync_all())
        .map_err(|_| FAILED.into())
    };
    boundary("restoring")?;
    let bundle = bundled_db::cluster::Bundle::new(&install.join("postgres"))?;
    moss_backup::restore::check(&archive, &words).map_err(|_| FAILED)?;
    // This is the shipped updater's same-instance restore path: it checks the whole archive,
    // restores into an isolated cluster and retains the live instance's custody choice.
    let prepared = moss_backup::drill::restore_for_update(
        &instance,
        &bundle,
        id,
        &destination,
        &mut |event| {
            boundary(event)?;
            let step = match event {
                "restore-archive-intent" => "archive-checked",
                "restore-files-prepare-intent" => "staging-created",
                "restore-verify-intent" => "data-checked",
                _ => return Ok(()),
            };
            record(&instance, step, entry.created_at)
        },
    );
    if prepared.is_err() {
        // Keep the checkpoint journal after removing an incomplete staged copy.
        let _ = boundary("prepare-failed");
        let _ = fs::remove_dir_all(&destination);
        return Err(FAILED.into());
    }
    let network = private_read(&instance.join("network.json"))?;
    private_write(&destination.join("network.json"), &network)?;
    let config = Config::read(&instance.join("network.json"))?;
    for name in ["certificate.pem", "key.pem"] {
        let source = if name == "certificate.pem" {
            &config.certificate
        } else {
            &config.private_key
        };
        private_write(&destination.join("tls").join(name), &private_read(source)?)?;
    }
    let mut settings = moss_backup::settings::read(&instance)?;
    settings.folder = Some(moss_backup::backups_dir(&instance)?);
    settings.problem = None;
    settings.save(&destination)?;
    for name in [
        portability::installed_instances::BINDING,
        "firewall.json",
        "firewalld-service.json",
    ] {
        if let Ok(bytes) = private_read(&instance.join(name)) {
            private_write(&destination.join(name), &bytes)?;
        }
    }
    boundary("staged-checked")?;
    record(&instance, "switching", entry.created_at)?;
    let mut rollback = Rollback {
        instance: instance.clone(),
        retained: retained.clone(),
        staged: destination.clone(),
        install: install.clone(),
        armed: true,
    };
    // The persistent fence blocks new app, worker and one-shot launches across a crash.
    private_write(
        &instance.join(portability::update_fence::FILE),
        b"Restore in progress\n",
    )?;
    private_write(
        &instance.join(moss_launcher::service::STOPPED),
        b"Restore in progress\n",
    )?;
    boundary("source-fenced")?;
    if let Ok(running) = moss_network::instance::Running::read(&instance) {
        private_write(
            &instance.join(moss_network::tls::STOP_FILE),
            running.pid.to_string().as_bytes(),
        )?;
    }
    let until = Instant::now() + Duration::from_secs(210);
    let (_service, _consumers) = loop {
        if !instance.join(moss_network::instance::RUNNING_FILE).exists() {
            if let Ok(service) = lock(&instance.join("service.lock")) {
                if let Ok(consumers) = lock(&instance.join(portability::update_fence::CONSUMERS)) {
                    break (service, consumers);
                }
            }
        }
        if Instant::now() > until {
            return Err(FAILED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    moss_launcher::database::stop_database(&install, &instance).map_err(|_| FAILED)?;
    boundary("source-stopped")?;
    // An older backup may predate the installed schema. Run the same fenced migration and
    // database checks as an update before selecting the staged copy.
    let migrated = moss_launcher::database::ensure_database_for_update(&install, &destination);
    let checked = if migrated.is_ok() {
        moss_launcher::runtime::command(&install, "moss-db")
            .args(["check", "--root"])
            .arg(destination.join("database"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    } else {
        false
    };
    moss_launcher::database::stop_database(&install, &destination).map_err(|_| FAILED)?;
    if !checked {
        return Err(FAILED.into());
    }
    boundary("switch-intent")?;
    // Windows cannot rename folders with open lock handles. Both roots remain fenced.
    drop((_service, _consumers, operation));
    rename(&instance, &retained)?;
    // Keep backups alongside the selected generation, never discard them with the retained data.
    if retained.join(moss_backup::BACKUPS_FOLDER).is_dir() {
        rename(
            &retained.join(moss_backup::BACKUPS_FOLDER),
            &destination.join(moss_backup::BACKUPS_FOLDER),
        )?;
    }
    rename(&destination, &instance)?;
    boundary("activated")?;
    // Activation is durable before a single new writer or outbound worker starts.
    let _selected_operation = lock(&instance.join("backup-operation.lock"))?;
    record(&instance, "switching", entry.created_at)?;
    // Removing the fence permits new writers. From this point on, keep the selected
    // generation even if service startup or the final status write fails.
    rollback.armed = false;
    fs::remove_file(instance.join(portability::update_fence::FILE)).map_err(|_| FAILED)?;
    let log = fs::File::create(instance.join("server.log")).map_err(|_| FAILED)?;
    let mut command = moss_launcher::runtime::command(&install, "moss-launcher");
    command
        .arg("service-run")
        .arg(&instance)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|_| FAILED)?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    }
    // The marker belonged to previous, not the newly activated generation.
    let mut child = command.spawn().map_err(|_| FAILED)?;
    let until = Instant::now() + Duration::from_secs(210);
    loop {
        if moss_network::instance::Running::read(&instance).is_ok() {
            record(&instance, "done", entry.created_at)?;
            return Ok(());
        }
        if child.try_wait().map_err(|_| FAILED)?.is_some() || Instant::now() >= until {
            return Err(FAILED.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub fn worker(instance: PathBuf) -> bool {
    let _ = bundled_db::procs::protect_from_crash_dumps();
    let mut input = String::new();
    let result = std::io::stdin()
        .take(16 * 1024)
        .read_to_string(&mut input)
        .map_err(|_| FAILED.to_string())
        .and_then(|_| serde_json::from_str(&input).map_err(|_| FAILED.to_string()))
        .and_then(|input| run(&instance, input));
    if result.is_err() && instance.is_dir() {
        failed(&instance);
    }
    result.is_ok()
}
