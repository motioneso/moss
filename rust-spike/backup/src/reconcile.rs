//! Recovery copy for a rollback after Rust took writes (phase 8 part 4b).
//!
//! The old app never restarts on the original data. `prepare` clones the original database and
//! vault into new volumes and builds a plan from what Rust did. The owner reads the counts and
//! gives the plan's digest to `accept`. `accept` marks the plan in the copy, then starts the
//! cloned app on the copy. The original volumes are only ever mounted read-only.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::docker::{self, Docker};
use crate::rollback::{self, refuse};

pub const RECONCILE_FILE: &str = "rollback-reconcile.json";
const CONNECTORS: &str = "app.connector_accounts";
/// A held job is pushed far out and kept, so nothing runs or expires it until the owner decides.
const HOLD_START: &str = "2999-01-01";
const HOLD_KEEP: &str = "3000-01-01";

#[cfg(test)]
#[path = "reconcile_tests.rs"]
mod tests;

fn id_of(c: &Value) -> &str {
    c["id"].as_str().unwrap_or("")
}

fn short(id: &str) -> &str {
    &id[..12.min(id.len())]
}

/// Runs SQL in a database container as its superuser, over the local socket. Returns stdout.
fn psql(container: &str, db: &str, sql: &str) -> Result<String, String> {
    let script = "export PGPASSWORD=\"$POSTGRES_PASSWORD\"; exec psql --host=/var/run/postgresql -XAt -v ON_ERROR_STOP=1 --username=\"${POSTGRES_USER:-postgres}\" --dbname=\"$1\"";
    let mut child = Command::new("docker")
        .args([
            "exec",
            "-i",
            container,
            "sh",
            "-c",
            script,
            "moss-reconcile",
            db,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Docker is unavailable: run a recovery query")?;
    let sent = child.stdin.take().unwrap().write_all(sql.as_bytes());
    let out = child
        .wait_with_output()
        .map_err(|_| "Could not run a recovery query")?;
    if sent.is_err() || !out.status.success() {
        return Err("A recovery query failed.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn wait_ready(container: &str, db: &str) -> Result<(), String> {
    for _ in 0..60 {
        if psql(container, db, "SELECT 1").is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err("The recovery database did not become ready.".into())
}

fn uuid_list(ids: &[String]) -> String {
    // IDs come from our own queries and are checked as UUIDs, so quoting is enough.
    ids.iter()
        .filter(|i| i.len() == 36 && i.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .map(|i| format!("'{i}'"))
        .collect::<Vec<_>>()
        .join(",")
}

/// The volume names a container mounts, with the path inside it. Bind mounts are refused because
/// they cannot be copied safely.
fn volumes(info: &Value) -> Result<Vec<(String, String, bool)>, String> {
    let mut out = Vec::new();
    for m in info["Mounts"].as_array().into_iter().flatten() {
        if m["Type"] != "volume" {
            return Err(refuse(
                "reconcile_bind_mount",
                "The old app keeps data in a folder mount. Only Docker volumes can be copied.",
            ));
        }
        out.push((
            m["Name"].as_str().unwrap_or("").to_owned(),
            m["Destination"].as_str().unwrap_or("").to_owned(),
            m["RW"] == false,
        ));
    }
    Ok(out)
}

/// A container like `info` but with new volumes, no compose labels, no restart policy and no
/// original network. The environment goes through a private file, never the argument list.
fn create_clone(
    info: &Value,
    name: &str,
    network: &str,
    aliases: &[String],
    volume_map: &BTreeMap<String, String>,
    env_file: &Path,
) -> Result<(), String> {
    let cfg = &info["Config"];
    let env: Vec<&str> = cfg["Env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    // A leftover from a crashed run would block the private create, so clear it first.
    let _ = std::fs::remove_file(env_file);
    let mut file = crate::create_private_file(env_file).map_err(|_| "Cannot stage a clone")?;
    let written = file.write_all(env.join("\n").as_bytes());
    drop(file);
    if written.is_err() {
        let _ = std::fs::remove_file(env_file);
        return Err("Cannot stage a clone".into());
    }
    let mut args: Vec<String> = [
        "create",
        "--name",
        name,
        "--restart",
        "no",
        "--network",
        network,
    ]
    .map(String::from)
    .to_vec();
    args.extend(["--label".into(), "moss-recovery=1".into()]);
    args.extend(["--env-file".into(), env_file.to_string_lossy().into_owned()]);
    for a in aliases {
        args.extend(["--network-alias".into(), a.clone()]);
    }
    for (vol, dest, ro) in volumes(info)? {
        let new = volume_map.get(&vol).ok_or("unmapped volume")?;
        args.extend([
            "-v".into(),
            format!("{new}:{dest}{}", if ro { ":ro" } else { "" }),
        ]);
    }
    if let Some(w) = cfg["WorkingDir"].as_str().filter(|w| !w.is_empty()) {
        args.extend(["-w".into(), w.into()]);
    }
    if let Some(u) = cfg["User"].as_str().filter(|u| !u.is_empty()) {
        args.extend(["-u".into(), u.into()]);
    }
    for h in info["HostConfig"]["ExtraHosts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        args.extend(["--add-host".into(), h.into()]);
    }
    for (port, binds) in info["HostConfig"]["PortBindings"]
        .as_object()
        .into_iter()
        .flatten()
    {
        for b in binds.as_array().into_iter().flatten() {
            let ip = b["HostIp"].as_str().unwrap_or("");
            let host = b["HostPort"].as_str().unwrap_or("");
            let container = port.split('/').next().unwrap_or(port);
            let left = if ip.is_empty() {
                host.to_owned()
            } else {
                format!("{ip}:{host}")
            };
            args.extend(["-p".into(), format!("{left}:{container}")]);
        }
    }
    let entry: Vec<String> = cfg["Entrypoint"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    if let Some(first) = entry.first() {
        args.extend(["--entrypoint".into(), first.clone()]);
    } else {
        args.extend(["--entrypoint".into(), String::new()]);
    }
    args.push(cfg["Image"].as_str().ok_or("container image")?.to_owned());
    args.extend(entry.iter().skip(1).cloned());
    for c in cfg["Cmd"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        args.push(c.to_owned());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let made = Docker.output(&refs, "create a recovery container");
    let _ = std::fs::remove_file(env_file);
    made.map(|_| ())
}

/// Frozen Rust instance with writes, a branch record, no service and no running server.
fn require_frozen(instance: &Path) -> Result<Value, String> {
    let marker = rollback::read_json(&instance.join(portability::update_fence::RETIRED))
        .map_err(|_| refuse("reconcile_not_frozen", "Freeze the Rust instance first."))?;
    if marker["kind"] != "moss-instance-retired" || marker["writes"] != true {
        return Err(refuse(
            "reconcile_not_frozen",
            "Only an instance frozen after writes needs a recovery copy.",
        ));
    }
    crate::branch::record(instance).ok_or_else(|| {
        refuse(
            "reconcile_no_branch",
            "The frozen instance has no saved record of its writes.",
        )
    })
}

struct Facts {
    /// Source job IDs Rust finished.
    complete: Vec<String>,
    /// Source job IDs whose outcome in Rust is unknown or partial.
    hold: Vec<String>,
}

fn rust_facts(instance: &Path, install: &Path, project: &str) -> Result<Facts, String> {
    let installation = format!("docker-project:{project}");
    crate::branch::with_database(instance, install, |client, _| {
        let has: bool = client
            .query_one(
                "SELECT to_regclass('moss_import.pending_jobs') IS NOT NULL",
                &[],
            )
            .map_err(|_| "job record")?
            .get(0);
        let mut facts = Facts {
            complete: vec![],
            hold: vec![],
        };
        if !has {
            return Ok(facts);
        }
        let queue: bool = client
            .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
            .map_err(|_| "queue record")?
            .get(0);
        let sql = if queue {
            "SELECT p.source_job_id::text, p.disposition, j.state, coalesce(j.attempts, 0) \
             FROM moss_import.pending_jobs p LEFT JOIN moss_queue.jobs j \
             ON j.idempotency_key = p.source_job_id AND j.actor_user_id = p.actor_user_id \
             WHERE p.source_installation = $1 ORDER BY 1"
        } else {
            "SELECT p.source_job_id::text, p.disposition, NULL::text, 0 \
             FROM moss_import.pending_jobs p WHERE p.source_installation = $1 ORDER BY 1"
        };
        for row in client
            .query(sql, &[&installation])
            .map_err(|_| "job rows")?
        {
            let (id, disposition, state, attempts): (String, String, Option<String>, i32) =
                (row.get(0), row.get(1), row.get(2), row.get(3));
            match state.as_deref() {
                Some("completed") => facts.complete.push(id),
                Some("running") => facts.hold.push(id),
                Some("failed" | "pending") if attempts > 0 => facts.hold.push(id),
                None if disposition == "needs-reconciliation" => facts.hold.push(id),
                _ => {}
            }
        }
        Ok(facts)
    })
}

fn connector_ids(branch: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for m in branch["list"]["modules"].as_array().into_iter().flatten() {
        if let Some(t) = m["tables"].get(CONNECTORS) {
            out.extend(
                t["changed"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(String::from),
            );
        }
    }
    out
}

fn names(receipt: &Value) -> Result<(String, String, String), String> {
    // The receipt lists app, worker and database in the order the exporter fenced them; the
    // database is the one the digest names.
    let db = receipt["originalDigest"]["databaseContainer"]
        .as_str()
        .ok_or("receipt database")?;
    let others: Vec<&str> = receipt["containers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(id_of)
        .filter(|c| *c != db)
        .collect();
    if others.len() != 2 {
        return Err(refuse(
            "reconcile_shape",
            "Expected one old app and one old worker beside the database.",
        ));
    }
    Ok((db.to_owned(), others[0].to_owned(), others[1].to_owned()))
}

fn plan_digest(body: &Value) -> String {
    hex::encode(Sha256::digest(body.to_string().as_bytes()))
}

/// Builds the recovery copy and the plan. Starts no old app container and changes nothing in the
/// original. Prints counts only. The plan keeps IDs in the private reconcile file.
pub fn prepare(receipt_path: &Path, instance: &Path, install: &Path) -> Result<Value, String> {
    let branch = require_frozen(instance)?;
    let _locks = rollback::stop_and_lock(instance, install)?;
    let receipt = rollback::read_json(receipt_path)?;
    docker::check_fence(&receipt)?;
    let original = receipt["originalDigest"].clone();
    if !original.is_object() {
        return Err(refuse(
            "reconcile_no_digest",
            "The receipt has no record of the old data.",
        ));
    }
    let (db_id, app_id, worker_id) = names(&receipt)?;
    let suffix = short(&db_id).to_owned();
    let work = instance.join(RECONCILE_FILE);
    if let Ok(old) = rollback::read_json(&work) {
        if matches!(old["stage"].as_str(), Some("marked" | "recovered")) {
            return Err(refuse(
                "reconcile_already_accepted",
                "A recovery copy for this instance was already accepted.",
            ));
        }
        discard(&old);
    }
    let database = original["database"]
        .as_str()
        .ok_or("receipt database")?
        .to_owned();
    // 1. The original must still match the export before anything is copied from it.
    Docker.output(&["start", &db_id], "start the old database")?;
    let checked = rollback::verify_original(&original, &db_id);
    let stopped = Docker.output(&["stop", "--time", "30", &db_id], "stop the old database");
    checked.map_err(|e| refuse("reconcile_data_changed", &e))?;
    stopped?;
    // 2. Copy every volume the three containers use, mounting the originals read-only.
    let infos: Vec<(String, Value)> = [&db_id, &app_id, &worker_id]
        .iter()
        .map(|c| Docker.inspect(c).map(|i| (c.to_string(), i)))
        .collect::<Result<_, _>>()?;
    // Refuse a mount shape the copy cannot reproduce before anything is created.
    for (_, info) in &infos {
        volumes(info)?;
    }
    let helper_image = infos[0].1["Config"]["Image"]
        .as_str()
        .ok_or("database image")?
        .to_owned();
    let mut volume_map = BTreeMap::new();
    let mut created = Vec::new();
    for (_, info) in &infos {
        for (vol, _, _) in volumes(info)? {
            if volume_map.contains_key(&vol) {
                continue;
            }
            let new = format!("moss-recovery-{suffix}-{}", volume_map.len());
            Docker.output(&["volume", "create", &new], "create a recovery volume")?;
            created.push(new.clone());
            volume_map.insert(vol, new);
        }
    }
    // Written early so a failure below can still be cleaned up.
    let mut state = json!({"kind":"moss-rollback-reconcile","version":1,"stage":"copying",
        "volumes":created,"network":format!("moss-recovery-{suffix}"),
        "containers":{"database":format!("moss-recovery-{suffix}-db"),
                      "app":format!("moss-recovery-{suffix}-app"),
                      "worker":format!("moss-recovery-{suffix}-worker")}});
    rollback::write_json(&work, &state)?;
    for (source, new) in &volume_map {
        Docker.output(
            &[
                "run",
                "--rm",
                "--entrypoint",
                "sh",
                "-v",
                &format!("{source}:/from:ro"),
                "-v",
                &format!("{new}:/to"),
                &helper_image,
                "-c",
                "cp -a /from/. /to/",
            ],
            "copy a volume",
        )?;
    }
    let network = state["network"].as_str().unwrap().to_owned();
    Docker.output(
        &["network", "create", &network],
        "create the recovery network",
    )?;
    // 3. Clones. The database keeps its old network names so the app finds it.
    let mut aliases: Vec<String> = Vec::new();
    for c in receipt["containers"].as_array().into_iter().flatten() {
        if id_of(c) == db_id {
            for list in c["networkAliases"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.values())
            {
                for a in list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if a != short(&db_id) && !aliases.iter().any(|x| x == a) {
                        aliases.push(a.to_owned());
                    }
                }
            }
        }
    }
    let name = |k: &str| state["containers"][k].as_str().unwrap().to_owned();
    for (key, info) in [
        ("database", &infos[0].1),
        ("app", &infos[1].1),
        ("worker", &infos[2].1),
    ] {
        let a: &[String] = if key == "database" { &aliases } else { &[] };
        create_clone(
            info,
            &name(key),
            &network,
            a,
            &volume_map,
            &instance.join("recovery-env.tmp"),
        )?;
    }
    // 4. The copy must equal the original before it is trusted.
    let copy_db = name("database");
    Docker.output(&["start", &copy_db], "start the recovery database")?;
    wait_ready(&copy_db, &database)?;
    if Docker.row_digests(&copy_db, &database, &original["tables"])? != original["rowDigests"] {
        return Err(refuse(
            "reconcile_copy_differs",
            "The recovery database does not match the original.",
        ));
    }
    for m in original["mounts"].as_array().into_iter().flatten() {
        let source = m["container"].as_str().unwrap_or("");
        let clone = if source == app_id {
            name("app")
        } else {
            name("worker")
        };
        if docker::mount_digest(&clone, m["target"].as_str().unwrap_or(""))? != m["digest"] {
            return Err(refuse(
                "reconcile_copy_differs",
                "The recovery vault does not match the original.",
            ));
        }
    }
    // 5. What Rust did, and what the copy still has open.
    let project = receipt["guard"]["project"]
        .as_str()
        .ok_or("receipt project")?;
    let facts = rust_facts(instance, install, project)?;
    // A missing table is an empty case. Any other failure refuses, so a broken query can never
    // look like "nothing to protect".
    let has = |table: &str| -> Result<bool, String> {
        Ok(psql(
            &copy_db,
            &database,
            &format!("SELECT to_regclass('{table}') IS NOT NULL"),
        )?
        .trim()
            == "t")
    };
    let open: Vec<String> = if has("pgboss.job")? {
        psql(
            &copy_db,
            &database,
            "SELECT id FROM pgboss.job WHERE state IN ('created','retry','active') ORDER BY id",
        )?
        .lines()
        .map(str::to_owned)
        .collect()
    } else {
        Vec::new()
    };
    let in_copy = |ids: &[String]| -> Vec<String> {
        ids.iter().filter(|i| open.contains(i)).cloned().collect()
    };
    let complete = in_copy(&facts.complete);
    let hold = in_copy(&facts.hold);
    let accounts = if has("app.connector_accounts")? {
        psql(
            &copy_db,
            &database,
            "SELECT id FROM app.connector_accounts WHERE status = 'active' ORDER BY id",
        )?
    } else {
        String::new()
    };
    let pause: Vec<String> = connector_ids(&branch)
        .into_iter()
        .filter(|c| accounts.lines().any(|a| a == c))
        .collect();
    let plan = json!({"complete":complete,"hold":hold,"pause":pause});
    let report = json!({"jobsCompletedInRust":complete.len(),"jobsHeldForOwner":hold.len(),
        "connectorsToReconnect":pause.len(),"jobsOpenInCopy":open.len()});
    let digest = plan_digest(&json!({"plan":plan,"report":report}));
    Docker.output(
        &["stop", "--time", "30", &copy_db],
        "stop the recovery database",
    )?;
    state["stage"] = json!("prepared");
    state["plan"] = plan;
    state["report"] = report.clone();
    state["digest"] = json!(digest);
    state["database"] = json!(database);
    rollback::write_json(&work, &state)?;
    Ok(json!({"prepared":true,"report":report,"digest":digest,"originalUntouched":true}))
}

/// Removes a recovery copy that was never accepted.
fn discard(state: &Value) {
    for key in ["app", "worker", "database"] {
        if let Some(n) = state["containers"][key].as_str() {
            let _ = Docker.output(&["rm", "-f", n], "remove a recovery container");
        }
    }
    if let Some(n) = state["network"].as_str() {
        let _ = Docker.output(&["network", "rm", n], "remove the recovery network");
    }
    for v in state["volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let _ = Docker.output(&["volume", "rm", "-f", v], "remove a recovery volume");
    }
}

/// Owner acceptance. `digest` must equal the digest `prepare` printed. Marks the plan in the
/// copy and only then starts the cloned app. Safe to run again after a stop part-way.
pub fn accept(
    receipt_path: &Path,
    instance: &Path,
    install: &Path,
    digest: &str,
) -> Result<Value, String> {
    require_frozen(instance)?;
    let _locks = rollback::stop_and_lock(instance, install)?;
    let work = instance.join(RECONCILE_FILE);
    let mut state = rollback::read_json(&work)
        .map_err(|_| refuse("accept_not_prepared", "Prepare the recovery copy first."))?;
    let stage = state["stage"].as_str().unwrap_or("").to_owned();
    if !matches!(stage.as_str(), "prepared" | "marked") {
        return Err(refuse(
            "accept_wrong_stage",
            "This recovery copy cannot be accepted now.",
        ));
    }
    let recomputed = plan_digest(&json!({"plan":state["plan"],"report":state["report"]}));
    if digest != recomputed || state["digest"] != json!(recomputed) {
        return Err(refuse(
            "accept_digest_mismatch",
            "The accepted digest is not the one prepared.",
        ));
    }
    let mut receipt = rollback::read_json(receipt_path)?;
    docker::check_fence(&receipt)?;
    let database = state["database"].as_str().ok_or("database")?.to_owned();
    let copy_db = state["containers"]["database"]
        .as_str()
        .ok_or("database container")?
        .to_owned();
    if stage == "prepared" {
        Docker.output(&["start", &copy_db], "start the recovery database")?;
        wait_ready(&copy_db, &database)?;
        let plan = &state["plan"];
        let list = |k: &str| -> Vec<String> {
            plan[k]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        };
        let (complete, hold, pause) = (list("complete"), list("hold"), list("pause"));
        let mut sql = String::from("BEGIN;\n");
        if !complete.is_empty() {
            sql += &format!("UPDATE pgboss.job SET state='completed', completed_on=now() WHERE id IN ({}) AND state IN ('created','retry','active');\n", uuid_list(&complete));
        }
        if !hold.is_empty() {
            sql += &format!("UPDATE pgboss.job SET state='created', start_after='{HOLD_START}', keep_until='{HOLD_KEEP}' WHERE id IN ({}) AND state IN ('created','retry','active');\n", uuid_list(&hold));
        }
        if !pause.is_empty() {
            sql += &format!("UPDATE app.connector_accounts SET status='error' WHERE id IN ({}) AND status='active';\n", uuid_list(&pause));
        }
        sql += "COMMIT;\n";
        psql(&copy_db, &database, &sql)?;
        // Read back before anything starts.
        let wrong = psql(&copy_db, &database, &format!(
            "SELECT (SELECT count(*) FROM pgboss.job WHERE id IN ({c}) AND state <> 'completed') \
             + (SELECT count(*) FROM pgboss.job WHERE id IN ({h}) AND (state <> 'created' OR start_after < now() + interval '100 years')) \
             + (SELECT count(*) FROM app.connector_accounts WHERE id IN ({p}) AND status <> 'error')",
            c = if complete.is_empty() { "NULL".into() } else { uuid_list(&complete) },
            h = if hold.is_empty() { "NULL".into() } else { uuid_list(&hold) },
            p = if pause.is_empty() { "NULL".into() } else { uuid_list(&pause) },
        ))?;
        if wrong != "0" {
            return Err(refuse(
                "accept_mark_failed",
                "The recovery copy does not show the marks.",
            ));
        }
        state["stage"] = json!("marked");
        rollback::write_json(&work, &state)?;
    }
    // Start order: database, then restart policies, then app and worker.
    Docker.output(&["start", &copy_db], "start the recovery database")?;
    for c in receipt["containers"].as_array().into_iter().flatten() {
        let policy = &c["restartBefore"];
        let n = policy["Name"].as_str().unwrap_or("no");
        let spec = match (n, policy["MaximumRetryCount"].as_u64()) {
            ("on-failure", Some(k)) if k > 0 => format!("on-failure:{k}"),
            (n, _) => n.to_owned(),
        };
        let (db_id, app_id, _) = names(&receipt)?;
        let key = if id_of(c) == db_id {
            "database"
        } else if id_of(c) == app_id {
            "app"
        } else {
            "worker"
        };
        let clone = state["containers"][key].as_str().ok_or("clone")?.to_owned();
        Docker.output(
            &["update", &format!("--restart={spec}"), &clone],
            "set a recovery restart policy",
        )?;
    }
    for key in ["app", "worker"] {
        let clone = state["containers"][key].as_str().ok_or("clone")?;
        Docker.output(&["start", clone], "start a recovery app container")?;
    }
    state["stage"] = json!("recovered");
    rollback::write_json(&work, &state)?;
    receipt["stage"] = json!("recovered");
    docker::receipt_write(receipt_path, &receipt, false)?;
    Ok(json!({"recovered":true,"report":state["report"],"originalUntouched":true}))
}
