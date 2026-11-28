//! Server-only apply command. Failure leaves the journal, both copies and the fence for part 9.
mod download;
mod journal;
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
    key_id: String,
    public_key: PathBuf,
    /// An administrator-installed additional trust root, never one supplied by the feed.
    feed_ca: Option<PathBuf>,
    /// Test pause is only a barrier; it never changes the apply decisions.
    pause_after_snapshot: Option<PathBuf>,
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
fn lock(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    ensure!(
        portability::file_lock::try_exclusive(&file)?,
        "Another update or consumer is active"
    );
    Ok(file)
}
fn stop_consumers(instance: &Path) -> Result<(fs::File, fs::File)> {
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
    if let Ok(running) = moss_network::instance::Running::read(instance) {
        result(moss_network::config::private_write(
            &instance.join(moss_network::tls::STOP_FILE),
            running.pid.to_string().as_bytes(),
        ))?;
    }
    let until = Instant::now() + Duration::from_secs(210);
    loop {
        if !instance.join(moss_network::instance::RUNNING_FILE).exists() {
            if let Ok(file) = lock(&instance.join("service.lock")) {
                if let Ok(consumers) = lock(&instance.join(portability::update_fence::CONSUMERS)) {
                    return Ok((file, consumers));
                }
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
fn fence_database(instance: &Path) -> Result<()> {
    let mut client = db(instance)?;
    let roles = client.query(
        "SELECT rolname FROM pg_roles WHERE rolcanlogin AND NOT rolsuper AND rolname !~ '^pg_'",
        &[],
    )?;
    for role in roles {
        let name: String = role.get(0);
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
    fs::remove_file(instance.join(portability::update_fence::FILE))?;
    fs::remove_file(instance.join(moss_launcher::service::STOPPED))?;
    journal::sync_parent(&instance.join(portability::update_fence::FILE))?;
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
    instance: &Path,
    next: &Path,
    retained: &Path,
) -> Result<()> {
    journal.record(
        "activated",
        json!({"instance":instance,"program":next,"retained":retained}),
    )
}
fn apply(plan: Apply) -> Result<()> {
    bundled_db::procs::protect_from_crash_dumps()?;
    let programs = plan.programs.canonicalize()?;
    let instance = result(moss_backup::resolve_instance(&plan.instance))?;
    let _update = lock(&programs.join("update.lock"))?;
    let old = result(moss_launcher::current(&programs))?;
    require_fence_protocol(&old)?;
    result(portability::update_fence::check(&instance).map_err(|e| e.to_string()))?;
    let schema: i64 = db(&instance)?.query_one("SELECT COALESCE(MAX(substring(version from '^[0-9]+')::bigint),0) FROM app.schema_migrations", &[])?.get(0);
    let client = Client {
        key_id: plan.key_id,
        public_key: fs::read_to_string(&plan.public_key)?.trim().into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        schema: schema.try_into()?,
    };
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
    journal.record("preflight", json!({"instance":instance,"oldProgram":old}))?;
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
    journal.record("fence-intent", json!({}))?;
    journal.record("drain-intent", json!({}))?;
    let consumer_locks = stop_consumers(&instance)?;
    journal.record("consumers-stopped", json!({}))?;
    // A stopped service has stopped its database too. Start only the old DB for capture.
    moss_launcher::database::ensure_database(&old, &instance, false)
        .map_err(|_| anyhow::anyhow!("Cannot start old database for snapshot"))?;
    fence_database(&instance)?;
    journal.record("writers-fenced", json!({}))?;
    let bundle = result(cluster::Bundle::new(&old.join("postgres")))?;
    journal.record("snapshot-intent", json!({}))?;
    let snapshot = result(moss_backup::capture::backup(&instance, &bundle, None))?;
    result(moss_backup::ledger::set_pinned(
        &instance,
        &snapshot.id,
        true,
    ))?;
    journal.record("snapshot", json!({"backupId":snapshot.id}))?;
    if let Some(pause) = plan.pause_after_snapshot.as_deref() {
        result(moss_backup::test_pause(pause, "snapshot"))?;
    }
    let stage_parent = work.join("staged");
    moss_backup::create_private_dir(&stage_parent)?;
    let staged = stage_parent.join(instance.file_name().context("Missing instance name")?);
    journal.record("restore-intent", json!({"staged":staged}))?;
    result(moss_backup::drill::restore_for_update(
        &instance,
        &bundle,
        &snapshot.id,
        &staged,
        &mut |step| {
            journal
                .record(step, json!({}))
                .map_err(|_| "Cannot record restore boundary".into())
        },
    ))?;
    // These records belong to the retired process, never to the staged instance.
    for name in [
        "running.json",
        "stop-request",
        "service.pid",
        "service.lock",
        "server.log",
    ] {
        let _ = fs::remove_file(staged.join(name));
    }
    journal::write_new(
        &staged.join(moss_launcher::service::STOPPED),
        b"Staged update\n",
    )?;
    journal.record("restored", json!({}))?;
    // Restored Windows credentials retain the fixed loopback port. Release it before
    // starting the staged supervisor; the original stays stopped and fenced thereafter.
    journal.record("old-database-stop-intent", json!({}))?;
    moss_launcher::database::stop_database(&old, &instance)
        .map_err(|_| anyhow::anyhow!("Cannot stop old database"))?;
    journal.record("old-database-stopped", json!({}))?;
    journal.record("migrate-intent", json!({}))?;
    moss_launcher::database::ensure_database(&next, &staged, false)
        .map_err(|_| anyhow::anyhow!("New migrations failed; original cluster retained"))?;
    journal.record("migrated", json!({}))?;
    journal.record("check-intent", json!({}))?;
    checked(
        &next,
        "moss-db",
        &[
            "check".as_ref(),
            "--root".as_ref(),
            staged.join("database").as_os_str(),
        ],
    )?;
    journal.record("checked", json!({}))?;
    journal.record("staged-database-stop-intent", json!({}))?;
    moss_launcher::database::stop_database(&next, &staged)
        .map_err(|_| anyhow::anyhow!("Cannot stop staged database"))?;
    journal.record("staged-database-stopped", json!({}))?;
    let retained_parent = work.join("retained");
    moss_backup::create_private_dir(&retained_parent)?;
    let retained = retained_parent.join(instance.file_name().unwrap());
    journal.record(
        "switch-intent",
        json!({"retained":retained,"staged":staged,"newProgram":next}),
    )?;
    // Windows directory handles must be closed before renaming either stopped cluster.
    drop(consumer_locks);
    journal::rename(&instance, &retained)?;
    journal.record("old-cluster-retained", json!({}))?;
    journal::rename(&staged, &instance)?;
    journal.record("cluster-selected", json!({}))?;
    // Both paths remain fenced until all selection changes and activation are durable.
    let selector = programs.join("current.next");
    journal::write_new(&selector, artifact.version.as_bytes())?;
    #[cfg(windows)]
    {
        keystore::replace_private_file(&selector, &programs.join("current"))?;
    }
    #[cfg(not(windows))]
    journal::rename(&selector, &programs.join("current"))?;
    journal.record("program-selected", json!({}))?;
    record_activation(&mut journal, &instance, &next, &retained)?;
    start_consumers(&programs, &instance, &journal_path)?;
    journal.record("consumers-started", json!({}))?;
    println!(
        "{}",
        json!({"ok":true,"journal":journal_path,"retained":retained,"version":artifact.version})
    );
    Ok(())
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let done = (|| -> Result<()> {
        ensure!(
            args.len() == 2 && args[0] == "apply",
            "Use moss-update apply PLAN_JSON"
        );
        let plan = serde_json::from_slice(&fs::read(&args[1])?)?;
        apply(plan)
    })();
    if let Err(error) = done {
        // Never forward database, subprocess or HTTP error text that might carry test/user data.
        eprintln!(
            "Moss update stopped ({}). Keep the update journal and both copies for recovery.",
            error.chain().count()
        );
        std::process::exit(1);
    }
}
