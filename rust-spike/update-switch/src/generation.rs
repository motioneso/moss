//! One member of a frozen shared-program update. No member is selected until all pass.
use super::*;
use anyhow::bail;
use std::io::Read;

const TRIAL_LIMIT: Duration = Duration::from_secs(60);
/// An engine change rebuilds every module. This only stops a build that is stuck.
const BUILD_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The line `moss-server trial` prints when every check holds.
const TRIAL_PASSED: &str = "moss-trial passed";
pub struct Generation {
    pub instance: PathBuf,
    pub staged: PathBuf,
    pub retained: PathBuf,
    pub resume: bool,
    next: PathBuf,
}
impl Generation {
    pub fn new(instance: PathBuf, work: &Path, index: usize, resume: bool, next: &Path) -> Self {
        let name = instance.file_name().unwrap();
        Self {
            staged: work.join("staged").join(index.to_string()).join(name),
            retained: work.join("retained").join(index.to_string()).join(name),
            instance,
            resume,
            next: next.into(),
        }
    }
    pub fn record(&self, journal: &mut journal::Journal, step: &str) -> Result<()> {
        journal.record(
            step,
            json!({"instance":self.instance,"staged":self.staged,"retained":self.retained}),
        )
    }
    pub fn prepare(
        &self,
        old: &Path,
        next: &Path,
        journal: &mut journal::Journal,
        pause: Option<&Path>,
    ) -> Result<()> {
        self.record(journal, "old-database-start-intent")?;
        moss_launcher::database::ensure_database_for_update(old, &self.instance)
            .map_err(|_| anyhow::anyhow!("Cannot start old database for snapshot"))?;
        fence_database(&self.instance, journal)?;
        self.record(journal, "writers-fenced")?;
        let bundle = result(cluster::Bundle::new(&old.join("postgres")))?;
        self.record(journal, "snapshot-intent")?;
        let snapshot = result(moss_backup::capture::backup(&self.instance, &bundle, None))?;
        result(moss_backup::ledger::set_pinned(
            &self.instance,
            &snapshot.id,
            true,
        ))?;
        journal.record(
            "snapshot",
            json!({"instance":self.instance,"backupId":snapshot.id}),
        )?;
        if let Some(pause) = pause {
            result(moss_backup::test_pause(pause, "snapshot"))?;
        }
        moss_backup::create_private_dir(self.staged.parent().unwrap())?;
        self.record(journal, "restore-intent")?;
        result(moss_backup::drill::restore_for_update(
            &self.instance,
            &bundle,
            &snapshot.id,
            &self.staged,
            &mut |step| {
                self.record(journal, step)
                    .map_err(|_| "Cannot record restore boundary".into())
            },
        ))?;
        for name in [
            "running.json",
            "stop-request",
            "service.pid",
            "service.lock",
            "server.log",
            "server.log.1",
            "server.log.2",
        ] {
            let _ = fs::remove_file(self.staged.join(name));
        }
        // The restore engine already created the staged writer fence; keep it through activation.
        journal::write_new(
            &self.staged.join(moss_launcher::service::STOPPED),
            b"Staged update\n",
        )?;
        self.record(journal, "restored")?;
        self.record(journal, "old-database-stop-intent")?;
        moss_launcher::database::stop_database(old, &self.instance)
            .map_err(|_| anyhow::anyhow!("Cannot stop old database"))?;
        self.record(journal, "old-database-stopped")?;
        self.record(journal, "migrate-intent")?;
        portability::installed_instances::stage(next, &self.staged)?;
        moss_launcher::database::ensure_database_for_update(next, &self.staged)
            .map_err(|_| anyhow::anyhow!("New migrations failed; original cluster retained"))?;
        self.record(journal, "migrated")?;
        self.record(journal, "check-intent")?;
        checked(
            next,
            "moss-db",
            &[
                "check".as_ref(),
                "--root".as_ref(),
                self.staged.join("database").as_os_str(),
            ],
        )?;
        self.record(journal, "checked")?;
        trial(next, &self.staged, &["--build-modules"], BUILD_LIMIT)?;
        self.record(journal, "trial-intent")?;
        trial(next, &self.staged, &[], TRIAL_LIMIT)?;
        self.record(journal, "trial-passed")?;
        self.record(journal, "staged-database-stop-intent")?;
        moss_launcher::database::stop_database(next, &self.staged)
            .map_err(|_| anyhow::anyhow!("Cannot stop staged database"))?;
        self.record(journal, "staged-database-stopped")
    }
    pub fn select(&self, journal: &mut journal::Journal) -> Result<()> {
        moss_backup::create_private_dir(self.retained.parent().unwrap())?;
        self.record(journal, "member-switch-intent")?;
        journal::rename(&self.instance, &self.retained)?;
        self.record(journal, "old-cluster-retained")?;
        journal::rename(&self.staged, &self.instance)?;
        self.record(journal, "cluster-selected")
    }
}
impl Drop for Generation {
    fn drop(&mut self) {
        let _ = moss_launcher::database::stop_database(&self.next, &self.staged);
    }
}

/// Starts the new server once against the migrated copy. It must report success in time.
fn trial(next: &Path, staged: &Path, step: &[&str], limit: Duration) -> Result<()> {
    let mut child = moss_launcher::runtime::command(next, "moss-server")
        .args(["trial", "--instance"])
        .arg(staged)
        .args(step)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("moss-update: the trial start ran out of time");
            bail!("The new version did not start in time");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // The trial has exited, and its report is a few short lines at most.
    let mut report = String::new();
    if let Some(output) = child.stdout.take() {
        output.take(64 * 1024).read_to_string(&mut report)?;
    }
    if status.success() && report.lines().any(|line| line == TRIAL_PASSED) {
        return Ok(());
    }
    // Trial failures are fixed words. Nothing else the new version printed is repeated.
    if let Some(code) = report
        .lines()
        .find_map(|line| line.strip_prefix("moss-trial failed "))
        .filter(|code| {
            code.len() <= 32 && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
    {
        eprintln!("moss-update: the trial start failed: {code}");
    }
    bail!("The new version failed its trial start")
}
