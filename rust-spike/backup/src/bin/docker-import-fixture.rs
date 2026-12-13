//! Generated-data CI driver for the production import backend. Never use with user archives.
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use bundled_db::cluster::{self, Bundle, Listen};
use bundled_db::layout::Layout;
use bundled_db::{secrets, APP_DATABASE, SUPERUSER};
use keystore::custody::{self, OsKeyStore};
use moss_backup::archive::{self, ArchiveReader, ArchiveWriter};
use moss_backup::import::{self, Error, PathColumn, Placement, Plan};
use portability::secrets::{resolve_keyring, seal_family_setting, Env, JsonSecretCipher};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn expect(condition: bool, message: &str) -> Result<(), String> {
    if !condition {
        return Err(message.into());
    }
    println!("ok: {message}");
    Ok(())
}
fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
fn seed() -> Result<(), String> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .read_to_end(&mut bytes)
        .map_err(|_| "seed input")?;
    let env: Env = serde_json::from_slice(&bytes).map_err(|_| "seed environment")?;
    let ring = resolve_keyring(
        "JARVIS_AI_SECRET_KEY",
        "JARVIS_AI_SECRET_KEY_ID",
        "JARVIS_AI_SECRET_KEYS",
        "",
        &env,
    )?;
    let master = JsonSecretCipher::new(ring.clone(), "fixture");
    let mut old = ring.clone();
    old.current_key_id = "retired-a".into();
    let old = JsonSecretCipher::new(old, "fixture retired");
    let token = json!({"token":hex::encode(rand::random::<[u8;32]>())});
    let current = master.encrypt_json(token.as_object().unwrap());
    let mut legacy = old.encrypt_json(token.as_object().unwrap());
    legacy.as_object_mut().unwrap().remove("keyId");
    let family = seal_family_setting("fixture-family", &rand::random(), &[], &master);
    let nested = JsonSecretCipher::new(
        portability::secrets::family_keyring_from_setting(&family, &master).unwrap(),
        "nested",
    )
    .encrypt_json(token.as_object().unwrap());
    // stdout is a private pipe to psql, never forwarded to CI diagnostics.
    println!("CREATE SCHEMA import_proof; CREATE TABLE import_proof.credentials(id text PRIMARY KEY, value jsonb);\n\
        CREATE TABLE import_proof.paths(location text); CREATE TABLE import_proof.worker_canary(starts integer, requests integer);\n\
        INSERT INTO import_proof.worker_canary VALUES (0,0);\n\
        INSERT INTO import_proof.credentials VALUES ('current',{}::jsonb),('legacy',{}::jsonb),('family',{}::jsonb),('nested',{}::jsonb);\n\
        INSERT INTO import_proof.paths VALUES ('/data/vaults/14da8cd7-d1ef-4d4a-a7a0-595ace14f001/attachment.bin');\n\
        INSERT INTO app.users(id,email) VALUES ('24da8cd7-d1ef-4d4a-a7a0-595ace14f001','second-fixture@example.invalid');\n\
        INSERT INTO app.rls_probe_items(id,owner_user_id,body) VALUES ('24da8cd7-d1ef-4d4a-a7a0-595ace14f002','24da8cd7-d1ef-4d4a-a7a0-595ace14f001',{});\n\
        INSERT INTO app.better_auth_sessions(expires_at,token,user_id) VALUES \
          (now()+interval '1 day','fixture-cookie-1','14da8cd7-d1ef-4d4a-a7a0-595ace14f001'),\
          (now()+interval '1 day','fixture-cookie-2','24da8cd7-d1ef-4d4a-a7a0-595ace14f001');\n\
        INSERT INTO app.auth_sessions(id,user_id,expires_at) VALUES \
          ('34da8cd7-d1ef-4d4a-a7a0-595ace14f001','14da8cd7-d1ef-4d4a-a7a0-595ace14f001',now()+interval '1 day'),\
          ('34da8cd7-d1ef-4d4a-a7a0-595ace14f002','24da8cd7-d1ef-4d4a-a7a0-595ace14f001',now()+interval '1 day');",
        q(&current.to_string()),q(&legacy.to_string()),q(&family.to_string()),q(&nested.to_string()),q(token["token"].as_str().unwrap()));
    Ok(())
}

fn words(source: &Path) -> Result<Vec<String>, String> {
    Ok(keystore::recovery::split_pasted(
        &fs::read_to_string(source.join("words")).map_err(|_| "test words")?,
    ))
}
fn plan(source: &Path, scratch: &Path, repo: &Path) -> Result<Plan, String> {
    let _ = source;
    let mut max = 0;
    // Legacy built-ins share app.schema_migrations with core. Some historical IDs have
    // suffixes (0229a); the migration engine checks their exact IDs and hashes separately.
    for folder in bundled_db::migrate::FOLDERS {
        for file in portability::migrations::load_migration_files(&repo.join(folder))? {
            if let Ok(version) = file.version.parse::<i64>() {
                max = max.max(version);
            }
        }
    }
    // The Python caller measures real free bytes immediately before this process starts.
    let capacity = std::env::var("PHASE7_IMPORT_FREE_BYTES")
        .map_err(|_| "capacity missing")?
        .parse()
        .map_err(|_| "capacity invalid")?;
    let _ = scratch;
    Ok(Plan {
        capacity_bytes: capacity,
        max_schema_version: max,
        available_modules: vec![],
        placements: vec![Placement {
            archive_root: "vault".into(),
            destination: "vault/private".into(),
        }],
        renames: BTreeMap::new(),
        path_columns: vec![PathColumn {
            schema: "import_proof".into(),
            table: "paths".into(),
            column: "location".into(),
            json_path: vec![],
            json_string: false,
            only_where: None,
        }],
        shared_os_user: true,
        default_missing: false,
    })
}

fn mutate(source: &Path, output: &Path, mode: &str) -> Result<(), String> {
    let words = words(source)?;
    let recovery = keystore::recovery::parse_words(&words).map_err(|_| "words")?;
    let input = fs::File::open(source.join("move.mossbak")).map_err(|_| "archive")?;
    let mut input = std::io::BufReader::new(input);
    let header = archive::read_header(&mut input)?;
    let master =
        custody::master_from_recovery(header.key_bundle(), &recovery).map_err(|_| "master")?;
    let mut payload: Value = serde_json::from_slice(
        &custody::unwrap_with_master(header.key_bundle(), &master).map_err(|_| "bundle")?,
    )
    .map_err(|_| "bundle json")?;
    if mode == "credentials" {
        let wrong = hex::encode(rand::random::<[u8; 32]>());
        for c in payload["containers"].as_array_mut().ok_or("containers")? {
            for value in c["environment"].as_array_mut().ok_or("environment")? {
                if value
                    .as_str()
                    .is_some_and(|v| v.starts_with("JARVIS_AI_SECRET_KEY="))
                {
                    *value = json!(format!("JARVIS_AI_SECRET_KEY={wrong}"));
                }
            }
        }
    }
    let bundle = custody::wrap_bundle(&master, &recovery, payload.to_string().as_bytes());
    let key = archive::open_data_key(&header, &master)?;
    let mut reader = ArchiveReader::new(input, &header, &key);
    let mut writer = ArchiveWriter::new(
        moss_backup::create_private_file(output).map_err(|_| "mutation file")?,
        &header.backup_id,
        0,
        &master,
        &bundle,
    )
    .map_err(|_| "mutation writer")?;
    loop {
        let (kind, name) = reader.next_entry().map_err(|_| "mutation entry")?;
        if kind == archive::ENTRY_END {
            break;
        }
        if kind == archive::ENTRY_MANIFEST {
            let mut text = Vec::new();
            reader
                .content()
                .read_to_end(&mut text)
                .map_err(|_| "manifest")?;
            let mut manifest: Value = serde_json::from_slice(&text).map_err(|_| "manifest json")?;
            if mode == "collision" {
                let original = manifest["files"]
                    .as_array()
                    .ok_or("files")?
                    .iter()
                    .find_map(|f| f["path"].as_str().filter(|p| p.ends_with("attachment.bin")))
                    .ok_or("fixture attachment")?;
                let name = original.replace("attachment.bin", "Attachment.bin");
                let content = rand::random::<[u8; 32]>();
                writer
                    .begin_entry(archive::ENTRY_FILE, &name)
                    .map_err(|_| "new entry")?;
                writer
                    .segment(&content)
                    .and_then(|_| writer.end_entry())
                    .map_err(|_| "new file")?;
                manifest["files"].as_array_mut().unwrap().push(json!({"path":name,"size":content.len(),"sha256":hex::encode(Sha256::digest(content))}));
            }
            if mode == "newer" {
                manifest["schemaVersion"] = json!("999999999");
            }
            if mode == "rows" {
                let first = manifest["catalog"]["rowDigests"]
                    .as_object_mut()
                    .ok_or("row inventory")?
                    .values_mut()
                    .next()
                    .ok_or("row inventory empty")?;
                first["sha256"] = json!("0".repeat(64));
            }
            writer
                .begin_entry(kind, &name)
                .and_then(|_| writer.segment(manifest.to_string().as_bytes()))
                .and_then(|_| writer.end_entry())
                .map_err(|_| "new manifest")?;
        } else {
            writer
                .begin_entry(kind, &name)
                .map_err(|_| "mutation entry")?;
            std::io::copy(&mut reader.content(), &mut writer.content())
                .map_err(|_| "mutation copy")?;
            writer.end_entry().map_err(|_| "mutation end")?;
        }
    }
    writer
        .write_all(&[archive::ENTRY_END])
        .map_err(|_| "mutation end")?;
    writer
        .finish()
        .map_err(|_| "mutation finish")?
        .sync_all()
        .map_err(|_| "mutation sync")?;
    Ok(())
}

struct StoreCleanup {
    store: Box<dyn OsKeyStore + Send>,
    service: String,
}
impl Drop for StoreCleanup {
    fn drop(&mut self) {
        let _ = self.store.delete_master(&self.service);
    }
}

fn private_store() -> Box<dyn OsKeyStore + Send> {
    keystore::platform::platform_store()
}
fn connect(destination: &Path) -> Result<postgres::Client, String> {
    let layout = Layout::open(&destination.join("database")).map_err(|_| "layout")?;
    let state = cluster::read_state(&layout).map_err(|_| "worker database state")?;
    let endpoint =
        cluster::Endpoint::from_json(&state["endpoint"], &layout.run).ok_or("endpoint")?;
    let password = secrets::existing(&layout, SUPERUSER).map_err(|_| "worker credential")?;
    endpoint
        .connect(SUPERUSER, &password, APP_DATABASE)
        .map_err(|_| "worker connection".into())
}

fn worker(destination: &Path) -> Result<(), String> {
    let _fence = portability::update_fence::consumer(destination).map_err(|_| "worker fenced")?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(destination.join("fixture-worker.lock"))
        .map_err(|_| "worker lock")?;
    if !portability::file_lock::try_exclusive(&lock).map_err(|_| "worker lock")? {
        return Err("second worker cohort refused".into());
    }
    connect(destination)?
        .batch_execute("UPDATE import_proof.worker_canary SET starts=starts+1")
        .map_err(|_| "worker canary")?;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(destination.join("fixture-worker-starts"))
        .map_err(|_| "worker receipt")?;
    file.write_all(b"worker-set\n")
        .and_then(|_| file.sync_all())
        .map_err(|_| "worker receipt")?;
    let until = Instant::now() + Duration::from_secs(120);
    while !destination.join("fixture-worker-stop").exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(file);
    drop(lock);
    drop(_fence);
    fs::write(destination.join("fixture-worker-stopped"), b"stopped")
        .map_err(|_| "worker stopped")?;
    Ok(())
}

fn approve(destination: &Path) -> Result<(), String> {
    let value = import::reconciliation(destination).map_err(|e| e.to_string())?;
    let digest = value["approvalDigest"].as_str().ok_or("approval digest")?;
    import::activate(
        destination,
        digest,
        true,
        |receipt| {
            if std::env::var_os("PHASE7_IMPORT_LIVE_SOURCE").is_some() {
                moss_backup::docker::check_fence(receipt)
            } else {
                // Native platform proof exercises the source-verification port; live Docker
                // state is separately exercised on Linux, never claimed from this snapshot.
                if receipt["stage"] == "fenced"
                    && receipt["containers"]
                        .as_array()
                        .is_some_and(|c| c.len() >= 2)
                {
                    Ok(())
                } else {
                    Err("fixture source fence".into())
                }
            }
        },
        |_| {
            eprintln!("approval reached worker startup");
            // Count adapter invocations independently of the worker's supervisor lock.
            connect(destination)?
                .execute(
                    "UPDATE import_proof.worker_canary SET requests=requests+1",
                    &[],
                )
                .map_err(|_| "startup request count")?;
            let mut child = Command::new(std::env::current_exe().map_err(|_| "worker executable")?)
                .arg("worker")
                .arg(destination)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|_| "worker spawn")?;
            let until = Instant::now() + Duration::from_secs(30);
            while !destination.join("fixture-worker-starts").is_file() {
                if child.try_wait().map_err(|_| "worker wait")?.is_some() || Instant::now() > until
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    eprintln!("worker did not acknowledge readiness");
                    return Err("worker readiness".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(())
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Starts the imported install's database alone and prints the folder settings and the
/// shared-account notices as JSON, so the screen proof can read what the owner's choices became.
fn settings(destination: &Path, pg: &Path) -> Result<(), String> {
    let bundle = Bundle::new(pg)?;
    let layout = Layout::create(&destination.join("database")).map_err(|_| "destination layout")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let read: Result<serde_json::Value, String> = (|| {
        let mut db = connect(destination)?;
        let preferences = db
            .query(
                "SELECT owner_user_id::text, key, value_json::text FROM app.preferences ORDER BY 1,2",
                &[],
            )
            .map_err(|_| "preferences read")?
            .iter()
            .map(|r| json!({"owner": r.get::<_, String>(0), "key": r.get::<_, String>(1), "value": r.get::<_, String>(2)}))
            .collect::<Vec<_>>();
        let notices = db
            .query(
                "SELECT recipient_user_id::text, title, body FROM app.notifications WHERE event_key='moss.shared-install' ORDER BY 1",
                &[],
            )
            .map_err(|_| "notices read")?
            .iter()
            .map(|r| json!({"recipient": r.get::<_, String>(0), "title": r.get::<_, String>(1), "body": r.get::<_, String>(2)}))
            .collect::<Vec<_>>();
        Ok(json!({"preferences": preferences, "notices": notices}))
    })();
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    let value = read?;
    stopped?;
    println!("{value}");
    Ok(())
}

/// `import SOURCE DEST PG REPO`: a real import that stops at "awaiting approval" and keeps the
/// key store entry, so a later `activate-service` can start the instance. Prints the digest.
fn import_only(source: &Path, destination: &Path, pg: &Path, repo: &Path) -> Result<(), String> {
    let bundle = Bundle::new(pg)?;
    let plan = plan(source, destination, repo)?;
    let words = words(source)?;
    let archive = source.join("move.mossbak");
    let mut store = private_store();
    expect(
        store.probe().is_ok(),
        "native key store is available before import",
    )?;
    let facts =
        import::preflight(&archive, &words, destination, &plan).map_err(|e| e.to_string())?;
    let imported = import::stage(
        &archive,
        &words,
        import::StageTarget {
            destination,
            bundle: &bundle,
            repo,
        },
        &plan,
        &facts,
        store.as_mut(),
        |_, _| Ok(()),
    )
    .map_err(|e| e.to_string())?;
    println!("{}", json!({"approvalDigest": imported["approvalDigest"]}));
    Ok(())
}

/// `activate-service DEST INSTALL`: approve the report, check the live source fence, then start
/// the instance through the installed launcher's service (a real systemd unit on Linux).
fn activate_service(destination: &Path, install: &Path) -> Result<(), String> {
    let value = import::reconciliation(destination).map_err(|e| e.to_string())?;
    let digest = value["approvalDigest"]
        .as_str()
        .ok_or("approval digest")?
        .to_owned();
    import::activate(
        destination,
        &digest,
        true,
        moss_backup::docker::check_fence,
        |_| {
            let status = Command::new(install.join("moss-launcher"))
                .arg("service-start")
                .arg(destination)
                .stdin(Stdio::null())
                .status()
                .map_err(|_| "launcher")?;
            if status.success() {
                Ok(())
            } else {
                Err("service start".into())
            }
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// `rust-write DEST`: one accepted write on the Rust side, for the rollback negative case.
fn rust_write(destination: &Path, pg: &Path, mode: &str) -> Result<(), String> {
    let bundle = Bundle::new(pg)?;
    let layout = Layout::open(&destination.join("database")).map_err(|_| "destination layout")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let wrote = connect(destination).and_then(|mut db| {
        let half_freeze =
            format!("ALTER DATABASE {APP_DATABASE} SET default_transaction_read_only = on");
        let sql = if mode == "late" {
            "INSERT INTO rw_notes.items VALUES ('late-1','z')"
        } else if mode == "drop" {
            "DROP TABLE import_proof.paths"
        } else if mode == "half-freeze" {
            &half_freeze
        } else {
            "UPDATE import_proof.worker_canary SET requests=requests+1; \
             CREATE SCHEMA rw_notes; CREATE TABLE rw_notes.items(id text PRIMARY KEY, body text); \
             INSERT INTO rw_notes.items VALUES ('note-1','a'),('note-2','b'); \
             CREATE SCHEMA rw_tasks; CREATE TABLE rw_tasks.items(id text PRIMARY KEY, body text); \
             INSERT INTO rw_tasks.items VALUES ('task-1','c'); \
             CREATE SCHEMA rw_goals; CREATE TABLE rw_goals.items(id text PRIMARY KEY, body text); \
             INSERT INTO rw_goals.items VALUES ('goal-1','d'),('goal-2','e'),('goal-3','f')"
        };
        db.batch_execute(sql).map_err(|_| "write".to_owned())
    });
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    wrote?;
    stopped?;
    Ok(())
}

/// `rust-plant DEST PG ENVELOPE SEND UNSURE USER`: what Rust did after activation. It finished the
/// send job, is part-way through the other one, and rotated one user's connector secret.
fn rust_plant(args: &[String]) -> Result<(), String> {
    let (destination, pg) = (Path::new(&args[0]), Path::new(&args[1]));
    let envelope = fs::read_to_string(&args[2]).map_err(|_| "envelope file")?;
    let (send, unsure, user) = (args[3].as_str(), args[4].as_str(), args[5].as_str());
    let bundle = Bundle::new(pg)?;
    let layout = Layout::open(&destination.join("database")).map_err(|_| "destination layout")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let wrote = connect(destination).and_then(|mut db| {
        db.batch_execute(
            "CREATE SCHEMA IF NOT EXISTS moss_queue; \
             CREATE TABLE IF NOT EXISTS moss_queue.jobs (id uuid PRIMARY KEY, actor_user_id uuid NOT NULL, queue text NOT NULL, \
              idempotency_key uuid NOT NULL, payload jsonb NOT NULL, state text NOT NULL DEFAULT 'pending', run_at timestamptz NOT NULL, \
              attempts integer NOT NULL DEFAULT 0, retry_limit integer NOT NULL, retry_delay_seconds integer NOT NULL, \
              retry_backoff boolean NOT NULL, lease_seconds integer NOT NULL, lease_until timestamptz, lease_token uuid, failure_code text, \
              UNIQUE (actor_user_id, queue, idempotency_key))",
        )
        .map_err(|_| "queue table")?;
        for (job, state) in [(send, "completed"), (unsure, "running")] {
            let n = db
                .execute(
                    "INSERT INTO moss_queue.jobs(id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts, \
                     retry_limit, retry_delay_seconds, retry_backoff, lease_seconds) \
                     SELECT gen_random_uuid(), actor_user_id, 'sync', source_job_id, '{}'::jsonb, $2::text, now(), 1, 3, 30, false, 60 \
                     FROM moss_import.pending_jobs WHERE source_job_id = $1::text::uuid AND actor_user_id IS NOT NULL",
                    &[&job, &state],
                )
                .map_err(|_| "queue row")?;
            if n != 1 {
                return Err(format!("the import recorded no job {job}"));
            }
        }
        let n = db
            .execute(
                "UPDATE app.connector_accounts SET encrypted_secret = $1::text::jsonb WHERE owner_user_id = $2::text::uuid",
                &[&envelope.trim(), &user],
            )
            .map_err(|_| "rotate secret")?;
        if n != 1 {
            return Err("no connector account to rotate".into());
        }
        Ok(())
    });
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    wrote?;
    stopped?;
    Ok(())
}

/// `query DEST POSTGRES < SQL`: print the one text value a read-only statement returns from the
/// moved database. A stopped cluster is started for the read and stopped again. Failures name only
/// the SQLSTATE, never a value.
fn query(destination: &Path, pg: &Path) -> Result<(), String> {
    let mut sql = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut sql).map_err(|_| "read query")?;
    let run = |db: &mut postgres::Client| -> Result<String, String> {
        let code = |e: postgres::Error| {
            e.code().map_or("query failed".to_owned(), |c| {
                format!("query failed: {}", c.code())
            })
        };
        db.batch_execute("SET TimeZone = 'UTC'; SET extra_float_digits = 3; SET default_transaction_read_only = on")
            .map_err(code)?;
        let mut tx = db.transaction().map_err(code)?;
        let value = tx
            .query_one(sql.as_str(), &[])
            .map_err(code)?
            .get::<_, String>(0);
        tx.rollback().map_err(code)?;
        Ok(value)
    };
    if let Ok(mut db) = connect(destination) {
        println!("{}", run(&mut db)?);
        return Ok(());
    }
    let bundle = Bundle::new(pg)?;
    let layout = Layout::open(&destination.join("database")).map_err(|_| "destination layout")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let value = connect(destination).and_then(|mut db| run(&mut db));
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    let value = value?;
    stopped?;
    println!("{value}");
    Ok(())
}

/// `ledger DEST PG`: starts the Rust database alone and prints both migration ledgers as JSON,
/// so the old TypeScript runner can be tried against the real rows Rust left behind.
fn ledger(destination: &Path, pg: &Path) -> Result<(), String> {
    let bundle = Bundle::new(pg)?;
    let layout = Layout::open(&destination.join("database")).map_err(|_| "destination layout")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let read = connect(destination).and_then(|mut db| {
        let one = |db: &mut postgres::Client, sql: &str| -> Result<String, String> {
            Ok(db.query_one(sql, &[]).map_err(|_| "ledger read")?.get::<_, String>(0))
        };
        Ok(json!({
            "core": serde_json::from_str::<serde_json::Value>(&one(&mut db, "SELECT coalesce(jsonb_agg(t ORDER BY t.version),'[]')::text FROM app.schema_migrations t")?).map_err(|_| "ledger")?,
            "module": serde_json::from_str::<serde_json::Value>(&one(&mut db, "SELECT coalesce(jsonb_agg(t ORDER BY t.module_id,t.version),'[]')::text FROM app.module_schema_migrations t")?).map_err(|_| "ledger")?,
        }))
    });
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    let value = read?;
    stopped?;
    println!("{value}");
    Ok(())
}

fn prove(source: &Path, scratch: &Path, pg: &Path, repo: &Path) -> Result<(), String> {
    moss_backup::create_private_dir(scratch).map_err(|_| "scratch")?;
    let bundle = Bundle::new(pg)?;
    let plan = plan(source, scratch, repo)?;
    let words = words(source)?;
    let archive = source.join("move.mossbak");
    let destination = scratch.join(format!(
        "imported-{}",
        hex::encode(rand::random::<[u8; 8]>())
    ));
    let service =
        keystore::platform::service_name(destination.file_name().unwrap().to_str().unwrap());
    let mut cleanup = StoreCleanup {
        store: private_store(),
        service: service.clone(),
    };
    expect(
        cleanup.store.probe().is_ok(),
        "native key store is available before import",
    )?;
    let facts =
        import::preflight(&archive, &words, &destination, &plan).map_err(|e| e.to_string())?;
    expect(
        facts.report["accounts"] == 2
            && facts.report["modulesNotPorted"]
                .as_array()
                .is_some_and(|m| !m.is_empty()),
        "preflight reports every account and unported modules",
    )?;
    expect(
        facts.report["unportableCredentials"]
            .as_array()
            .is_some_and(|c| !c.is_empty()),
        "preflight reports unportable credentials",
    )?;
    let occupied = scratch.join("occupied");
    fs::create_dir(&occupied).map_err(|_| "occupied")?;
    fs::write(occupied.join("keep"), b"original").map_err(|_| "keep")?;
    expect(
        matches!(
            import::preflight(&archive, &words, &occupied, &plan),
            Err(Error::Destination)
        ) && fs::read(occupied.join("keep")).unwrap() == b"original",
        "nonempty destination is refused without overwrite",
    )?;
    let wrong = keystore::recovery::RecoveryKey::generate()
        .words()
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    expect(
        matches!(
            import::preflight(&archive, &wrong, &destination, &plan),
            Err(Error::WrongKey)
        ) && !destination.exists(),
        "wrong key leaves no partial destination",
    )?;
    let damaged = scratch.join("damaged.mossbak");
    let mut data = fs::read(&archive).map_err(|_| "archive bytes")?;
    let last = data.len() - 1;
    data[last] ^= 1;
    fs::write(&damaged, data).map_err(|_| "damage")?;
    expect(
        matches!(
            import::preflight(&damaged, &words, &destination, &plan),
            Err(Error::Damaged)
        ) && !destination.exists(),
        "damaged archive is refused before any staging writes",
    )?;
    for mode in ["collision", "newer", "credentials", "rows"] {
        let path = scratch.join(format!("{mode}.mossbak"));
        mutate(source, &path, mode)?;
        let check = import::preflight(&path, &words, &destination, &plan);
        if mode == "newer" {
            expect(
                matches!(check, Err(Error::Unsupported)),
                "newer source schema is refused",
            )?;
            continue;
        }
        let check = check.map_err(|e| e.to_string())?;
        if mode == "collision" {
            expect(
                !check.report["filenameCollisions"]
                    .as_array()
                    .unwrap()
                    .is_empty(),
                "case-only filenames are reported before extraction",
            )?;
            expect(
                matches!(
                    import::stage(
                        &path,
                        &words,
                        import::StageTarget {
                            destination: &destination,
                            bundle: &bundle,
                            repo
                        },
                        &plan,
                        &check,
                        cleanup.store.as_mut(),
                        |_, _| Ok(())
                    ),
                    Err(Error::Placement)
                ),
                "case-only collision cannot overwrite either original",
            )?;
        } else {
            let result = import::stage(
                &path,
                &words,
                import::StageTarget {
                    destination: &destination,
                    bundle: &bundle,
                    repo,
                },
                &plan,
                &check,
                cleanup.store.as_mut(),
                |_, _| Ok(()),
            );
            let expected = if mode == "rows" {
                Error::Reconciliation
            } else {
                Error::Credentials
            };
            if let Err(error) = &result {
                if error != &expected {
                    // Only enum/static checkpoint names: never print a database error or row.
                    eprintln!("unexpected {mode} import refusal: {error:?}");
                }
            }
            expect(
                matches!(result, Err(error) if error == expected),
                if mode == "rows" {
                    "source row hashes must match before publication"
                } else {
                    "every credential envelope must authenticate before publication"
                },
            )?;
        }
        expect(
            !destination.exists()
                && fs::read_dir(scratch)
                    .map_err(|_| "scratch entries")?
                    .all(|e| {
                        !e.unwrap()
                            .file_name()
                            .to_string_lossy()
                            .starts_with(".import-")
                    }),
            "failed import removes its partial staging root",
        )?;
    }
    let imported = import::stage(
        &archive,
        &words,
        import::StageTarget {
            destination: &destination,
            bundle: &bundle,
            repo,
        },
        &plan,
        &facts,
        cleanup.store.as_mut(),
        |_, _| Ok(()),
    )
    .map_err(|e| e.to_string())?;
    let outcome: Result<(), String> = (|| {
        let master = cleanup
            .store
            .load_master(&service)
            .map_err(|_| "fixture master")?;
        let wrapped = custody::read_bundle(&destination).map_err(|_| "fixture bundle")?;
        let payload: Value = serde_json::from_slice(
            &custody::unwrap_with_master(&wrapped, &master).map_err(|_| "fixture payload")?,
        )
        .map_err(|_| "fixture payload")?;
        let mut needles = vec![master.bytes().to_vec()];
        for value in payload["database_secrets"]
            .as_object()
            .ok_or("fixture secrets")?
            .values()
        {
            if let Some(text) = value.as_str().filter(|s| s.len() >= 32) {
                needles.push(text.as_bytes().to_vec());
            }
        }
        expect(
            custody::find_plaintext(&destination, &needles).is_empty(),
            "imported root contains no plaintext master or active credential value",
        )?;
        let digest = imported["approvalDigest"].as_str().ok_or("digest")?;
        let attachment =
            destination.join("vault/private/14da8cd7-d1ef-4d4a-a7a0-595ace14f001/attachment.bin");
        let original = fs::read(&attachment).map_err(|_| "attachment bytes")?;
        fs::write(&attachment, b"changed after reconciliation")
            .map_err(|_| "attachment mutation")?;
        let tampered_start = destination.join("tampered-start");
        let tampered = import::activate(
            &destination,
            digest,
            true,
            |_| Ok(()),
            |_| fs::write(&tampered_start, b"started").map_err(|_| "write".into()),
        );
        fs::write(&attachment, original).map_err(|_| "restore attachment bytes")?;
        expect(
            matches!(tampered, Err(Error::Reconciliation)) && !tampered_start.exists(),
            "file hashes are rechecked before worker activation",
        )?;
        let unauthorized = destination.join("unauthorized-start");
        let refused = import::activate(
            &destination,
            digest,
            false,
            |_| Ok(()),
            |_| fs::write(&unauthorized, b"unauthorized").map_err(|_| "write".into()),
        );
        expect(
            refused.is_err() && !unauthorized.exists(),
            "owner approval is required before the worker start port is called",
        )?;
        let verified = &imported["reconciliation"]["verified"];
        expect(
            verified["credentialsOpened"]
                .as_u64()
                .is_some_and(|n| n >= 4),
            "current, retired, legacy and nested family credentials authenticate",
        )?;
        expect(
            verified["pathMappings"]["replacements"]
                .as_u64()
                .is_some_and(|n| n >= 1),
            "classified database paths are remapped to this install",
        )?;
        expect(
            !destination.join("fixture-worker-starts").exists()
                && portability::update_fence::consumer(&destination).is_err(),
            "leaving without approval starts no worker and refuses direct consumers",
        )?;
        // Publication changes the socket-directory hash for long roots. Recreate the
        // final layout as the supervisor does, rather than assuming staging's run path.
        let layout =
            Layout::create(&destination.join("database")).map_err(|_| "destination layout")?;
        let _lock = cluster::lock(&layout)?;
        let listen = if cfg!(unix) {
            Listen::SocketOnly
        } else {
            Listen::Loopback(None)
        };
        let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
        let checks: Result<(), String> = (|| {
            let mut db = connect(&destination)?;
            let locale: String = db
                .query_one(
                    "SELECT datlocprovider::text FROM pg_database WHERE datname=current_database()",
                    &[],
                )
                .map_err(|_| "native database locale")?
                .get(0);
            expect(
                locale == "i",
                "Docker data restores into the native ICU database template",
            )?;
            let accounts: i64 = db
                .query_one("SELECT count(*) FROM app.users", &[])
                .map_err(|_| "account read")?
                .get(0);
            expect(
                accounts == 2,
                "planted accounts survive the real database restore",
            )?;
            let sessions: i64 = db
                .query_one(
                    "SELECT (SELECT count(*) FROM app.better_auth_sessions) + (SELECT count(*) FROM app.auth_sessions)",
                    &[],
                )
                .map_err(|_| "session read")?
                .get(0);
            expect(
                sessions == 0 && imported["reconciliation"]["verified"]["endedSessions"] == 4,
                "every session carried from the old install ends at the move",
            )?;
            for id in [
                "14da8cd7-d1ef-4d4a-a7a0-595ace14f001",
                "24da8cd7-d1ef-4d4a-a7a0-595ace14f001",
            ] {
                let password = secrets::existing(&layout, "jarvis_app_runtime")?;
                let mut actor =
                    running
                        .endpoint
                        .connect("jarvis_app_runtime", &password, APP_DATABASE)?;
                let mut tx = actor.transaction().map_err(|_| "account transaction")?;
                tx.query_one("SELECT set_config('app.actor_user_id',$1,true)", &[&id])
                    .map_err(|_| "actor context")?;
                let rows: i64 = tx
                    .query_one("SELECT count(*) FROM app.rls_probe_items", &[])
                    .map_err(|_| "owner visible item")?
                    .get(0);
                expect(
                    rows == 1,
                    "each imported account reads its own planted item through its runtime role",
                )?;
                let path = destination.join(format!("vault/private/{id}/attachment.bin"));
                expect(
                    path.is_file(),
                    "each account's attachment is present at its remapped path",
                )?;
            }
            let path: String = db
                .query_one("SELECT location FROM import_proof.paths", &[])
                .map_err(|_| "path read")?
                .get(0);
            expect(
                Path::new(&path).is_file(),
                "remapped database file reference opens the verified bytes",
            )?;
            let row = db
                .query_one(
                    "SELECT starts,requests FROM import_proof.worker_canary",
                    &[],
                )
                .map_err(|_| "worker count")?;
            expect(
                row.get::<_, i32>(0) == 0 && row.get::<_, i32>(1) == 0,
                "offline import made no worker side effect",
            )?;
            let executable = std::env::current_exe().map_err(|_| "executable")?;
            let direct = Command::new(&executable)
                .arg("worker")
                .arg(&destination)
                .output()
                .map_err(|_| "direct worker")?;
            expect(
                !direct.status.success(),
                "a real worker process refuses the unapproved destination",
            )?;
            let mut attempts = Vec::new();
            for _ in 0..2 {
                attempts.push(
                    Command::new(&executable)
                        .arg("approve")
                        .arg(&destination)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::inherit())
                        .spawn()
                        .map_err(|_| "approval child")?,
                );
            }
            for mut child in attempts {
                expect(
                    child.wait().map_err(|_| "approval wait")?.success(),
                    "concurrent approval returns without a duplicate cohort",
                )?;
            }
            let row = db
                .query_one(
                    "SELECT starts,requests FROM import_proof.worker_canary",
                    &[],
                )
                .map_err(|_| "worker count")?;
            expect(
                row.get::<_, i32>(1) == 1,
                "approval calls startup exactly once across concurrent processes",
            )?;
            let count: i32 = row.get(0);
            expect(
                count == 1
                    && fs::read_to_string(destination.join("fixture-worker-starts"))
                        .unwrap()
                        .lines()
                        .count()
                        == 1,
                "approval starts exactly one real worker set across concurrent processes",
            )?;
            fs::write(destination.join("fixture-worker-stop"), b"stop")
                .map_err(|_| "stop worker")?;
            Ok(())
        })();
        let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
        checks?;
        stopped?;
        Ok(())
    })();
    let _ = fs::write(destination.join("fixture-worker-stop"), b"stop");
    cleanup
        .store
        .delete_master(&service)
        .map_err(|_| "delete fixture master")?;
    if destination.join("fixture-worker-starts").exists() {
        let until = Instant::now() + Duration::from_secs(10);
        while !destination.join("fixture-worker-stopped").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        expect(
            destination.join("fixture-worker-stopped").exists(),
            "fixture worker exits before cleanup",
        )?;
    }
    outcome?;
    println!("phase7_docker_import PASS");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("seed") => seed(),
        Some("mutate") if args.len() == 4 => {
            mutate(Path::new(&args[1]), Path::new(&args[2]), &args[3]).map_err(|e| e.to_string())
        }
        Some("worker") if args.len() == 2 => worker(Path::new(&args[1])),
        Some("approve") if args.len() == 2 => approve(Path::new(&args[1])),
        Some("settings") if args.len() == 3 => settings(Path::new(&args[1]), Path::new(&args[2])),
        Some("import") if args.len() == 5 => import_only(
            Path::new(&args[1]),
            Path::new(&args[2]),
            Path::new(&args[3]),
            Path::new(&args[4]),
        ),
        Some("activate-service") if args.len() == 3 => {
            activate_service(Path::new(&args[1]), Path::new(&args[2]))
        }
        Some("ledger") if args.len() == 3 => ledger(Path::new(&args[1]), Path::new(&args[2])),
        Some("query") if args.len() == 3 => query(Path::new(&args[1]), Path::new(&args[2])),
        Some("rust-plant") if args.len() == 7 => rust_plant(&args[1..]),
        Some("rust-write") if args.len() == 3 => {
            rust_write(Path::new(&args[1]), Path::new(&args[2]), "writes")
        }
        Some("late-write") if args.len() == 3 => {
            rust_write(Path::new(&args[1]), Path::new(&args[2]), "late")
        }
        Some(mode @ ("drop-table" | "half-freeze")) if args.len() == 3 => rust_write(
            Path::new(&args[1]),
            Path::new(&args[2]),
            mode.trim_end_matches("-table"),
        ),
        Some("report") if args.len() == 2 => import::reconciliation(Path::new(&args[1]))
            .map(|value| println!("{}", json!({"rollbackBranch": value["rollbackBranch"]})))
            .map_err(|e| e.to_string()),
        Some("prove") if args.len() == 5 => prove(
            Path::new(&args[1]),
            Path::new(&args[2]),
            Path::new(&args[3]),
            Path::new(&args[4]),
        ),
        _ => Err(
            "fixture usage: seed | worker DEST | approve DEST | prove SOURCE SCRATCH POSTGRES REPO"
                .into(),
        ),
    };
    if let Err(reason) = result {
        eprintln!("{reason}");
        std::process::exit(1);
    }
}
