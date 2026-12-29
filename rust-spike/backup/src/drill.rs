//! Verifying a backup by restoring it.
//!
//! A backup counts as verified only after a drill opens every chunk, restores the database
//! into a throwaway cluster, writes every file into a throwaway folder, and finds the rows,
//! files and credentials the manifest promises. Checking the archive's hash alone proves
//! nothing about whether it restores.
//!
//! Verification restores roles as `NOLOGIN` and uses a fresh superuser credential; on Unix
//! the drill listens on a local socket. An update restore follows the same verification
//! path, then installs the saved custody and superuser credential before stopping the staged
//! cluster. Its caller must migrate, check and record activation before starting consumers.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bundled_db::cluster::{self, Bundle, Endpoint, Listen, Running};
use bundled_db::dump::{self, Target};
use bundled_db::layout::Layout;
use bundled_db::{secrets, APP_DATABASE, SUPERUSER};
use keystore::custody;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::archive::{self, ArchiveReader};
use crate::{ledger, quote_ident};

/// The credential names every instance's key bundle must carry.
const DATABASE_SECRETS: [&str; 8] = [
    "moss_admin",
    "jarvis_migration_owner",
    "jarvis_app_runtime",
    "jarvis_worker_runtime",
    "jarvis_auth_runtime",
    "session-signing-secret",
    "connector-key",
    "ai-key",
];

pub struct Report {
    pub tables: usize,
    pub rows: i64,
    pub files: usize,
    pub dump_bytes: u64,
}

/// A started throwaway cluster that stops when dropped.
struct Scratch {
    layout: Layout,
    running: Option<Running>,
    _lock: Option<cluster::InstallLock>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = cluster::stop(&self.layout, &mut running, Duration::from_secs(30));
        }
    }
}

/// Hashes what it reads.
struct HashingReader<R: Read> {
    inner: R,
    hash: Sha256,
    bytes: u64,
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.hash.update(&buffer[..count]);
        self.bytes += count as u64;
        Ok(count)
    }
}

/// Runs the drill for backup `id` under `scratch_parent`, then marks the ledger. A failed drill
/// marks the backup unverified. An already verified backup keeps its mark unless its archive
/// is gone or no longer matches the ledger, and records that its last check failed.
pub fn verify(
    instance: &Path,
    bundle: &Bundle,
    id: &str,
    scratch_parent: &Path,
    pause: Option<&Path>,
) -> Result<Report, String> {
    verify_inspecting(instance, bundle, id, scratch_parent, pause, &mut |_| Ok(()))
}

/// `verify`, and `inspect` runs on the restored database before the scratch cluster stops.
pub fn verify_inspecting(
    instance: &Path,
    bundle: &Bundle,
    id: &str,
    scratch_parent: &Path,
    pause: Option<&Path>,
    inspect: &mut dyn FnMut(&mut postgres::Client) -> Result<(), String>,
) -> Result<Report, String> {
    let instance = crate::resolve_instance(instance)?;
    let entry = ledger::find(&instance, id)?;
    let folder = scratch_parent.join(format!(
        "drill-{id}-{}",
        hex::encode(rand::random::<[u8; 4]>())
    ));
    let result = drill(
        &instance,
        bundle,
        &entry,
        &folder,
        pause,
        false,
        &mut |_| Ok(()),
        inspect,
    );
    let _ = std::fs::remove_dir_all(&folder);
    // These exact bytes restored before, so a failure on them says nothing about the backup.
    let update = if result.is_ok() || !entry.verified || archive_is_bad(&instance, &entry) {
        ledger::set_verified(&instance, id, result.is_ok())
    } else {
        ledger::set_check_failed(&instance, id)
    };
    match (result, update) {
        (Ok(report), Ok(())) => Ok(report),
        (Ok(_), Err(ledger_err)) => Err(ledger_err),
        (Err(check_err), Ok(())) => Err(check_err),
        (Err(check_err), Err(ledger_err)) => Err(format!(
            "{check_err} (also failed to update ledger: {ledger_err})"
        )),
    }
}

/// True when the archive is gone, or reads in full and is not the recorded file. A failed open
/// or read can pass, so it proves nothing about the archive.
fn archive_is_bad(instance: &Path, entry: &ledger::Entry) -> bool {
    let Ok(path) = ledger::archive_path(instance, &entry.id) else {
        return false;
    };
    match std::fs::File::open(path) {
        Ok(mut file) => archive::copy_hashed(&mut file, &mut io::sink())
            .is_ok_and(|(size, sha256)| size != entry.size || sha256 != entry.sha256),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// Restore and verify a snapshot in a new instance for an update. The cluster is stopped on
/// return. No app or workers are started; the caller must migrate and check before activation.
pub fn restore_for_update(
    instance: &Path,
    bundle: &Bundle,
    id: &str,
    folder: &Path,
    progress: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<Report, String> {
    if folder.exists() {
        return Err("update destination already exists".into());
    }
    #[cfg(windows)]
    drop(portability::windows_private::create_directory(folder).map_err(|e| e.to_string())?);
    let entry = ledger::find(instance, id)?;
    let report = drill(
        instance,
        bundle,
        &entry,
        folder,
        None,
        true,
        progress,
        &mut |_| Ok(()),
    )?;
    progress("restore-verify-intent")?;
    ledger::set_verified(instance, id, true)?;
    ledger::set_pinned(instance, id, true)?;
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
fn drill(
    instance: &Path,
    bundle: &Bundle,
    entry: &ledger::Entry,
    folder: &Path,
    pause: Option<&Path>,
    keep: bool,
    progress: &mut dyn FnMut(&str) -> Result<(), String>,
    inspect: &mut dyn FnMut(&mut postgres::Client) -> Result<(), String>,
) -> Result<Report, String> {
    progress("restore-archive-intent")?;
    let path = ledger::archive_path(instance, &entry.id)?;
    let open = || std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()));
    let (size, sha256) =
        archive::copy_hashed(&mut open()?, &mut io::sink()).map_err(|e| e.to_string())?;
    if size != entry.size || sha256 != entry.sha256 {
        return Err("the archive is not the file the ledger recorded".into());
    }
    let mut input = io::BufReader::new(open()?);
    let header = archive::read_header(&mut input)?;
    if header.backup_id != entry.id {
        return Err("the archive names a different backup".into());
    }
    progress("restore-credentials-intent")?;
    let master =
        keystore::database_secrets::instance_master(instance).map_err(|e| e.to_string())?;
    let key = archive::open_data_key(&header, &master)?;
    check_credentials(header.key_bundle(), &master)?;
    let mut reader = ArchiveReader::new(input, &header, &key);

    progress("restore-files-prepare-intent")?;
    crate::create_private_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    if keep {
        // Staged consumers must refuse startup even if invoked directly.
        std::fs::write(
            folder.join(portability::update_fence::FILE),
            b"staged update",
        )
        .map_err(|e| e.to_string())?;
    }
    materialize(
        &mut reader,
        bundle,
        &entry.id,
        &folder.join(if keep { "database" } else { "cluster" }),
        &if keep {
            folder.to_path_buf()
        } else {
            folder.join("files")
        },
        pause,
        progress,
        |client, layout, endpoint| {
            if !keep {
                inspect(client)?;
            }
            if keep {
                // Initialize and restore with throwaway credentials. Windows initdb also
                // reads the throwaway superuser's secret file.
                write_update_custody(instance, folder, header.key_bundle())?;
                let original = secrets::existing(layout, SUPERUSER)?;
                secrets::set_superuser_password(client, &original)?;
                std::fs::remove_file(layout.secrets.join(SUPERUSER))
                    .map_err(|e| format!("remove throwaway restore credential: {e}"))?;
                drop(endpoint.connect(SUPERUSER, &original, APP_DATABASE)?);
            }
            Ok(())
        },
    )
}

/// Shared database/file restore and manifest checks. Roles stay unable to log in until
/// the caller's final check succeeds. The cluster is always stopped before returning.
#[allow(clippy::too_many_arguments)]
pub(crate) fn materialize<R: Read>(
    reader: &mut ArchiveReader<R>,
    bundle: &Bundle,
    backup_id: &str,
    cluster_root: &Path,
    files_root: &Path,
    pause: Option<&Path>,
    progress: &mut dyn FnMut(&str) -> Result<(), String>,
    finish: impl FnOnce(&mut postgres::Client, &Layout, &Endpoint) -> Result<(), String>,
) -> Result<Report, String> {
    let folder = cluster_root.parent().ok_or("missing staging parent")?;
    crate::create_private_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    crate::create_private_dir(files_root).map_err(|e| format!("{}: {e}", files_root.display()))?;
    progress("restore-layout-intent")?;
    let layout = Layout::create(cluster_root).map_err(|e| format!("scratch cluster: {e}"))?;
    let lock = cluster::lock(&layout)?;
    progress("restore-initialize-intent")?;
    cluster::initialize(&layout, bundle)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    progress("restore-start-intent")?;
    let running = cluster::start(&layout, bundle, &listen, Duration::from_secs(60))?;
    let mut scratch = Scratch {
        layout,
        running: Some(running),
        _lock: Some(lock),
    };
    let endpoint = scratch.running.as_ref().unwrap().endpoint.clone();
    let password = secrets::existing(&scratch.layout, SUPERUSER)?;

    progress("restore-roles-intent")?;
    let read_error = |e: io::Error| e.to_string();
    let (kind, _) = reader.next_entry().map_err(read_error)?;
    if kind != archive::ENTRY_ROLES {
        return Err("the archive does not start with its roles".into());
    }
    let mut roles_text = Vec::new();
    reader
        .content()
        .read_to_end(&mut roles_text)
        .map_err(read_error)?;
    let roles: Value =
        serde_json::from_slice(&roles_text).map_err(|_| "the roles entry is damaged")?;
    {
        let mut client = endpoint.connect(SUPERUSER, &password, "postgres")?;
        create_roles(&mut client, &roles)?;
    }

    let (kind, _) = reader.next_entry().map_err(read_error)?;
    if kind != archive::ENTRY_DUMP {
        return Err("the archive has no database dump".into());
    }
    progress("restore-database-intent")?;
    let (dump_bytes, dump_sha256) = {
        let mut content = HashingReader {
            inner: reader.content(),
            hash: Sha256::new(),
            bytes: 0,
        };
        let target = Target {
            layout: &scratch.layout,
            bundle,
            endpoint: &endpoint,
            role: SUPERUSER,
            password: &password,
        };
        dump::restore(&target, "postgres", &mut content)?;
        io::copy(&mut content, &mut io::sink()).map_err(read_error)?;
        (content.bytes, hex::encode(content.hash.finalize()))
    };

    progress("restore-files-intent")?;
    let mut restored = BTreeMap::new();
    let manifest = loop {
        let (kind, name) = reader.next_entry().map_err(read_error)?;
        match kind {
            archive::ENTRY_FILE => {
                let target = crate::safe_join(files_root, &name)?;
                if restored.contains_key(&name) {
                    return Err(format!("the archive holds {name} twice"));
                }
                if let Some(parent) = target.parent() {
                    crate::create_private_dir(parent).map_err(|e| format!("{name}: {e}"))?;
                }
                let mut out =
                    crate::create_private_file(&target).map_err(|e| format!("{name}: {e}"))?;
                let (size, sha256) =
                    archive::copy_hashed(&mut reader.content(), &mut out).map_err(read_error)?;
                out.sync_all().map_err(|e| format!("{name}: {e}"))?;
                restored.insert(name, (size, sha256));
            }
            archive::ENTRY_MANIFEST => {
                let mut text = Vec::new();
                reader
                    .content()
                    .read_to_end(&mut text)
                    .map_err(read_error)?;
                break serde_json::from_slice::<Value>(&text)
                    .map_err(|_| "the manifest is damaged")?;
            }
            _ => return Err("the archive entries are out of order".into()),
        }
    };
    let (kind, _) = reader.next_entry().map_err(read_error)?;
    if kind != archive::ENTRY_END {
        return Err("the archive continues after its manifest".into());
    }

    if manifest["backupId"] != backup_id {
        return Err("the manifest names a different backup".into());
    }
    if manifest["rolesSha256"] != hex::encode(Sha256::digest(&roles_text)).as_str() {
        return Err("the roles do not match the manifest".into());
    }
    let database = &manifest["database"];
    if database["dumpBytes"] != dump_bytes || database["dumpSha256"] != dump_sha256.as_str() {
        return Err("the database dump does not match the manifest".into());
    }
    let mut expected = BTreeMap::new();
    for file in manifest["files"]
        .as_array()
        .ok_or("the manifest lists no files")?
    {
        let name = file["path"]
            .as_str()
            .ok_or("the manifest is damaged")?
            .to_owned();
        let size = file["size"].as_u64().ok_or("the manifest is damaged")?;
        let sha256 = file["sha256"]
            .as_str()
            .ok_or("the manifest is damaged")?
            .to_owned();
        expected.insert(name, (size, sha256));
    }
    if expected != restored {
        return Err("the restored files do not match the manifest".into());
    }

    progress("restore-check-intent")?;
    let mut client = endpoint.connect(SUPERUSER, &password, APP_DATABASE)?;
    let (_, counts) = crate::capture::row_counts(&mut client)?;
    if counts != database["rowCounts"] {
        return Err("the restored rows do not match the manifest".into());
    }
    let rows: i64 = counts
        .as_object()
        .map(|m| m.values().filter_map(Value::as_i64).sum())
        .unwrap_or(0);
    let tables = counts.as_object().map(|m| m.len()).unwrap_or(0);

    if let Some(marker) = pause {
        let body = json!({
            "stage": "drill-restored",
            "scratch": folder,
            "files": files_root,
            "socketDir": endpoint.socket_dir,
            "port": endpoint.port,
            "secrets": scratch.layout.secrets,
        });
        crate::test_pause(marker, &body.to_string())?;
    }
    progress("restore-custody-intent")?;
    finish(&mut client, &scratch.layout, &endpoint)?;
    progress("restore-stop-intent")?;
    drop(client);
    if let Some(mut running) = scratch.running.take() {
        cluster::stop(&scratch.layout, &mut running, Duration::from_secs(30))?;
    }
    Ok(Report {
        tables,
        rows,
        files: restored.len(),
        dump_bytes,
    })
}

fn write_update_custody(instance: &Path, folder: &Path, bundle: &Value) -> Result<(), String> {
    use std::io::Write;
    let mut out = crate::create_private_file(&folder.join(custody::BUNDLE_FILE))
        .map_err(|e| e.to_string())?;
    out.write_all(&serde_json::to_vec(bundle).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    out.sync_all().map_err(|e| e.to_string())?;
    let choice = instance.join("key-file-choice.json");
    if choice.exists() {
        let mut out = crate::create_private_file(&folder.join("key-file-choice.json"))
            .map_err(|e| e.to_string())?;
        out.write_all(&std::fs::read(choice).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        out.sync_all().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The archive's key bundle must open with this instance's master key and hold every
/// database credential.
pub(crate) fn check_credentials(bundle: &Value, master: &custody::MasterKey) -> Result<(), String> {
    let payload = custody::unwrap_with_master(bundle, master).map_err(|e| e.to_string())?;
    let value: Value =
        serde_json::from_slice(&payload).map_err(|_| "the wrapped credentials are damaged")?;
    for name in DATABASE_SECRETS {
        if value["database_secrets"][name]
            .as_str()
            .is_none_or(str::is_empty)
        {
            return Err(format!("the wrapped credentials have no {name}"));
        }
    }
    Ok(())
}

/// Creates the archive's roles, none of which can sign in, and their memberships.
fn create_roles(client: &mut postgres::Client, roles: &Value) -> Result<(), String> {
    let flag = |on: bool, name: &str| {
        if on {
            name.to_string()
        } else {
            format!("NO{name}")
        }
    };
    for role in roles["roles"]
        .as_array()
        .ok_or("the roles entry is damaged")?
    {
        let name = role["name"].as_str().ok_or("the roles entry is damaged")?;
        let sql = format!(
            "CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOREPLICATION {} {} {}",
            quote_ident(name),
            flag(role["inherit"].as_bool().unwrap_or(true), "INHERIT"),
            flag(role["createRole"].as_bool().unwrap_or(false), "CREATEROLE"),
            flag(role["createDb"].as_bool().unwrap_or(false), "CREATEDB"),
        );
        client
            .batch_execute(&sql)
            .map_err(|e| format!("restore role {name}: {}", cluster::db_error(&e)))?;
    }
    for grant in roles["memberships"]
        .as_array()
        .ok_or("the roles entry is damaged")?
    {
        let role = grant["role"].as_str().ok_or("the roles entry is damaged")?;
        let member = grant["member"]
            .as_str()
            .ok_or("the roles entry is damaged")?;
        let admin = if grant["admin"].as_bool().unwrap_or(false) {
            " WITH ADMIN OPTION"
        } else {
            ""
        };
        client
            .batch_execute(&format!(
                "GRANT {} TO {}{admin}",
                quote_ident(role),
                quote_ident(member)
            ))
            .map_err(|e| format!("restore membership {member}: {}", cluster::db_error(&e)))?;
    }
    Ok(())
}

/// Opens an archive with the recovery words alone, as a new computer would: the words open the
/// master key from the archive's own key bundle, and the master key opens the data key. Reads
/// and authenticates every chunk. Returns the backup id and a digest of the credentials.
pub fn open_with_words(path: &Path, words: &[String]) -> Result<(String, String, usize), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut input = io::BufReader::new(file);
    let header = archive::read_header(&mut input)?;
    let recovery = keystore::recovery::parse_words(words)
        .map_err(|_| custody::CustodyError::WrongWords.reason())?;
    let master =
        custody::master_from_recovery(header.key_bundle(), &recovery).map_err(|e| e.reason())?;
    let credentials =
        custody::unwrap_with_master(header.key_bundle(), &master).map_err(|e| e.reason())?;
    let key = archive::open_data_key(&header, &master)?;
    let mut reader = ArchiveReader::new(input, &header, &key);
    let mut entries = 0;
    loop {
        let (kind, _) = reader.next_entry().map_err(|e| e.to_string())?;
        if kind == archive::ENTRY_END {
            break;
        }
        io::copy(&mut reader.content(), &mut io::sink()).map_err(|e| e.to_string())?;
        entries += 1;
    }
    Ok((
        header.backup_id,
        hex::encode(Sha256::digest(&credentials)),
        entries,
    ))
}

/// Where drills run when the caller names no folder.
pub fn default_scratch() -> PathBuf {
    std::env::temp_dir()
}
