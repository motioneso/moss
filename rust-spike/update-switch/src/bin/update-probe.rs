//! Native runner probe: only fixed outcomes and numeric schema versions reach stdout.
use anyhow::{ensure, Context, Result};
use bundled_db::{
    cluster::{self, Endpoint},
    layout::Layout,
    secrets, APP_DATABASE, SUPERUSER,
};
use std::path::Path;
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let instance = Path::new(args.get(1).context("instance")?);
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
    let layout = Layout::open(&instance.join("database"))?;
    let state = cluster::read_state(&layout).map_err(anyhow::Error::msg)?;
    let endpoint = Endpoint::from_json(&state["endpoint"], &layout.run).context("not running")?;
    let password = secrets::existing(&layout, SUPERUSER).map_err(anyhow::Error::msg)?;
    let mut db = endpoint
        .connect(SUPERUSER, &password, APP_DATABASE)
        .map_err(anyhow::Error::msg)?;
    match args[0].as_str() {
        "schema" => {
            let version: i64 = db.query_one("SELECT COALESCE(MAX(substring(version from '^[0-9]+')::bigint),0) FROM app.schema_migrations", &[])?.get(0);
            println!("{version}");
        }
        "verify" => {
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
            ensure!(
                db.query_one("SELECT count(*) FROM app.phase7_update_proof", &[])?
                    .get::<_, i64>(0)
                    == 1,
                "N+1 migration missing"
            );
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
