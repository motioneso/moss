//! Rolling an import back to the old Docker app, before Rust has accepted any write.
//!
//! `retire` stops the Rust instance for good: it removes the service, proves the folder is idle,
//! compares the data with what the import verified, and writes the retired mark. Every start
//! path checks that mark (`portability::update_fence::check`), so Rust cannot start again.
//! `release` then restarts the old app from a fence receipt. It refuses unless the retired mark
//! shows no writes, and it checks the old data against the export digest before any old writer
//! starts. After-writes rollback is a different path and is not handled here.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use bundled_db::cluster::{self, Bundle, Listen};
use bundled_db::layout::Layout;
use bundled_db::{secrets, APP_DATABASE, SUPERUSER};
use portability::update_fence;
use serde_json::{json, Value};

use crate::docker::{self, Docker};

/// Migration ledgers change when Rust applies its own migrations, so they do not count as writes.
pub(crate) const LEDGERS: [&str; 2] = ["app.schema_migrations", "app.module_schema_migrations"];

/// Same stable name the launcher gives the instance's service (FNV-1a over the folder path).
pub(crate) fn service_name(instance: &Path) -> Result<String, String> {
    let folder =
        std::fs::canonicalize(instance).map_err(|_| "Cannot resolve the instance folder")?;
    let mut hash = 0xcbf29ce484222325u64;
    for byte in folder.to_string_lossy().as_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    Ok(format!("moss-server-{hash:016x}"))
}

/// True when the service manager no longer knows the instance's unit. Other platforms rely on
/// the launcher's own removal, which this proof does not cover.
pub(crate) fn unregistered(instance: &Path) -> Result<bool, String> {
    if !cfg!(target_os = "linux") {
        return Ok(true);
    }
    let out = std::process::Command::new("systemctl")
        .args([
            "--user",
            "show",
            &format!("{}.service", service_name(instance)?),
            "--property=LoadState",
        ])
        .output()
        .map_err(|_| "Cannot ask the service manager")?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|l| l == "LoadState=not-found"))
}

/// Removes the service through the installed launcher, the same path the app uses.
pub(crate) fn remove_service(install: &Path, instance: &Path) -> Result<(), String> {
    let status = std::process::Command::new(install.join("moss-launcher"))
        .arg("service-remove")
        .arg(instance)
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|_| "Cannot run the Moss launcher")?;
    if status.success() {
        Ok(())
    } else {
        Err(refuse(
            "rollback_service_present",
            "The launcher could not remove the Rust service.",
        ))
    }
}

pub(crate) fn refuse(code: &str, why: &str) -> String {
    format!("{code}: {why}")
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|_| "Cannot read a rollback record")?)
        .map_err(|_| "Cannot parse a rollback record".into())
}

pub(crate) fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let tmp = path.with_extension("writing");
    let _ = std::fs::remove_file(&tmp);
    let mut file = crate::create_private_file(&tmp).map_err(|_| "Cannot save a rollback record")?;
    file.write_all(value.to_string().as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot persist a rollback record")?;
    std::fs::rename(&tmp, path).map_err(|_| "Cannot publish a rollback record")?;
    #[cfg(unix)]
    std::fs::File::open(path.parent().unwrap_or(Path::new(".")))
        .and_then(|d| d.sync_all())
        .map_err(|_| "Cannot persist the rollback folder")?;
    Ok(())
}

/// Every ordinary table in the database outside the system schemas, as `schema.table` keys.
/// Includes tables Rust created itself, so a write there counts too.
pub(crate) fn all_tables(client: &mut postgres::Client) -> Result<Value, String> {
    let rows = client
        .query(
            "SELECT n.nspname, c.relname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE c.relkind IN ('r','p') AND NOT c.relispartition \
             AND n.nspname NOT IN ('pg_catalog','information_schema','moss_rollback') AND n.nspname NOT LIKE 'pg_toast%' \
             ORDER BY 1, 2",
            &[],
        )
        .map_err(|_| "table list")?;
    let mut out = serde_json::Map::new();
    for row in rows {
        let (schema, name): (String, String) = (row.get(0), row.get(1));
        out.insert(format!("{schema}.{name}"), Value::Null);
    }
    Ok(Value::Object(out))
}

/// Canonical row digests of the listed tables (keys like `schema.table`) on an open connection.
pub(crate) fn table_digests(
    client: &mut postgres::Client,
    tables: &Value,
) -> Result<Value, String> {
    use postgres::fallible_iterator::FallibleIterator;
    use sha2::{Digest, Sha256};
    let mut out = serde_json::Map::new();
    for key in tables.as_object().ok_or("baseline")?.keys() {
        let (schema, name) = key.split_once('.').ok_or("baseline")?;
        let query = format!(
            "SELECT to_jsonb(t)::text FROM {}.{} t ORDER BY to_jsonb(t)::text COLLATE \"C\"",
            crate::quote_ident(schema),
            crate::quote_ident(name)
        );
        let mut hash = Sha256::new();
        let mut count = 0u64;
        let mut rows = client
            .query_raw(&query, std::iter::empty::<&str>())
            .map_err(|_| "row read")?;
        while let Some(row) = rows.next().map_err(|_| "row read")? {
            let text: String = row.try_get(0).map_err(|_| "row read")?;
            hash.update(text.as_bytes());
            hash.update(b"\n");
            count += 1;
        }
        out.insert(
            key.clone(),
            json!({"rows":count,"sha256":hex::encode(hash.finalize())}),
        );
    }
    Ok(Value::Object(out))
}

/// Row digests of the live Rust database, in the same canonical form the import verified.
fn current_digests(instance: &Path, pg: &Path, tables: &Value) -> Result<Value, String> {
    let bundle = Bundle::new(pg)?;
    let layout =
        Layout::open(&instance.join("database")).map_err(|_| "Cannot open the database folder")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let read: Result<Value, String> = (|| {
        let state = cluster::read_state(&layout)?;
        let endpoint =
            cluster::Endpoint::from_json(&state["endpoint"], &layout.run).ok_or("endpoint")?;
        let password = secrets::existing(&layout, SUPERUSER).map_err(|_| "credential")?;
        let mut client = endpoint
            .connect(SUPERUSER, &password, APP_DATABASE)
            .map_err(|_| "connection")?;
        client
            .batch_execute(
                "SET TIME ZONE 'UTC'; SET datestyle = 'ISO, YMD'; SET extra_float_digits = 3",
            )
            .map_err(|_| "session")?;
        table_digests(&mut client, tables)
    })();
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    let value = read.map_err(|e| format!("Cannot read the Rust data: {e}"))?;
    stopped?;
    Ok(value)
}

/// Tables whose rows differ from the import's verified digests, or that vanished.
fn changed(baseline: &Value, now: &Value) -> Vec<String> {
    baseline
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| !LEDGERS.contains(&k.as_str()) && now.get(k.as_str()) != Some(v))
        .map(|(k, _)| k.clone())
        .collect()
}

/// Removes the Rust service, then holds the service lock and the consumer lock exclusively, so
/// no server can start while the caller works. The locks release when the files drop.
pub(crate) fn stop_and_lock(instance: &Path, install: &Path) -> Result<[std::fs::File; 2], String> {
    // A refused earlier attempt already removed the service; removing it twice must not fail.
    if !unregistered(instance)? {
        remove_service(install, instance)?;
    }
    if !unregistered(instance)? {
        return Err(refuse(
            "rollback_service_present",
            "The Rust service is still registered.",
        ));
    }
    // A running server holds the shared consumer lock.
    let open = |name: &str| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(instance.join(name))
    };
    let service_lock = open("service.lock").map_err(|_| "Cannot open the service lock")?;
    let consumers = open(update_fence::CONSUMERS).map_err(|_| "Cannot open the consumer lock")?;
    for lock in [&service_lock, &consumers] {
        if !portability::file_lock::try_exclusive(lock).map_err(|_| "lock")? {
            return Err(refuse(
                "rollback_instance_running",
                "The Rust instance is still running.",
            ));
        }
    }
    Ok([service_lock, consumers])
}

/// Retires the Rust instance. `instance` is its folder and `install` the folder holding
/// `postgres/` and the launcher binaries. Refuses, leaving the instance stopped and unretired,
/// when Rust accepted a write or the baseline is missing.
pub fn retire(instance: &Path, install: &Path) -> Result<Value, String> {
    let state = crate::import::reconciliation(instance).map_err(|e| e.to_string())?;
    if state["state"] != "active" {
        return Err(refuse(
            "rollback_not_active",
            "Only an activated import can be rolled back.",
        ));
    }
    let baseline = state["reconciliation"]["verified"]["importedTables"].clone();
    if !baseline.is_object() {
        return Err(refuse(
            "rollback_no_baseline",
            "The import left no verified data record, so writes cannot be ruled out.",
        ));
    }
    let _locks = stop_and_lock(instance, install)?;
    let now = current_digests(instance, &install.join("postgres"), &baseline)?;
    let wrote = changed(&baseline, &now);
    if !wrote.is_empty() {
        return Err(refuse(
            "rollback_rust_wrote",
            &format!(
                "Rust changed {} table(s) after the import ({}); run freeze-instance for the after-writes rollback instead.",
                wrote.len(),
                wrote.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let marker = json!({"kind":"moss-instance-retired","version":1,"service":service_name(instance)?,
        "writes":false,"tablesChecked":baseline.as_object().map(|o| o.len()).unwrap_or(0),"retiredAt":crate::now_seconds()});
    write_json(&instance.join(update_fence::RETIRED), &marker)?;
    Ok(json!({"retired":true,"writes":false,"tablesChecked":marker["tablesChecked"]}))
}

fn container_ids(receipt: &Value) -> Vec<String> {
    receipt["containers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["id"].as_str().map(str::to_owned))
        .collect()
}

/// Restarts the old app. Order: verify Rust is retired, start only the database (still restart=no
/// and off the network), compare its data with the export digest, then restore restart policies
/// and networking, then start the app and worker. A failure
/// before the last step leaves the old side stopped, so at most one side can ever write.
pub fn release(receipt_path: &Path, instance: &Path) -> Result<Value, String> {
    // 1. Rust must be retired with no writes, and not running or registered.
    require_retired(instance)?;
    // 2. The receipt must still describe a fully fenced old source.
    let mut receipt = read_json(receipt_path)?;
    let resuming = receipt["stage"] == "releasing";
    if resuming {
        receipt["stage"] = json!("fenced");
    }
    docker::check_fence(&receipt)?;
    receipt["stage"] = json!("releasing");
    let original = receipt["originalDigest"].clone();
    if !original.is_object() {
        return Err(refuse(
            "release_no_digest",
            "The receipt has no record of the old data.",
        ));
    }
    restart_sources(receipt_path, receipt)
}

/// Starts the old app again after an export that never led to an import (the names were refused,
/// or the owner changed their mind). `nothing_imported` is the
/// owner's confirmation that no Rust instance took this data. Once Rust has taken it, only
/// `release` or the reconcile path is safe. The old database is compared with the export digest
/// when the export got far enough to record one.
pub fn start_again(receipt_path: &Path, nothing_imported: bool) -> Result<Value, String> {
    if !nothing_imported {
        return Err(refuse(
            "start_needs_confirmation",
            "Add --nothing-imported to confirm no Moss on this or another computer has taken this data.",
        ));
    }
    let mut receipt = read_json(receipt_path)?;
    if receipt["kind"] != "moss-docker-fence" || receipt["version"] != 1 {
        return Err("Not a supported Docker fence receipt".into());
    }
    // Staging a move onto a Moss computer marks the receipt (see `mark_data_taken`). From then
    // on the old app may only start through `release-fence`, which needs Rust retired first.
    if receipt["dataTaken"] == true {
        return Err(refuse(
            "start_data_taken",
            "A Moss already took this data. Start the old app only with release-fence, after that Moss is retired.",
        ));
    }
    match receipt["stage"].as_str() {
        Some("fenced") => (),
        // Only a half-finished `start-old-app` can resume here. A `releasing` receipt from
        // `release` belongs to the Rust-retired path and must finish through `release-fence`.
        Some("releasing") if receipt["restartedBy"] == "start-old-app" => {
            receipt["stage"] = json!("fenced")
        }
        Some("releasing") => {
            return Err(refuse(
                "start_use_release",
                "This receipt is part way through release-fence. Finish it with release-fence.",
            ))
        }
        Some("released") => {
            return Err(refuse(
                "start_already_released",
                "The old app was already started again from this receipt.",
            ))
        }
        Some("fencing") => {
            return Err(refuse(
                "start_partly_fenced",
                "The export stopped before the old app was fully stopped. Check each container with docker ps, then start the stopped ones with docker start.",
            ))
        }
        _ => return Err("Not a supported Docker fence receipt".into()),
    }
    // Same live checks as `release`: full identities, everything stopped, nothing else writing.
    docker::check_fence(&receipt)?;
    receipt["stage"] = json!("releasing");
    receipt["restartedBy"] = json!("start-old-app");
    restart_sources(receipt_path, receipt)
}

/// Records on the fence receipt that a Moss staged this export, so `start_again` refuses.
/// Best effort: the receipt may sit on another computer, where only the owner's confirmation applies.
pub fn mark_data_taken(receipt_path: &Path) -> Result<(), String> {
    let mut receipt = read_json(receipt_path)?;
    if receipt["kind"] != "moss-docker-fence" || receipt["version"] != 1 {
        return Err("Not a supported Docker fence receipt".into());
    }
    receipt["dataTaken"] = json!(true);
    docker::receipt_write(receipt_path, &receipt, false)
}

fn restart_sources(receipt_path: &Path, mut receipt: Value) -> Result<Value, String> {
    docker::receipt_write(receipt_path, &receipt, false)?;
    let ids = container_ids(&receipt);
    let original = receipt["originalDigest"].clone();
    let checked = original.is_object();
    // The database is always the last container in the receipt inventory.
    let db_id = original["databaseContainer"]
        .as_str()
        .or_else(|| ids.last().map(String::as_str))
        .ok_or("receipt database")?
        .to_owned();
    // 3. Database alone with restart=no and no network, then compare before anything else changes.
    Docker.output(&["start", &db_id], "start the old database")?;
    let verdict = if checked {
        verify_original(&original, &db_id)
    } else {
        Ok(())
    };
    if let Err(e) = verdict {
        let _ = Docker.output(&["stop", "--time", "30", &db_id], "stop the old database");
        return Err(refuse("release_data_changed", &e));
    }
    // 4. Only after the data matches: restart policies, then networking for the database.
    for c in receipt["containers"].as_array().into_iter().flatten() {
        let policy = &c["restartBefore"];
        let name = policy["Name"].as_str().unwrap_or("no");
        let spec = match (name, policy["MaximumRetryCount"].as_u64()) {
            ("on-failure", Some(n)) if n > 0 => format!("on-failure:{n}"),
            (n, _) => n.to_owned(),
        };
        Docker.output(
            &["update", &format!("--restart={spec}"), id_of(c)],
            "restore a container restart policy",
        )?;
    }
    let short = &db_id[..12.min(db_id.len())];
    let mut reconnected = BTreeSet::new();
    for c in receipt["containers"].as_array().into_iter().flatten() {
        if id_of(c) != db_id {
            continue;
        }
        for network in c["networksBefore"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let mut args = vec!["network".to_owned(), "connect".to_owned()];
            for alias in c["networkAliases"][network]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if alias != short {
                    args.extend(["--alias".to_owned(), alias.to_owned()]);
                }
            }
            args.extend([network.to_owned(), db_id.clone()]);
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            Docker.output(&refs, "reconnect the old database to its network")?;
            reconnected.insert(network.to_owned());
        }
    }
    // 5. Writers.
    for container in ids.iter().filter(|c| **c != db_id) {
        Docker.output(&["start", container], "start an old app or worker")?;
    }
    receipt["stage"] = json!("released");
    docker::receipt_write(receipt_path, &receipt, false)?;
    Ok(
        json!({"released":true,"containers":ids.len(),"networks":reconnected.len(),
        "dataMatches":checked}),
    )
}

/// Refuses unless the retired mark shows a write-free instance that is neither registered nor running.
fn require_retired(instance: &Path) -> Result<(), String> {
    let marker = read_json(&instance.join(update_fence::RETIRED))
        .map_err(|_| refuse("release_not_retired", "Retire the Rust instance first."))?;
    if marker["writes"] == true {
        return Err(refuse(
            "release_rust_wrote",
            "Rust took writes. The old app can only start on a reconciled recovery copy.",
        ));
    }
    if marker["kind"] != "moss-instance-retired" || marker["writes"] != false {
        return Err(refuse(
            "release_not_retired",
            "The retired mark does not show a write-free instance.",
        ));
    }
    if !unregistered(instance)? {
        return Err(refuse(
            "release_rust_registered",
            "The Rust service is still registered.",
        ));
    }
    let consumers = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(instance.join(update_fence::CONSUMERS))
        .map_err(|_| "Cannot open the consumer lock")?;
    if !portability::file_lock::try_exclusive(&consumers).map_err(|_| "lock")? {
        return Err(refuse(
            "release_rust_running",
            "The Rust instance is still running.",
        ));
    }
    Ok(())
}

fn id_of(c: &Value) -> &str {
    c["id"].as_str().unwrap_or("")
}

pub(crate) fn verify_original(original: &Value, db_id: &str) -> Result<(), String> {
    let database = original["database"].as_str().ok_or("receipt database")?;
    // The database may need a moment to accept connections after `docker start`.
    let mut now = Err(String::new());
    for _ in 0..30 {
        now = Docker.row_digests(db_id, database, &original["tables"]);
        if now.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    if now? != original["rowDigests"] {
        return Err("The old database rows differ from the export.".into());
    }
    for m in original["mounts"].as_array().into_iter().flatten() {
        let now = docker::mount_digest(
            m["container"].as_str().unwrap_or(""),
            m["target"].as_str().unwrap_or(""),
        )?;
        if now != m["digest"] {
            return Err("The old vault files differ from the export.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(dir: &Path) -> std::path::PathBuf {
        let path = dir.join("move.fence.json");
        std::fs::write(
            &path,
            json!({"kind":"moss-docker-fence","version":1,"stage":"fenced","containers":[]})
                .to_string(),
        )
        .unwrap();
        path
    }

    #[test]
    fn start_again_refuses_once_a_moss_took_the_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = receipt(dir.path());
        mark_data_taken(&path).unwrap();
        assert_eq!(read_json(&path).unwrap()["dataTaken"], true);
        let error = start_again(&path, true).unwrap_err();
        assert!(error.starts_with("start_data_taken"), "{error}");
    }

    #[test]
    fn start_again_refuses_a_release_fence_receipt_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("move.fence.json");
        std::fs::write(
            &path,
            json!({"kind":"moss-docker-fence","version":1,"stage":"releasing","containers":[]})
                .to_string(),
        )
        .unwrap();
        let error = start_again(&path, true).unwrap_err();
        assert!(error.starts_with("start_use_release"), "{error}");
    }
}
