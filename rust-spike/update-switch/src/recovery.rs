//! Replay the part-8 journal. Activation is the irreversible branch decision.
use super::*;
use serde_json::Value;

pub const POINTER: &str = "update-pending.json";
#[derive(Clone, Copy)]
pub enum Outcome {
    VerifyFailed,
    RolledBack,
    Activated,
    RecoveryNeeded,
}
impl Outcome {
    pub fn code(self) -> &'static str {
        match self {
            Self::VerifyFailed => "app_update_verify_failed",
            Self::RolledBack => "app_update_failed_rolled_back",
            Self::Activated | Self::RecoveryNeeded => "app_update_recovery_needed",
        }
    }
}
pub fn publish(programs: &Path, journal: &Path) -> Result<()> {
    ensure!(
        !programs.join(POINTER).exists(),
        "Recover the pending update first"
    );
    let pending = programs.join("update-pending.next");
    journal::remove(&pending)?;
    journal::write_new(
        &pending,
        &serde_json::to_vec(&json!({
            "journal":journal,"updater":std::env::current_exe()?.canonicalize()?
        }))?,
    )?;
    journal::rename(&pending, &programs.join(POINTER))
}
pub fn clear(programs: &Path) -> Result<()> {
    journal::remove(&programs.join(POINTER))
}
fn path(value: &Value) -> Result<PathBuf> {
    Ok(PathBuf::from(
        value.as_str().context("Missing journal path")?,
    ))
}
fn has(records: &[Value], step: &str) -> bool {
    records.iter().any(|r| r["step"] == step)
}
fn data<'a>(records: &'a [Value], step: &str) -> Result<&'a Value> {
    Ok(&records
        .iter()
        .find(|r| r["step"] == step)
        .context("Missing journal boundary")?["data"])
}
fn fence(folder: &Path) -> Result<()> {
    ensure!(folder.is_dir(), "Missing generation");
    if !folder.join(portability::update_fence::FILE).exists() {
        fence_instance(folder)?;
    }
    Ok(())
}
/// Stop both supervised databases and an orphaned restore-drill Postgres, before any rename.
fn stop_database(install: &Path, folder: &Path) -> Result<()> {
    if !folder.join("database/db/PG_VERSION").is_file() {
        return Ok(());
    }
    moss_launcher::database::stop_database(install, folder)
        .map_err(|_| anyhow::anyhow!("Cannot stop recovery database"))?;
    let layout = Layout::open(&folder.join("database"))?;
    let _lock = result(cluster::lock(&layout))?;
    result(cluster::clear_leftovers(&layout))?;
    Ok(())
}
fn release(members: &[generation::Generation]) -> Result<()> {
    // Complete the durable branch decision for the whole cohort before any consumer may run.
    for member in members {
        journal::remove(&member.instance.join(portability::update_fence::FILE))?;
        if member.resume {
            journal::remove(&member.instance.join(moss_launcher::service::STOPPED))?;
        }
    }
    Ok(())
}
fn start(programs: &Path, members: &[generation::Generation]) -> Result<()> {
    for member in members.iter().filter(|m| m.resume) {
        let until = Instant::now() + Duration::from_secs(210);
        loop {
            if let Some(guard) = try_lock(&member.instance.join("service.lock"))? {
                journal::remove(&member.instance.join(moss_network::instance::RUNNING_FILE))?;
                drop(guard);
                launch_consumers(programs, &member.instance)?;
                break;
            }
            if moss_network::instance::Running::read(&member.instance)
                .is_ok_and(|r| i32::try_from(r.pid).is_ok_and(bundled_db::procs::alive))
            {
                break;
            }
            ensure!(
                Instant::now() < until,
                "Consumer recovery did not become ready"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

pub fn recover(programs: &Path) -> Result<()> {
    let programs = programs.canonicalize()?;
    // During apply, startup still goes through the persistent instance fences. Do not deadlock
    // the updater's own consumer starts, or compete with the updater for directory ownership.
    let options = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(programs.join("update.lock"))?;
    if !portability::file_lock::try_exclusive(&options)? {
        return Ok(());
    }
    if !programs.join(POINTER).exists() {
        return Ok(());
    }
    let _inventory = portability::installed_instances::freeze(&programs)?;
    let pending: Value = serde_json::from_slice(&fs::read(programs.join(POINTER))?)?;
    let journal = path(&pending["journal"])?;
    match recover_locked(&programs, &journal) {
        Ok(Outcome::RecoveryNeeded) | Err(_) => anyhow::bail!("app_update_recovery_needed"),
        Ok(outcome) => {
            let status = if matches!(outcome, Outcome::Activated) {
                "activated"
            } else {
                outcome.code()
            };
            println!("{}", json!({"ok":true,"outcome":status}));
            Ok(())
        }
    }
}
pub fn recover_locked(programs: &Path, journal_path: &Path) -> Result<Outcome> {
    let (mut journal, records) = journal::Journal::resume(journal_path)?;
    let first = data(&records, "preflight")?;
    let old = path(&first["oldProgram"])?;
    let instances = first["instances"].as_array().context("Missing cohort")?;
    let resume = first["resume"]
        .as_array()
        .context("Missing consumer state")?;
    ensure!(
        instances.len() == resume.len() && !instances.is_empty(),
        "Invalid cohort"
    );
    if !has(&records, "fence-intent") {
        // No original data or login roles were changed. Undo preflight-only database starts.
        for (index, instance) in instances.iter().enumerate() {
            if first["databaseRunning"][index] == false {
                stop_database(&old, &path(instance)?)?;
            }
        }
        clear(programs)?;
        return Ok(Outcome::VerifyFailed);
    }
    let next = path(&data(&records, "verified")?["newProgram"])?;
    let work = journal_path.parent().context("Missing update folder")?;
    let members: Vec<_> = instances
        .iter()
        .zip(resume)
        .enumerate()
        .map(|(index, (instance, resume))| {
            Ok(generation::Generation::new(
                path(instance)?,
                work,
                index,
                resume.as_bool().context("Missing resume flag")?,
                &next,
            ))
        })
        .collect::<Result<_>>()?;
    if has(&records, "activated") {
        // Never infer safety from a missing first-write record. Activation alone forbids rollback.
        ensure!(
            result(moss_launcher::current(programs))? == next,
            "Activated selector differs"
        );
        for member in &members {
            ensure!(
                member.retained.is_dir() && member.instance.is_dir(),
                "Missing activated copy"
            );
            let binding: Value = serde_json::from_slice(&fs::read(
                member
                    .instance
                    .join(portability::installed_instances::BINDING),
            )?)?;
            ensure!(
                binding["version"] == next.file_name().unwrap().to_str().unwrap(),
                "Wrong activated generation"
            );
        }
        journal.record("activation-resumed", json!({}))?;
        release(&members)?;
        start(programs, &members)?;
        clear(programs)?;
        return Ok(Outcome::Activated);
    }
    if !has(&records, "rolled-back") {
        journal.record("rollback-intent", json!({}))?;
        // Drain and stop before inspecting swap state; Windows cannot rename open folders.
        for member in &members {
            for folder in [&member.instance, &member.staged, &member.retained] {
                if folder.is_dir() {
                    fence(folder)?;
                    drop(stop_consumers(folder)?);
                    stop_database(
                        if folder == &member.retained {
                            &old
                        } else {
                            &next
                        },
                        folder,
                    )?;
                }
            }
        }
        for member in &members {
            if member.retained.exists() {
                if member.instance.exists() {
                    ensure!(!member.staged.exists(), "Ambiguous selected generation");
                    journal::rename(&member.instance, &member.staged)?;
                }
                journal::rename(&member.retained, &member.instance)?;
            }
            ensure!(
                member.instance.join("database/db/PG_VERSION").is_file(),
                "Original cluster missing"
            );
            member.record(&mut journal, "member-rolled-back")?;
        }
        journal::select(programs, &old)?;
        for member in &members {
            // This is the original cluster, never the partially migrated candidate. Its normal
            // startup restores runtime roles; restore any additional login roles fenced by apply.
            moss_launcher::database::ensure_database_for_update(&old, &member.instance)
                .map_err(|_| anyhow::anyhow!("Original database cannot restart"))?;
            for record in records.iter().filter(|r| {
                r["step"] == "database-fence-intent"
                    && r["data"]["instance"] == json!(member.instance)
            }) {
                let mut client = db(&member.instance)?;
                for role in record["data"]["loginRoles"]
                    .as_array()
                    .context("Missing original roles")?
                {
                    client.batch_execute(&format!(
                        "ALTER ROLE {} LOGIN",
                        moss_backup::quote_ident(role.as_str().context("Invalid original role")?)
                    ))?;
                }
            }
            stop_database(&old, &member.instance)?;
        }
        journal.record("rolled-back", json!({}))?;
    }
    release(&members)?;
    start(programs, &members)?;
    clear(programs)?;
    Ok(Outcome::RolledBack)
}
