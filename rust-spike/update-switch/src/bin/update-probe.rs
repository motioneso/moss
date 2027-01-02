//! Native runner probe: only fixed outcomes and numeric schema versions reach stdout.
use anyhow::{ensure, Context, Result};
use bundled_db::{
    cluster::{self, Endpoint},
    layout::Layout,
    secrets, APP_DATABASE, SUPERUSER,
};
use std::path::Path;
#[cfg(windows)]
fn copy_fixture(source: &Path, target: &Path) -> Result<()> {
    // Python copytree does not preserve the DACLs required when Layout opens the copy.
    // These are stopped, generated fixture trees, never live database snapshots.
    drop(portability::windows_private::create_directory(target)?);
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = target.join(entry.file_name());
        if kind.is_dir() {
            copy_fixture(&entry.path(), &target)?;
        } else {
            ensure!(kind.is_file(), "fixture contains a special entry");
            let mut source = std::fs::File::open(entry.path())?;
            let mut target = portability::windows_private::create_file(&target)?;
            std::io::copy(&mut source, &mut target)?;
        }
    }
    Ok(())
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let instance = Path::new(args.get(1).context("instance")?);
    #[cfg(windows)]
    if args[0] == "copy-fixture" {
        let target = Path::new(args.get(2).context("fixture target")?);
        copy_fixture(instance, target)?;
        Layout::open(&target.join("database"))?;
        println!("copied fixture database layout opened");
        return Ok(());
    }
    if args[0] == "hold-consumer" {
        let _guard = portability::update_fence::consumer(instance)?;
        std::fs::write(args.get(2).context("ready marker")?, b"ready")?;
        let release = Path::new(args.get(3).context("release marker")?);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(240);
        while !release.exists() {
            ensure!(std::time::Instant::now() < until, "writer was not released");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::fs::create_dir_all(instance.join("vault/notes"))?;
        std::fs::write(
            instance.join("vault/notes/drained.txt"),
            b"writer drained before snapshot",
        )?;
        return Ok(());
    }
    if args[0] == "clean" {
        // running.json disappears before the detached login service finishes both database
        // stop calls. Wait for its lifetime guard before deleting this stopped fixture.
        let mut guards = Vec::new();
        for name in ["service.lock", portability::update_fence::CONSUMERS] {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(instance.join(name))?;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(210);
            while !portability::file_lock::try_exclusive(&file)? {
                ensure!(
                    std::time::Instant::now() < until,
                    "fixture still has consumers"
                );
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            guards.push(file);
        }
        let layout = Layout::open(&instance.join("database"))?;
        let _lock = cluster::lock(&layout).map_err(anyhow::Error::msg)?;
        cluster::clear_leftovers(&layout).map_err(anyhow::Error::msg)?;
        return Ok(());
    }
    let _consumer = if args[0] == "outbound" {
        Some(portability::update_fence::consumer(instance)?)
    } else {
        None
    };
    let layout = Layout::open(&instance.join("database"))?;
    let state = cluster::read_state(&layout).map_err(anyhow::Error::msg)?;
    let endpoint = Endpoint::from_json(&state["endpoint"], &layout.run).context("not running")?;
    let password = secrets::existing(&layout, SUPERUSER).map_err(anyhow::Error::msg)?;
    let mut db = endpoint
        .connect(SUPERUSER, &password, APP_DATABASE)
        .map_err(anyhow::Error::msg)?;
    match args[0].as_str() {
        "worker-connections" => {
            let count: i64 = db.query_one("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND usename = 'jarvis_worker_runtime'", &[])?.get(0);
            println!("{count}");
        }
        "schema" => {
            let version: i64 = db.query_one("SELECT COALESCE(MAX(substring(version from '^[0-9]+')::bigint),0) FROM app.schema_migrations", &[])?.get(0);
            println!("{version}");
        }
        "outbound" => {
            // A real fixture worker commits its claim before sending the HTTP action. The old
            // snapshot still has the queued job, so an unsafe rollback would send it again.
            let rows = db.query(
                "UPDATE backup_proof.jobs SET state='sent' WHERE state='queued' RETURNING id",
                &[],
            )?;
            if !rows.is_empty() {
                use std::io::{Read, Write};
                let host = args.get(2).context("canary endpoint")?;
                let mut socket = std::net::TcpStream::connect(host)?;
                socket.set_read_timeout(Some(std::time::Duration::from_secs(240)))?;
                write!(socket, "GET /effect HTTP/1.0\r\nHost: {host}\r\n\r\n")?;
                let _ = socket.read_to_end(&mut Vec::new());
            }
        }
        "verify-accepted" => {
            let bytes = std::fs::read(instance.join("vault/notes/accepted.txt"))?;
            use sha2::{Digest, Sha256};
            ensure!(
                db.query_one(
                    "SELECT sha256 FROM backup_proof.notes WHERE name='accepted'",
                    &[]
                )?
                .get::<_, String>(0)
                    == format!("{:x}", Sha256::digest(bytes)),
                "accepted write missing"
            );
        }
        "verify" | "verify-old" => {
            let row = db.query_one(
                "SELECT path, size, sha256 FROM backup_proof.attachments",
                &[],
            )?;
            let path: String = row.get(0);
            let bytes = std::fs::read(instance.join(path))?;
            use sha2::{Digest, Sha256};
            ensure!(
                row.get::<_, i64>(1) == bytes.len() as i64
                    && row.get::<_, String>(2) == format!("{:x}", Sha256::digest(&bytes))
                    && row.get::<_, String>(2) == *args.get(2).context("expected attachment")?,
                "attachment mismatch"
            );
            ensure!(
                db.query_one("SELECT value FROM backup_proof.markers", &[])?
                    .get::<_, String>(0)
                    == *args.get(3).context("expected marker")?,
                "planted row changed"
            );
            ensure!(
                db.query_one(
                    "SELECT count(*) FROM backup_proof.notes WHERE name='late'",
                    &[]
                )?
                .get::<_, i64>(0)
                    == 0,
                "late write reached target"
            );
            ensure!(
                !instance.join("vault/notes/late.txt").exists(),
                "late file reached target"
            );
            if args[0] == "verify" {
                ensure!(
                    db.query_one("SELECT count(*) FROM app.phase7_update_proof", &[])?
                        .get::<_, i64>(0)
                        == 1,
                    "N+1 migration missing"
                );
            }
            println!("data, attachment and new migration verified");
        }
        "refused" => {
            for role in bundled_db::RUNTIME_ROLES {
                let password = secrets::existing(&layout, role).map_err(anyhow::Error::msg)?;
                ensure!(
                    endpoint.connect(role, &password, APP_DATABASE).is_err(),
                    "old runtime can still sign in"
                );
            }
            println!("old app and worker database logins refused");
        }
        _ => anyhow::bail!("unknown probe"),
    }
    Ok(())
}
fn main() {
    if run().is_err() {
        eprintln!("update probe failed");
        std::process::exit(1);
    }
}
