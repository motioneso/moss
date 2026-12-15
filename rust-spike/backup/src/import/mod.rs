//! Server-side Docker import. Call preflight, stage, show the reconciliation, then approve.
//! Dropping the flow or navigating away never removes the durable consumer fence.
mod activation;
mod archive;
pub(crate) use archive::names as check_names;
mod credentials;
mod database;
pub mod pending;

pub use activation::{activate, reconciliation};

/// The credentials an import stores for the native app, from a Docker credential bundle.
/// Public so the push proof can run the real import step.
pub fn native_credentials(bundle: &serde_json::Value) -> Result<serde_json::Value, Error> {
    credentials::native_payload(bundle)
}

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use bundled_db::cluster::Bundle;
use keystore::custody::{self, OsKeyStore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Shown before approval and to each imported account at its first sign-in.
pub const SHARED_NOTICE: &str = "People on this Moss share one computer account. Computer-account access can reach all imported accounts' local data.";

pub const REPORT: &str = "import-reconciliation.json";
pub const STATE: &str = "import-state.json";

/// Import uses existing restore errors. The M7 screen may translate these into its own
/// already-planned presentation errors; no screen or new public error code is added here.
#[derive(Debug, PartialEq)]
pub enum Error {
    WrongKey,
    Damaged,
    Unsupported,
    Destination,
    Capacity,
    Placement,
    Credentials,
    Database(&'static str),
    Reconciliation,
    Approval,
    SourceFence,
    Activation,
    KeyStore,
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::WrongKey => "app_backup_wrong_key",
            Self::Damaged => "app_backup_damaged",
            Self::Destination => "app_restore_destination",
            Self::KeyStore => "app_keystore_unavailable",
            _ => "app_restore_failed",
        }
    }
    pub fn reason(&self) -> &'static str {
        match self {
            Self::WrongKey => "Those recovery words do not open this move archive.",
            Self::Damaged => "This move archive is damaged or incomplete. Choose another copy.",
            Self::Unsupported => "This source format or schema version cannot be imported by this build.",
            Self::Destination => "Choose a new destination in an existing private folder. Existing installations cannot be overwritten.",
            Self::Capacity => "There is not enough verified capacity for the archive, backup, restored data and temporary work.",
            Self::Placement => "Resolve filename collisions and select a portable placement for every captured folder before importing.",
            Self::Credentials => "A saved credential or family key cannot be opened with the preserved keys. Import has stopped; no replacement key was generated.",
            Self::Database(_) => "The isolated database restore or offline conversion failed. The source archive remains available.",
            Self::Reconciliation => "The imported data does not match its manifest. The destination remains inactive.",
            Self::Approval => "Review the current reconciliation and approve before starting this Moss.",
            Self::SourceFence => "Moss could not verify that the Docker source is still stopped and fenced. Recheck its stop and restart protection before approving this move.",
            Self::Activation => "Activation did not finish. Keep both installations stopped and reconcile the recorded attempt before starting again.",
            Self::KeyStore => "Moss could not save and reload the imported key. Unlock your computer's key store and try again.",
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.reason())
    }
}
impl std::error::Error for Error {}

/// A private destination path relative to this new instance, selected by the operator.
/// Files only enter `vault/` or `preserved/`; they cannot become native programs or config.
#[derive(Clone)]
pub struct Placement {
    pub archive_root: String,
    pub destination: String,
}

/// Explicitly classified path columns. An optional JSON path identifies a folder setting;
/// arbitrary document bodies, URLs and credentials are never interpreted as filesystem paths.
#[derive(Clone)]
pub struct PathColumn {
    pub schema: String,
    pub table: String,
    pub column: String,
    pub json_path: Vec<String>,
    /// The column holds a JSON string, such as a stored folder setting, not text.
    pub json_string: bool,
    /// Only rows whose named column equals the value are rewritten.
    pub only_where: Option<(String, String)>,
}

/// Where a root lands when the owner has not chosen. Inactive mounts always rest in
/// `preserved/`. A root named `vault` keeps the long-standing `vault/private` destination.
pub fn default_destination(root: &str, mount: &Value) -> String {
    if mount["disposition"] == "preserved-inactive" {
        return format!("preserved/{root}");
    }
    match root {
        "vault" => "vault/private".to_owned(),
        _ => format!("vault/{root}"),
    }
}

#[derive(Clone)]
pub struct Plan {
    pub capacity_bytes: u64,
    pub max_schema_version: i64,
    pub available_modules: Vec<String>,
    pub placements: Vec<Placement>,
    /// Original archive file name -> deliberate replacement relative to the new instance.
    pub renames: BTreeMap<String, String>,
    pub path_columns: Vec<PathColumn>,
    pub shared_os_user: bool,
    /// A captured root with no placement gets the default for its kind instead of an error.
    /// Only the first check uses this, to learn the roots before the owner chooses.
    pub default_missing: bool,
}
impl Plan {
    /// The destination for one captured root. A root the plan does not name is an error
    /// unless `default_missing` asks for the default of its kind.
    fn destination_of(&self, root: &str, mount: &Value) -> Result<String, Error> {
        let choices: Vec<_> = self
            .placements
            .iter()
            .filter(|p| p.archive_root == root)
            .collect();
        match choices.len() {
            1 => Ok(choices[0].destination.clone()),
            0 if self.default_missing => Ok(default_destination(root, mount)),
            _ => Err(Error::Placement),
        }
    }

    fn place(&self, original: &str, manifest: &Value) -> Result<String, Error> {
        let mounts = manifest["mounts"].as_array().ok_or(Error::Damaged)?;
        let mut matching = mounts.iter().filter(|m| {
            m["archive"]
                .as_str()
                .is_some_and(|root| original.starts_with(&format!("{root}/")))
        });
        let mount = matching.next().ok_or(Error::Placement)?;
        if matching.next().is_some() {
            return Err(Error::Placement);
        }
        let root = mount["archive"].as_str().ok_or(Error::Placement)?;
        let destination = self.destination_of(root, mount)?;
        let target = self
            .renames
            .get(original)
            .cloned()
            .unwrap_or_else(|| format!("{destination}/{}", &original[root.len() + 1..]));
        if mount["disposition"] == "preserved-inactive" && !target.starts_with("preserved/") {
            return Err(Error::Placement);
        }
        Ok(target)
    }

    fn remap_paths(
        &self,
        client: &mut postgres::Client,
        manifest: &Value,
        destination: &Path,
    ) -> Result<Value, Error> {
        let mut mappings = Vec::new();
        for mount in manifest["mounts"].as_array().ok_or(Error::Damaged)? {
            if mount["disposition"] == "reconstructed" {
                continue;
            }
            let root = mount["archive"].as_str().ok_or(Error::Placement)?;
            let source = mount["target"].as_str().ok_or(Error::Placement)?;
            let placed = self.destination_of(root, mount)?;
            mappings.push((
                source.to_owned(),
                destination.join(&placed).to_string_lossy().into_owned(),
            ));
            for (old, new) in &self.renames {
                if let Some(relative) = old.strip_prefix(&format!("{root}/")) {
                    mappings.push((
                        format!("{source}/{relative}"),
                        destination.join(new).to_string_lossy().into_owned(),
                    ));
                }
            }
        }
        mappings.sort_by_key(|(old, _)| std::cmp::Reverse(old.len()));
        let mut changed = 0u64;
        for column in &self.path_columns {
            if !manifest["catalog"]["tables"]
                .as_array()
                .ok_or(Error::Damaged)?
                .iter()
                .any(|t| t["schema"] == column.schema && t["table"] == column.table)
            {
                return Err(Error::Placement);
            }
            let table = format!(
                "{}.{}",
                crate::quote_ident(&column.schema),
                crate::quote_ident(&column.table)
            );
            let field = crate::quote_ident(&column.column);
            let scalar = column.json_path.is_empty() && column.json_string;
            let expression = if scalar {
                format!("({field}#>>'{{}}')")
            } else if column.json_path.is_empty() {
                field.clone()
            } else {
                format!("({field}::jsonb #>> $3::text[])")
            };
            let guard = match (&column.only_where, scalar) {
                (Some((name, _)), true) => format!(
                    " AND {}=$3::text AND jsonb_typeof({field})='string'",
                    crate::quote_ident(name)
                ),
                (Some((name, _)), false) => {
                    let n = if column.json_path.is_empty() { 3 } else { 4 };
                    format!(" AND {}=${n}::text", crate::quote_ident(name))
                }
                (None, true) => format!(" AND jsonb_typeof({field})='string'"),
                (None, false) => String::new(),
            };
            for (old, new) in &mappings {
                let replaced =
                    format!("($2::text || substring({expression} from length($1::text)+1))");
                let assigned = if scalar {
                    format!("to_jsonb({replaced})")
                } else if column.json_path.is_empty() {
                    replaced
                } else {
                    format!("jsonb_set({field}::jsonb, $3::text[], to_jsonb({replaced}), false)")
                };
                let query = format!("UPDATE {table} SET {field}={assigned} WHERE ({expression}=$1::text OR left({expression},length($1::text)+1)=$1::text || '/'){guard}");
                let mut params: Vec<&(dyn postgres::types::ToSql + Sync)> = vec![old, new];
                if scalar {
                    if let Some((_, value)) = &column.only_where {
                        params.push(value);
                    }
                } else {
                    if !column.json_path.is_empty() {
                        params.push(&column.json_path);
                    }
                    if let Some((_, value)) = &column.only_where {
                        params.push(value);
                    }
                }
                changed += client
                    .execute(&query, &params)
                    .map_err(|_| Error::Placement)?;
            }
        }
        Ok(
            json!({"replacements":changed,"roots":mappings,"columns":self.path_columns.iter().map(|c|format!("{}.{}.{}",c.schema,c.table,c.column)).collect::<Vec<_>>()}),
        )
    }
}

pub struct Inspection {
    pub report: Value,
    scan: archive::Scan,
}

fn absent(destination: &Path) -> Result<(), Error> {
    if fs::symlink_metadata(destination).is_ok()
        || !destination.is_absolute()
        || !destination.parent().is_some_and(Path::is_dir)
        || !destination
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(crate::valid_id)
    {
        return Err(Error::Destination);
    }
    Ok(())
}

/// Marks the fence receipt beside the archive once this Moss is active, so `start-old-app` cannot
/// bring the old app back beside it. Returns false when no receipt sits beside the archive.
pub fn mark_source_taken(archive: &Path) -> bool {
    crate::rollback::mark_data_taken(&archive.with_extension("fence.json")).is_ok()
}

/// The modules this Moss carries over from a Docker install. Shipped inside this program, so an
/// archive can never add to it.
pub fn ported_modules() -> Vec<String> {
    serde_json::from_str::<Value>(include_str!("../../data/phase8-classification.json"))
        .ok()
        .and_then(|data| {
            data["modules"]["ported"].as_array().map(|list| {
                list.iter()
                    .filter_map(|m| m.as_str().map(str::to_owned))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Features the old app had built in that are optional modules here. The old install list
/// never named them, so each comes over active when any of its old tables holds rows.
/// Returns ids in the shipped order.
fn built_in_with_rows(row_digests: &Value, available: &[String]) -> Vec<String> {
    let shipped: Value =
        serde_json::from_str(include_str!("../../data/phase8-classification.json"))
            .unwrap_or_default();
    shipped["modules"]["builtInOptional"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(id, _)| available.iter().any(|known| known == *id))
        .filter(|(_, tables)| {
            tables.as_array().into_iter().flatten().any(|table| {
                table.as_str().is_some_and(|table| {
                    row_digests[format!("app.{table}")]["rows"]
                        .as_u64()
                        .is_some_and(|rows| rows > 0)
                })
            })
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Returns owner-private facts only after fully opening the archive. The supplied capacity is
/// verified free space on the selected filesystem, not a guess from the archive's header.
pub fn preflight(
    path: &Path,
    words: &[String],
    destination: &Path,
    plan: &Plan,
) -> Result<Inspection, Error> {
    absent(destination)?;
    let mut opened = archive::open(path, words)?;
    let scan = archive::Scan::read(&mut opened, plan)?;
    let inactive: Vec<_> = scan.manifest["modules"]
        .as_array()
        .ok_or(Error::Damaged)?
        .iter()
        .filter(|m| {
            !m["module_id"]
                .as_str()
                .is_some_and(|id| plan.available_modules.iter().any(|known| known == id))
        })
        .cloned()
        .collect();
    // Installed in the old app and carried here. These come over active.
    let mut active: Vec<String> = scan.manifest["modules"]
        .as_array()
        .ok_or(Error::Damaged)?
        .iter()
        .filter(|m| m["status"] == "installed")
        .filter_map(|m| m["module_id"].as_str())
        .filter(|id| plan.available_modules.iter().any(|known| known == id))
        .map(str::to_owned)
        .collect();
    // Built into the old app, so never in its install list. Carried when it holds data.
    let turned_on: Vec<String> =
        built_in_with_rows(&scan.manifest["catalog"]["rowDigests"], &plan.available_modules)
            .into_iter()
            .filter(|id| !active.contains(id))
            .collect();
    active.extend(turned_on.iter().cloned());
    let report = json!({"modulesActive":active,"modulesTurnedOn":turned_on,"sourceVersion":scan.manifest["mossVersion"],"schemaVersion":scan.manifest["schemaVersion"],
        "sourceInstallation":scan.manifest["sourceIdentity"],"sourceDatabaseLocale":scan.manifest["catalog"]["databaseLocale"],"destination":destination,
        "archiveBytes":fs::metadata(path).map_err(|_|Error::Damaged)?.len(),"payloadBytes":scan.bytes,
        "requiredFreeBytes":(scan.bytes * 4).max(scan.bytes * 2 + scan.manifest["catalog"]["databaseBytes"].as_u64().ok_or(Error::Damaged)? * 3),"accounts":scan.manifest["accountsCount"],"accountInventory":scan.manifest["catalog"]["accounts"],"modulesNotPorted":inactive,
        "filenameCollisions":scan.collisions,"unportableFilenames":scan.incompatible_names,
        "unportableCredentials":scan.manifest["credentialsNotCarried"],"credentialPortability":scan.manifest["credentialPortability"],
        "mounts":scan.manifest["mounts"],"placements":scan.mapped,"sourceManifestDigest":scan.digest(),
        "sharedInstallNotice":if plan.shared_os_user { SHARED_NOTICE } else { "" },
        "canStage":scan.collisions.is_empty() && scan.incompatible_names.is_empty()});
    Ok(Inspection { report, scan })
}

pub(super) fn write_json(path: &Path, value: &Value) -> Result<(), Error> {
    let mut out = crate::create_private_file(path).map_err(|_| Error::Database("filesystem"))?;
    out.write_all(value.to_string().as_bytes())
        .and_then(|_| out.sync_all())
        .map_err(|_| Error::Database("filesystem"))
}
pub(super) fn digest(value: &Value) -> String {
    hex::encode(Sha256::digest(value.to_string().as_bytes()))
}

/// Native destination and tools used to stage an import.
pub struct StageTarget<'a> {
    pub destination: &'a Path,
    pub bundle: &'a Bundle,
    pub repo: &'a Path,
}

/// Restore offline into an unpublished generation, then publish it still fenced. `prepare`
/// binds native machine settings and installed identity, without starting any application.
/// It receives the private filesystem and native credential payload, never the recovery words.
pub fn stage(
    path: &Path,
    words: &[String],
    target: StageTarget<'_>,
    plan: &Plan,
    inspection: &Inspection,
    store: &mut dyn OsKeyStore,
    prepare: impl FnOnce(&Path, &mut Value) -> Result<(), String>,
) -> Result<Value, Error> {
    let destination = target.destination;
    absent(destination)?;
    let current = preflight(path, words, destination, plan)?;
    if current.report != inspection.report {
        return Err(Error::Reconciliation);
    }
    if current.report["canStage"] != true {
        return Err(Error::Placement);
    }
    let mut opened = archive::open(path, words)?;
    let mut payload = credentials::native_payload(&opened.credentials)?;
    let parent = destination.parent().ok_or(Error::Destination)?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(parent.join("import.lock"))
        .map_err(|_| Error::Destination)?;
    portability::file_lock::exclusive(&lock).map_err(|_| Error::Destination)?;
    absent(destination)?;
    let name = destination
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(Error::Destination)?;
    let service = keystore::platform::service_name(name);
    store.probe().map_err(|_| Error::KeyStore)?;
    match store.load_master(&service) {
        Err(custody::CustodyError::NoMaster) => (),
        Ok(_) => return Err(Error::Destination),
        Err(_) => return Err(Error::KeyStore),
    }
    let stage = parent.join(format!(
        ".import-{}",
        hex::encode(rand::random::<[u8; 12]>())
    ));
    #[cfg(windows)]
    let mut pin = Some(
        portability::windows_private::directory::PrivateDirectory::create(&stage)
            .map_err(|_| Error::Destination)?,
    );
    #[cfg(not(windows))]
    {
        fs::create_dir(&stage).map_err(|_| Error::Destination)?;
    }
    let mut stored = false;
    let result = (|| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&stage, fs::Permissions::from_mode(0o700))
                .map_err(|_| Error::Destination)?;
        }
        let mut fence = crate::create_private_file(&stage.join(portability::update_fence::FILE))
            .map_err(|_| Error::Destination)?;
        fence
            .write_all(b"Docker import awaits reconciliation approval")
            .and_then(|_| fence.sync_all())
            .map_err(|_| Error::Database("filesystem"))?;
        drop(fence);
        let data = database::restore(
            &mut opened,
            &current.scan,
            plan,
            &stage,
            &target,
            &mut payload,
        )?;
        prepare(&stage, &mut payload).map_err(|_| Error::Database("filesystem"))?;
        if !stage.join(portability::update_fence::FILE).is_file() {
            return Err(Error::Reconciliation);
        }
        let recovery = keystore::recovery::parse_words(words).map_err(|_| Error::WrongKey)?;
        let wrapped =
            custody::wrap_bundle(&opened.master, &recovery, payload.to_string().as_bytes());
        write_json(&stage.join(custody::BUNDLE_FILE), &wrapped)?;
        let reconciliation = json!({"kind":"moss-docker-import-reconciliation","version":1,"generation":hex::encode(rand::random::<[u8;16]>()),
            "preflight":current.report,"verified":data,"sourceFence":current.scan.manifest["sourceFence"],
            "dispositions":{"database":"transferred and verified; offline migrations applied","pgBoss":"kept as protected history; one import record per source job; no Node consumer, no automatic retry; see pendingWork",
                "roles":"ownership and memberships restored; grants issued by native admin; source login passwords and elevated flags replaced","modules":"modules this Moss carries come over active; unported module rows are preserved inactive",
                "files":"transferred and verified; ownership mapped to this computer account","credentials":"all discovered envelopes opened; original keyrings retained","sessions":"every carried sign-in ended; everyone signs in again on the new address"},
            "requiresInactiveAcknowledgement":false,"workersStarted":false});
        write_json(&stage.join(REPORT), &reconciliation)?;
        write_json(
            &stage.join(STATE),
            &json!({"state":"awaiting-approval","reportDigest":digest(&reconciliation)}),
        )?;
        // Replace temporary bootstrap role files only after the final bundle is persisted.
        let secrets = stage.join("database/secrets");
        for entry in fs::read_dir(&secrets).map_err(|_| Error::Database("filesystem"))? {
            fs::remove_file(entry.map_err(|_| Error::Database("filesystem"))?.path())
                .map_err(|_| Error::Database("filesystem"))?;
        }
        stored = true;
        store
            .store_master(&service, &opened.master)
            .map_err(|_| Error::KeyStore)?;
        let loaded = store.load_master(&service).map_err(|_| Error::KeyStore)?;
        if custody::unwrap_with_master(&wrapped, &loaded).map_err(|_| Error::KeyStore)?
            != payload.to_string().as_bytes()
        {
            return Err(Error::KeyStore);
        }
        // Persist the fence/report/state directory entries before publishing the generation.
        #[cfg(unix)]
        File::open(&stage)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::Database("filesystem"))?;
        absent(destination)?;
        #[cfg(windows)]
        drop(pin.take());
        fs::rename(&stage, destination).map_err(|_| Error::Destination)?;
        #[cfg(unix)]
        File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::Database("filesystem"))?;
        Ok(
            json!({"reconciliation":reconciliation,"approvalDigest":digest(&reconciliation),"destination":destination}),
        )
    })();
    #[cfg(windows)]
    drop(pin);
    if result.is_err() {
        // An uncertain stop can retain postmaster.pid. Keep that generation fenced for
        // manual reconciliation rather than deleting storage beneath an uncertain process.
        if stage.exists() && !stage.join("database/db/postmaster.pid").exists() {
            // Attempt both cleanups and retain the failure that caused staging to stop.
            let _ = fs::remove_dir_all(&stage);
        }
        if stored && !destination.exists() {
            let _ = store.delete_master(&service);
        }
    }
    result
}

#[cfg(test)]
mod tests;
