//! Server-only update transaction and journal-driven recovery.
mod download;
mod generation;
mod journal;
#[cfg(all(test, windows))]
mod process_tests;
mod recovery;
use anyhow::{ensure, Context, Result};
use bundled_db::{
    cluster::{self, Endpoint},
    layout::Layout,
    secrets, APP_DATABASE, SUPERUSER,
};
use moss_app_update::Client;
use serde::Deserialize;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Apply {
    programs: PathBuf,
    instance: PathBuf,
    feed: String,
    /// Omit both `keyId` and `publicKey` for release builds to use Moss's pinned production key.
    #[serde(default)]
    key_id: Option<String>,
    #[serde(default)]
    public_key: Option<PathBuf>,
    /// An administrator-installed additional trust root, never one supplied by the feed.
    feed_ca: Option<PathBuf>,
    /// Test pause is only a barrier; it never changes the apply decisions.
    pause_after_snapshot: Option<PathBuf>,
}
fn client_for_plan(plan: &Apply, schema: u64) -> Result<Client> {
    match (&plan.key_id, &plan.public_key) {
        (None, None) => Ok(Client::release(
            std::env::consts::OS,
            std::env::consts::ARCH,
            schema,
        )),
        (Some(key_id), Some(public_key_path)) => {
            ensure!(!key_id.is_empty(), "Empty app update signing key ID");
            Ok(Client {
                key_id: key_id.clone(),
                public_key: fs::read_to_string(public_key_path)?.trim().into(),
                os: std::env::consts::OS.into(),
                arch: std::env::consts::ARCH.into(),
                schema,
            })
        }
        (Some(_), None) | (None, Some(_)) => {
            anyhow::bail!(
                "Update plan must supply both keyId and publicKey, or neither for release trust"
            )
        }
    }
}
fn result<T>(value: Result<T, String>) -> Result<T> {
    value.map_err(anyhow::Error::msg)
}
fn db(instance: &Path) -> Result<postgres::Client> {
    let layout = Layout::open(&instance.join("database"))?;
    let state = result(cluster::read_state(&layout))?;
    let endpoint =
        Endpoint::from_json(&state["endpoint"], &layout.run).context("Database is not running")?;
    let password = result(secrets::existing(&layout, SUPERUSER))?;
    result(endpoint.connect(SUPERUSER, &password, APP_DATABASE))
}
fn try_lock(path: &Path) -> Result<Option<fs::File>> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    if portability::file_lock::try_exclusive(&file)? {
        Ok(Some(file))
    } else {
        Ok(None)
    }
}
fn lock(path: &Path) -> Result<fs::File> {
    try_lock(path)?.context("Another update or consumer is active")
}
fn fence_instance(instance: &Path) -> Result<()> {
    journal::write_new(
        &instance.join(portability::update_fence::FILE),
        b"Update in progress\n",
    )?;
    // Start and queued login actions also honor this part-2 marker.
    if !instance.join(moss_launcher::service::STOPPED).exists() {
        journal::write_new(
            &instance.join(moss_launcher::service::STOPPED),
            b"Update in progress\n",
        )?;
    }
    Ok(())
}
fn stop_consumers(instance: &Path) -> Result<(fs::File, fs::File)> {
    if let Ok(running) = moss_network::instance::Running::read(instance) {
        result(moss_network::config::private_write(
            &instance.join(moss_network::tls::STOP_FILE),
            running.pid.to_string().as_bytes(),
        ))?;
    }
    let until = Instant::now() + Duration::from_secs(210);
    loop {
        if let Ok(file) = lock(&instance.join("service.lock")) {
            if let Ok(consumers) = lock(&instance.join(portability::update_fence::CONSUMERS)) {
                // A killed server cannot remove its running record. The exclusive consumer
                // guard, rather than the PID file, proves that it and its writers have exited.
                journal::remove(&instance.join(moss_network::instance::RUNNING_FILE))?;
                journal::remove(&instance.join(moss_network::tls::STOP_FILE))?;
                return Ok((file, consumers));
            }
        }
        ensure!(
            Instant::now() < until,
            "Old server or workers did not stop; update stays fenced"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}
/// Legacy programs cannot prove detached children drained, so refuse before shutdown.
fn require_fence_protocol(install: &Path) -> Result<()> {
    let output = moss_launcher::runtime::command(install, "moss-server")
        .arg("update-fence-protocol")
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        output.status.success()
            && output.stdout == format!("{}\n", portability::update_fence::PROTOCOL).as_bytes(),
        "This version does not support the update writer fence"
    );
    Ok(())
}
fn fence_database(instance: &Path, journal: &mut journal::Journal) -> Result<()> {
    let mut client = db(instance)?;
    let roles = client.query(
        "SELECT rolname FROM pg_roles WHERE rolcanlogin AND NOT rolsuper AND rolname !~ '^pg_'",
        &[],
    )?;
    let names: Vec<String> = roles.iter().map(|r| r.get(0)).collect();
    journal.record(
        "database-fence-intent",
        json!({"instance":instance,"loginRoles":names}),
    )?;
    for name in names {
        client.batch_execute(&format!(
            "ALTER ROLE {} NOLOGIN",
            moss_backup::quote_ident(&name)
        ))?;
    }
    // Existing sessions must not commit a write after the snapshot, even if they ignore the file fence.
    client.query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = current_database() AND pid <> pg_backend_pid()", &[])?;
    Ok(())
}
fn checked(install: &Path, name: &str, args: &[&std::ffi::OsStr]) -> Result<()> {
    let output = moss_launcher::runtime::command(install, name)
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        output.status.success(),
        "New version's database checks failed"
    );
    Ok(())
}
fn start_consumers(programs: &Path, instance: &Path, journal_path: &Path) -> Result<()> {
    journal::require_activation(journal_path)?;
    launch_consumers(programs, instance)
}
fn launch_consumers(programs: &Path, instance: &Path) -> Result<()> {
    journal::remove(&instance.join(portability::update_fence::FILE))?;
    journal::remove(&instance.join(moss_launcher::service::STOPPED))?;
    // Best effort: lets older installs drop the retired start limit without a hand edit.
    let _ = moss_launcher::service::refresh_registration(programs, instance);
    let mut command =
        Command::new(programs.join(format!("moss-launcher{}", std::env::consts::EXE_SUFFIX)));
    command
        .arg("service-run")
        .arg(instance)
        .stdin(Stdio::null())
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
    let mut child = command.spawn()?;
    let until = Instant::now() + Duration::from_secs(210);
    loop {
        if moss_network::instance::Running::read(instance).is_ok() {
            return Ok(());
        }
        ensure!(
            child.try_wait()?.is_none(),
            "New consumers stopped; keep both clusters for recovery"
        );
        ensure!(
            Instant::now() < until,
            "New consumers did not become ready; keep both clusters for recovery"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn record_activation(
    journal: &mut journal::Journal,
    members: &[generation::Generation],
    next: &Path,
) -> Result<()> {
    journal.record("activated", json!({"program":next,"instances":members.iter().map(|g| json!({"instance":g.instance,"retained":g.retained,"resume":g.resume})).collect::<Vec<_>>()}))
}
/// Preflight may start a stopped database, but never workers. Restore its stopped state on refusal.
struct DatabaseCleanup<'a> {
    install: &'a Path,
    folders: Vec<PathBuf>,
}
impl Drop for DatabaseCleanup<'_> {
    fn drop(&mut self) {
        for folder in &self.folders {
            let _ = moss_launcher::database::stop_database(self.install, folder);
        }
    }
}
fn apply(plan: Apply) -> Result<()> {
    let programs = plan.programs.canonicalize()?;
    let instance = result(moss_backup::resolve_instance(&plan.instance))?;
    let _update = lock(&programs.join("update.lock"))?;
    ensure!(
        !programs.join(recovery::POINTER).exists(),
        "app_update_recovery_needed"
    );
    let old = result(moss_launcher::current(&programs))?;
    require_fence_protocol(&old)?;
    let _inventory = portability::installed_instances::freeze(&programs)?;
    let members = portability::installed_instances::cohort(&old, &instance)?;
    let mut cleanup = DatabaseCleanup {
        install: &old,
        folders: Vec::new(),
    };
    let mut schemas = Vec::new();
    let resume: Vec<_> = members
        .iter()
        .map(|member| {
            moss_network::instance::Running::read(member).is_ok()
                && !member.join(moss_launcher::service::STOPPED).exists()
        })
        .collect();
    let work = instance
        .parent()
        .context("Missing instance parent")?
        .join(format!(
            "update-{}",
            moss_backup::new_backup_id(moss_backup::now_seconds())
        ));
    #[cfg(windows)]
    drop(portability::windows_private::create_directory(&work)?);
    #[cfg(not(windows))]
    moss_backup::create_private_dir(&work)?;
    journal::sync_parent(&work)?;
    let journal_path = work.join("journal.jsonl");
    let mut journal = journal::Journal::create(&journal_path)?;
    journal.record(
        "preflight",
        json!({"instance":instance,"oldProgram":old,"instances":members,"resume":resume,"databaseRunning":members.iter().map(|m| moss_launcher::database::supervisor_running(&old, &m.join("database"))).collect::<Vec<_>>()}),
    )?;
    recovery::publish(&programs, &journal_path)?;
    let outcome = (|| -> Result<()> {
        for member in &members {
            result(portability::update_fence::check(member).map_err(|e| e.to_string()))?;
            if !moss_launcher::database::supervisor_running(&old, &member.join("database")) {
                cleanup.folders.push(member.clone());
            }
            journal.record("schema-inspect-intent", json!({"instance":member}))?;
            moss_launcher::database::ensure_database(&old, member, false)
                .map_err(|_| anyhow::anyhow!("Cannot inspect an installed database"))?;
            let schema: i64 = db(member)?.query_one("SELECT COALESCE(MAX(substring(version from '^[0-9]+')::bigint),0) FROM app.schema_migrations", &[])?.get(0);
            schemas.push(u64::try_from(schema)?);
            journal.record(
                "schema-inspected",
                json!({"instance":member,"schema":schema}),
            )?;
        }
        let client = client_for_plan(&plan, schemas[0])?;
        let http = download::http(plan.feed_ca.as_deref())?;
        let artifact = download::fetch(
            &http,
            &plan.feed,
            &client,
            &programs.join("update-seen.json"),
            &work.join("build.tar"),
            &mut journal,
        )?;
        ensure!(
            schemas
                .iter()
                .all(|s| (artifact.schema_min..=artifact.schema_max).contains(s)),
            "Build is incompatible with another local server's schema"
        );
        ensure!(
            !artifact.version.is_empty()
                && artifact.version.len() <= 100
                && artifact.version != "."
                && artifact.version != ".."
                && artifact
                    .version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)),
            "Invalid update version"
        );
        let next = programs.join("versions").join(&artifact.version);
        journal.record("unpack-intent", json!({"newProgram":next}))?;
        download::unpack(&work.join("build.tar"), &next, &artifact)?;
        require_fence_protocol(&next)?;
        journal.record("verified", json!({"newProgram":next,"artifact":artifact}))?;
        let members: Vec<_> = members
            .into_iter()
            .zip(resume)
            .enumerate()
            .map(|(index, (instance, resume))| {
                generation::Generation::new(instance, &work, index, resume, &next)
            })
            .collect();
        journal.record("fence-intent", json!({}))?;
        for member in &members {
            fence_instance(&member.instance)?;
        }
        cleanup.folders = members.iter().map(|g| g.instance.clone()).collect();
        journal.record("drain-intent", json!({}))?;
        let mut consumer_locks = Vec::new();
        for member in &members {
            consumer_locks.push(stop_consumers(&member.instance)?);
            member.record(&mut journal, "consumers-stopped")?;
        }
        for member in &members {
            member.prepare(
                &old,
                &next,
                &mut journal,
                plan.pause_after_snapshot
                    .as_deref()
                    .filter(|_| member.instance == instance),
            )?;
        }
        journal.record("switch-intent", json!({"instances":members.iter().map(|g| &g.instance).collect::<Vec<_>>(),"newProgram":next}))?;
        // All original and staged folders remain fenced after Windows handles are released.
        drop(consumer_locks);
        for member in &members {
            member.select(&mut journal)?;
        }
        journal::select(&programs, &next)?;
        journal.record("program-selected", json!({}))?;
        record_activation(&mut journal, &members, &next)?;
        cleanup.folders.clear();
        for member in &members {
            if member.resume {
                start_consumers(&programs, &member.instance, &journal_path)?;
            } else {
                journal::require_activation(&journal_path)?;
                fs::remove_file(member.instance.join(portability::update_fence::FILE))?;
                journal::sync_parent(&member.instance.join(portability::update_fence::FILE))?;
            }
        }
        journal.record("consumers-started", json!({}))?;
        Ok(())
    })();
    drop(cleanup);
    drop(journal);
    match outcome {
        Ok(()) => {
            recovery::clear(&programs)?;
            println!("{}", json!({"ok":true,"journal":journal_path}));
            Ok(())
        }
        Err(_) => {
            let code = recovery::recover_locked(&programs, &journal_path)
                .unwrap_or(recovery::Outcome::RecoveryNeeded)
                .code();
            anyhow::bail!(code)
        }
    }
}
/// Prints `{"version":"...","notes":"..."}` for the signed release the feed offers. Nothing is stopped,
/// downloaded or switched. Failures print one fixed code.
fn check(plan: Apply) -> Result<()> {
    check_inner(plan).map_err(|error| match error.to_string().as_str() {
        known @ ("app_update_verify_failed" | "app_update_busy" | "app_update_no_network") => {
            anyhow::anyhow!(known.to_owned())
        }
        skip if skip.starts_with("app_update_feed_skip:") => anyhow::anyhow!(skip.to_owned()),
        _ => anyhow::anyhow!("app_update_check_failed"),
    })
}
/// True when the failure text says the connection itself never worked.
fn reaches_nothing(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "dns error",
        "failed to lookup",
        "network is unreachable",
        "no route to host",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}
fn check_inner(plan: Apply) -> Result<()> {
    let programs = plan.programs.canonicalize()?;
    let Some(_update) = try_lock(&programs.join("update.lock"))? else {
        anyhow::bail!("app_update_busy");
    };
    let client =
        client_for_plan(&plan, 0).map_err(|_| anyhow::anyhow!("app_update_check_failed"))?;
    let http = download::http(plan.feed_ca.as_deref())
        .map_err(|_| anyhow::anyhow!("app_update_check_failed"))?;
    let artifact = download::latest(
        &http,
        &plan.feed,
        &client,
        &programs.join("update-seen.json"),
    )
    .map_err(|error| {
        let text = format!("{error:#}");
        if let Some(status) = text.split("feed_soft_skip:").nth(1) {
            let digits: String = status.chars().take_while(char::is_ascii_digit).collect();
            return anyhow::anyhow!("app_update_feed_skip:{digits}");
        }
        // Signature, key and serial refusals are verification failures; the rest is the network.
        if text.contains("signing key")
            || text.contains("signature")
            || text.contains("serial")
            || text.contains("trust")
            || text.contains("expired")
        {
            anyhow::anyhow!("app_update_verify_failed")
        } else if reaches_nothing(&text) {
            anyhow::anyhow!("app_update_no_network")
        } else {
            anyhow::anyhow!("app_update_check_failed")
        }
    })?;
    println!(
        "{}",
        json!({"version":artifact.version,"notes":artifact.notes})
    );
    Ok(())
}
#[cfg(windows)]
fn prepare_process() {
    // A restarted database or service must not keep the desktop's updater capture pipe open.
    moss_launcher::service::stop_inheriting_std_handles();
}

fn main() {
    #[cfg(windows)]
    prepare_process();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let done = (|| -> Result<()> {
        bundled_db::procs::protect_from_crash_dumps()?;
        ensure!(
            args.len() == 2,
            "Use moss-update apply or check PLAN_JSON, or recover PROGRAMS"
        );
        if args[0] == "recover" {
            recovery::recover(Path::new(&args[1]))
        } else if args[0] == "check" {
            check(serde_json::from_slice(&fs::read(&args[1])?)?)
        } else {
            ensure!(args[0] == "apply", "Unknown update command");
            let plan = serde_json::from_slice(&fs::read(&args[1])?)?;
            apply(plan)
        }
    })();
    if let Err(error) = done {
        // Only fixed public codes may reach diagnostics, never vendor error text.
        let text = error.to_string();
        let code = match text.as_str() {
            "app_update_failed_rolled_back" => "app_update_failed_rolled_back",
            "app_update_verify_failed" => "app_update_verify_failed",
            "app_update_check_failed" => "app_update_check_failed",
            "app_update_busy" => "app_update_busy",
            "app_update_no_network" => "app_update_no_network",
            skip if skip.starts_with("app_update_feed_skip:") => skip,
            _ => "app_update_recovery_needed",
        };
        eprintln!("{code}: Keep the update journal and both copies.");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod trust_tests {
    use super::*;

    #[test]
    fn a_dead_connection_reads_as_no_network_but_a_bad_feed_does_not() {
        assert!(reaches_nothing(
            "error trying to connect: dns error: failed to lookup address"
        ));
        assert!(!reaches_nothing("operation timed out"));
        assert!(!reaches_nothing("tcp connect error: Connection refused"));
        assert!(!reaches_nothing("invalid peer certificate: UnknownIssuer"));
        assert!(!reaches_nothing("feed document is not valid JSON"));
    }

    fn sample_plan(key_id: Option<&str>, public_key: Option<PathBuf>) -> Apply {
        Apply {
            programs: PathBuf::from("/tmp/programs"),
            instance: PathBuf::from("/tmp/instance"),
            feed: "https://updates.example.invalid".into(),
            key_id: key_id.map(str::to_owned),
            public_key,
            feed_ca: None,
            pause_after_snapshot: None,
        }
    }

    #[test]
    fn release_plan_pins_real_production_app_update_key() {
        let client = client_for_plan(&sample_plan(None, None), 42).unwrap();
        assert_eq!(client.key_id, moss_app_update::RELEASE_SIGNING_KEY_ID);
        assert_eq!(
            client.public_key,
            moss_app_update::RELEASE_SIGNING_PUBLIC_KEY
        );
        assert_eq!(client.key_id, "moss-app-2026");
        assert_eq!(
            client.public_key,
            "1uBvRhQOhD0JULsL6WkeMvaF5TXiUl4TnL1lXsTPCEY="
        );
        assert_eq!(client.schema, 42);
    }

    #[test]
    fn partial_trust_override_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let key_file = dir.path().join("public-key.txt");
        fs::write(&key_file, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        assert!(client_for_plan(&sample_plan(Some("generated-ci"), None), 0).is_err());
        assert!(client_for_plan(&sample_plan(None, Some(key_file.clone())), 0).is_err());
        let explicit =
            client_for_plan(&sample_plan(Some("generated-ci"), Some(key_file)), 7).unwrap();
        assert_eq!(explicit.key_id, "generated-ci");
        assert_eq!(
            explicit.public_key,
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
        );
        assert_eq!(explicit.schema, 7);
    }
}
