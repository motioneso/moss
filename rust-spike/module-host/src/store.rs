//! Files are staged before a transactional catalog pointer changes. The host holds a write
//! fence across lifecycle changes; callers use read fences across complete invocations.
use crate::{
    archive::Package,
    install_progress::{InstallFailure, InstallStage, Progress},
    manifest::{Manifest, Permission},
    registry::{Artifact, Catalog, ModuleList, ModulePin, SeenRegistry},
    runtime::{Host, Ports},
    sql::LegacyInventory,
    trust,
};
use access_context::AccessContext;
use anyhow::{ensure, Context, Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock, Weak},
};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub revision: u64,
    /// Fresh-install defaults have finished. App updates must use registry policy thereafter.
    #[serde(default)]
    pub bundled_bootstrap_complete: bool,
    #[serde(default)]
    pub update_policy: crate::module_policy::UpdatePolicy,
    pub installed: BTreeMap<String, Installed>,
    #[serde(default)]
    pub retained: BTreeMap<String, Installed>,
    pub registries: BTreeMap<String, SeenRegistry>,
    #[serde(default)]
    pub activity: Vec<crate::revocation::Activity>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Installed {
    pub manifest: Manifest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_owner: Option<uuid::Uuid>,
    pub digest: String,
    pub publisher_key: String,
    pub publisher_public_key: String,
    pub registry: String,
    pub pin: Option<Version>,
    #[serde(default)]
    pub skipped_digest: Option<String>,
    pub previous: Option<String>,
    /// Manual install-wide switch; registry revocations are independent.
    pub disabled: Option<String>,
    #[serde(default)]
    pub revocations: Vec<crate::revocation::AppliedRevocation>,
}
/// Implementations must compare revision and atomically commit the row. The PostgreSQL
/// implementation keeps activation in a database row; no symlink or file is the version pointer.
pub trait CatalogStore: Send + Sync {
    fn load(&self) -> Result<State>;
    fn commit(&self, expected: u64, next: &State) -> Result<()>;
}
/// This trusted service composes existing queue and migration services with the host. A
/// module can never obtain it through the guest linker. A snapshot precedes any data change.
pub trait Lifecycle: Send + Sync {
    fn account_enabled(&self, _id: &str, _access: &AccessContext, default: bool) -> Result<bool> {
        Ok(default)
    }
    fn set_account_enabled(
        &self,
        _id: &str,
        _access: &AccessContext,
        _enabled: bool,
    ) -> Result<()> {
        anyhow::bail!("Account settings are not connected")
    }

    fn is_admin(&self, access: &AccessContext) -> Result<bool>;
    fn pause_jobs(&self, id: &str) -> Result<()>;
    /// Cancels the module's waiting jobs (running ones finish). `actor` limits it to one account.
    fn cancel_waiting_jobs(&self, _id: &str, _actor: Option<uuid::Uuid>) -> Result<()> {
        Ok(())
    }
    /// Deletes expired rows of paused modules, which the worker role cannot see.
    fn sweep_paused_jobs(&self) -> Result<()> {
        Ok(())
    }
    fn resume_jobs(&self, id: &str) -> Result<()>;
    fn snapshot(&self, id: &str) -> Result<String>;
    fn migrate(&self, new: &Package, old: Option<&Installed>) -> Result<()>;
    fn restore(&self, id: &str, snapshot: &str) -> Result<()>;
    fn purge(&self, id: &str) -> Result<()>;
    fn audit(&self, package: &Package) -> Result<()> {
        ensure!(
            package.manifest.database.migrations.is_empty(),
            "SQL modules require a startup ledger audit service"
        );
        Ok(())
    }
    fn discard_snapshot(&self, id: &str, snapshot: &str) -> Result<()>;
}
/// Reads and compiles every active module, writing only to the compile cache. The update trial
/// uses this because [`Installer::new`] repairs and cleans the module folder as it opens.
pub fn check_installed(
    data: &Path,
    state: &State,
    moss: &Version,
    cache: Option<(std::path::PathBuf, safety_core::secret::Secret)>,
) -> Result<()> {
    let active: Vec<_> = state
        .installed
        .values()
        .filter(|m| !m.is_blocked())
        .collect();
    if active.is_empty() {
        return Ok(());
    }
    let blobs = vault::Root::open(&data.join("modules"))?.subdir("blobs/sha256")?;
    let limits = crate::runtime::Limits::default();
    let host = match cache {
        Some((path, key)) => Host::cached(limits, &path, key)?,
        None => Host::new(limits)?,
    };
    crate::warmup::run_parallel(active.len(), crate::warmup::threads(), |at| {
        let digest = &active[at].digest;
        ensure!(trust::valid_digest(digest), "Invalid installed digest");
        let package = Package::read(&blobs.read(digest)?, digest, moss)?;
        match package.files.get("code/module.wasm") {
            Some(wasm) => host.warm(wasm),
            None => Ok(()),
        }
    })
}
pub struct Installer {
    pub(crate) root: vault::Root,
    pub(crate) catalog: Arc<dyn CatalogStore>,
    pub(crate) lifecycle: Arc<dyn Lifecycle>,
    pub(crate) host: Host,
    pub(crate) ports: Arc<dyn Ports>,
    pub(crate) chat_services: RwLock<Weak<crate::services::ServicePorts>>,
    pub(crate) moss: Version,
    pub(crate) inventory: LegacyInventory,
    pub(crate) fence: RwLock<()>,
    /// Modules compiled so far during start-up warm-up. `None` outside warm-up.
    pub(crate) warm: RwLock<Option<std::collections::BTreeSet<String>>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Approval {
    pub new_permissions: Vec<Permission>,
    pub new_migrations: Vec<String>,
    pub urgent: bool,
}
#[derive(Debug, Default)]
pub struct UpdateReport {
    pub pending: Vec<(String, Approval)>,
    pub failures: Vec<(String, String)>,
}
/// A consent is bound to one verified package and the version whose permissions were shown.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Consent {
    pub digest: String,
    pub previous: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleApproval {
    pub id: String,
    pub registry: String,
    pub consent: Consent,
    pub changes: Approval,
}
pub(crate) struct Activation {
    pub(crate) approved: bool,
    pub(crate) pin_override: Option<Version>,
}
impl Approval {
    pub fn required(&self) -> bool {
        !self.new_permissions.is_empty() || !self.new_migrations.is_empty()
    }
}
impl Installer {
    pub fn new(
        data: &Path,
        catalog: Arc<dyn CatalogStore>,
        lifecycle: Arc<dyn Lifecycle>,
        host: Host,
        ports: Arc<dyn Ports>,
        moss: Version,
        inventory: LegacyInventory,
    ) -> Result<Self> {
        let root = vault::Root::create(&data.join("modules"))?;
        for folder in ["blobs", "installed", "staging", "snapshots", "files"] {
            root.create_subdir(folder)?;
        }
        root.create_subdir("blobs")?.create_subdir("sha256")?;
        let installer = Self {
            root,
            catalog,
            lifecycle,
            host,
            ports,
            chat_services: RwLock::new(Weak::new()),
            moss,
            inventory,
            fence: RwLock::new(()),
            warm: RwLock::new(None),
        };
        let _disk_lock = installer.disk_lock(true)?;
        installer.recover_locked()?;
        installer.apply_cached_revocations()?;
        installer.cleanup_snapshots(chrono::Utc::now())?;
        for module in installer.catalog.load()?.installed.values() {
            let package = installer.read_package_trusted(&module.digest)?;
            installer.lifecycle.audit(&package)?;
        }
        for entry in std::fs::read_dir(installer.root.subdir("staging")?.path())? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(installer)
    }
    /// Compiles every active module, jobs-first, so the first job turn never pays for it.
    /// Jobs for a module become claimable as soon as it and the modules it calls are done.
    pub fn warm_up(&self) -> Result<()> {
        // Whatever happens, even a panic, no module stays held back.
        struct Release<'a>(&'a RwLock<Option<std::collections::BTreeSet<String>>>);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                if let Ok(mut warm) = self.0.write() {
                    *warm = None;
                }
            }
        }
        let _release = Release(&self.warm);
        self.compile_all()
    }
    /// Until `warm_up` finishes, jobs are claimable only for modules already compiled.
    pub fn hold_jobs_until_warm(&self) {
        if let Ok(mut warm) = self.warm.write() {
            *warm = Some(Default::default());
        }
    }
    fn compile_all(&self) -> Result<()> {
        let state = self.catalog.load()?;
        let active: Vec<_> = state
            .installed
            .values()
            .filter(|m| !m.is_blocked())
            .collect();
        let deps: crate::warmup::Dependencies = active
            .iter()
            .map(|m| {
                let calls = m
                    .manifest
                    .requires
                    .keys()
                    .chain(m.manifest.optional_requires.keys())
                    .filter(|id| active.iter().any(|a| &a.manifest.id == *id))
                    .cloned()
                    .collect();
                (m.manifest.id.clone(), calls)
            })
            .collect();
        let with_jobs = active
            .iter()
            .filter(|m| !m.manifest.jobs.is_empty())
            .map(|m| m.manifest.id.clone())
            .collect();
        let order = crate::warmup::order(&deps, &with_jobs);
        crate::warmup::run_parallel(order.len(), crate::warmup::threads(), |at| {
            let id = &order[at];
            let package = self.read_package_trusted(&state.installed[id].digest)?;
            if let Some(wasm) = package.files.get("code/module.wasm") {
                self.host.warm(wasm)?;
            }
            if let Ok(mut warm) = self.warm.write() {
                warm.get_or_insert_with(Default::default).insert(id.clone());
            }
            Ok(())
        })
    }
    pub(crate) fn disk_lock(&self, exclusive: bool) -> Result<std::fs::File> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.path().join("host.lock"))?;
        if exclusive {
            file.lock()?;
        } else {
            file.lock_shared()?;
        }
        Ok(file)
    }
    pub(crate) fn admin(&self, access: &AccessContext) -> Result<()> {
        ensure!(
            self.lifecycle.is_admin(access)?,
            "An administrator must approve module changes"
        );
        Ok(())
    }
    pub fn refresh(
        &self,
        access: &AccessContext,
        source: crate::registry::Source,
        root_key: &str,
        first_party_key: &str,
        registry_id: &str,
    ) -> Result<Catalog> {
        self.admin(access)?;
        let mut state = self.catalog.load()?;
        let previous = state.revision;
        let catalog = Catalog::fetch(
            source,
            root_key,
            first_party_key,
            state.registries.entry(registry_id.into()).or_default(),
        )?;
        ensure!(
            catalog.trust.identity.id == registry_id,
            "The registry has a different identity"
        );
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk_lock = self.disk_lock(true)?;
        ensure!(
            self.catalog.load()?.revision == previous,
            "Module settings changed during the registry transfer; refresh again"
        );
        state.apply_revocations();
        state.revision += 1;
        self.catalog.commit(previous, &state)?;
        self.reconcile_runtime(&state)?;
        catalog.save_metadata(
            self.root
                .create_subdir("registries")?
                .create_subdir(registry_id)?
                .path(),
        )?;
        Ok(catalog)
    }
    pub fn approval(&self, package: &Package, urgent: bool) -> Result<Approval> {
        let state = self.catalog.load()?;
        let old = state.installed.get(&package.manifest.id);
        Ok(Approval {
            new_permissions: old.map_or_else(
                || package.manifest.permissions(),
                |old| package.manifest.newly_requested(&old.manifest),
            ),
            new_migrations: package
                .manifest
                .database
                .migrations
                .iter()
                .filter(|p| old.is_none_or(|old| !old.manifest.database.migrations.contains(p)))
                .cloned()
                .collect(),
            urgent,
        })
    }
    pub fn install(
        &self,
        access: &AccessContext,
        catalog: &Catalog,
        artifact: &Artifact,
        approved: bool,
    ) -> Result<()> {
        self.install_selected(access, catalog, artifact, approved, None, None, &|_| Ok(()))
    }
    /// Execute one reviewed package without changing its pin. A replay after crash recovery
    /// reports an already active digest instead of activating it twice.
    pub fn install_reviewed(
        &self,
        access: &AccessContext,
        catalog: &Catalog,
        artifact: &Artifact,
        consent: &Consent,
    ) -> Result<()> {
        self.install_reviewed_progress(access, catalog, artifact, consent, &|_| Ok(()))
    }
    pub fn install_reviewed_progress(
        &self,
        access: &AccessContext,
        catalog: &Catalog,
        artifact: &Artifact,
        consent: &Consent,
        progress: Progress<'_>,
    ) -> Result<()> {
        self.admin(access)?;
        ensure!(
            consent.digest == artifact.digest,
            "The package changed since review"
        );
        {
            let _fence = self
                .fence
                .read()
                .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
            let _disk = self.disk_lock(false)?;
            let state = self.catalog.load()?;
            if state
                .installed
                .get(&artifact.id)
                .is_some_and(|m| m.digest == consent.digest)
            {
                self.check_selection(&state, catalog, artifact, None, None)?;
                return Ok(());
            }
        }
        self.install_selected(
            access,
            catalog,
            artifact,
            true,
            None,
            Some(consent),
            progress,
        )
    }
    // Each argument is a distinct install input; bundling them would only add a one-use struct.
    #[allow(clippy::too_many_arguments)]
    fn install_selected(
        &self,
        access: &AccessContext,
        catalog: &Catalog,
        artifact: &Artifact,
        approved: bool,
        pin_override: Option<Version>,
        consent: Option<&Consent>,
        progress: Progress<'_>,
    ) -> Result<()> {
        self.admin(access)?;
        self.check_selection(
            &self.catalog.load()?,
            catalog,
            artifact,
            pin_override.as_ref(),
            consent,
        )?;
        progress(InstallStage::Downloading)?;
        let bytes = catalog
            .source
            .fetch(
                &format!("packages/{}.mosspkg", artifact.digest),
                artifact.size,
            )
            .context(InstallFailure::Download)?;
        progress(InstallStage::Verifying)?;
        let package = catalog.read_download(artifact, &bytes, &self.moss)?;
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk_lock = self.disk_lock(true)?;
        self.check_selection(
            &self.catalog.load()?,
            catalog,
            artifact,
            pin_override.as_ref(),
            consent,
        )?;
        self.activate(
            access,
            package,
            &bytes,
            &catalog.trust,
            &artifact.publisher_key,
            Activation {
                approved,
                pin_override,
            },
            progress,
        )
    }
    /// Recheck selection after downloading: pins, dependencies, consent and registry trust
    /// can change while network I/O runs without the lifecycle locks.
    fn check_selection(
        &self,
        state: &State,
        catalog: &Catalog,
        artifact: &Artifact,
        pin_override: Option<&Version>,
        consent: Option<&Consent>,
    ) -> Result<()> {
        if let Some(consent) = consent {
            ensure!(
                consent.digest == artifact.digest
                    && consent.previous
                        == state.installed.get(&artifact.id).map(|m| m.digest.clone()),
                "The module changed since its permissions were reviewed"
            );
        }
        let seen = state
            .registries
            .get(&catalog.trust.identity.id)
            .context("Refresh this registry before installing")?;
        catalog.assert_current(seen)?;
        let installed = state
            .installed
            .iter()
            .map(|(k, v)| (k.clone(), v.manifest.version.clone()))
            .collect();
        let pin = state
            .installed
            .get(&artifact.id)
            .and_then(|v| v.pin.as_ref());
        let selected = catalog.select(
            &artifact.id,
            pin_override.or(pin).or(Some(&artifact.version)),
            &self.moss,
            &installed,
            seen,
        )?;
        ensure!(
            selected.digest == artifact.digest,
            "The requested package is not the selected signed version"
        );
        Ok(())
    }
    pub fn import_file(
        &self,
        access: &AccessContext,
        catalog: &Catalog,
        bytes: &[u8],
        signature: &str,
        publisher_key: &str,
        approved: bool,
    ) -> Result<()> {
        self.admin(access)?;
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk_lock = self.disk_lock(true)?;
        let digest = trust::digest(bytes);
        let package = Package::read(bytes, &digest, &self.moss)?;
        catalog
            .trust
            .verify_package(publisher_key, &package.manifest.id, &digest, signature)?;
        let state = self.catalog.load()?;
        let seen = state
            .registries
            .get(&catalog.trust.identity.id)
            .context("Trust and refresh the registry before importing a file")?;
        catalog.assert_current(seen)?;
        ensure!(
            !seen.blocks_package(
                &digest,
                publisher_key,
                &catalog
                    .trust
                    .publisher(publisher_key, &package.manifest.id)?
                    .key
            ),
            "This package or publisher is blocked"
        );
        for (id, range) in &package.manifest.requires {
            ensure!(
                state
                    .installed
                    .get(id)
                    .is_some_and(|m| range.matches(&m.manifest.version)),
                "A required module is missing or incompatible"
            );
        }
        self.activate(
            access,
            package,
            bytes,
            &catalog.trust,
            publisher_key,
            Activation {
                approved,
                pin_override: None,
            },
            &|_| Ok(()),
        )
    }
    pub(crate) fn stage(&self, package: &Package, bytes: &[u8]) -> Result<()> {
        let blob = self.root.subdir("blobs/sha256")?;
        match blob.read(&package.digest) {
            Ok(existing) => ensure!(
                trust::digest(&existing) == package.digest,
                "The cached package has changed"
            ),
            Err(vault::VaultError::NotFound(_)) => blob.write(&package.digest, bytes)?,
            Err(e) => return Err(e.into()),
        }
        let staging = self
            .root
            .subdir("staging")?
            .create_subdir(&uuid::Uuid::new_v4().to_string())?;
        for (path, bytes) in &package.files {
            let parts: Vec<_> = path.split('/').collect();
            let mut dir = staging.clone();
            for part in &parts[..parts.len() - 1] {
                dir = dir.create_subdir(part)?;
            }
            dir.write(parts.last().expect("file"), bytes)?;
        }
        // Windows FlushFileBuffers needs a writable handle. Flush the private
        // staging files before publishing them with the read-only attribute.
        #[cfg(windows)]
        crate::recovery::sync_tree(staging.path())?;
        let destination = self
            .root
            .subdir("installed")?
            .create_subdir(&package.manifest.id)?;
        let final_path = destination
            .path()
            .join(package.manifest.version.to_string());
        if final_path.exists() {
            let active = self
                .catalog
                .load()?
                .installed
                .get(&package.manifest.id)
                .is_some_and(|m| m.manifest.version == package.manifest.version);
            if active {
                for (path, bytes) in &package.files {
                    ensure!(
                        vault::Root::open(&final_path)?.read(path)? == *bytes,
                        "The active package changed on disk"
                    );
                }
                std::fs::remove_dir_all(staging.path())?;
            } else {
                make_writable(&final_path)?;
                std::fs::remove_dir_all(&final_path)?;
                std::fs::rename(staging.path(), &final_path)?;
            }
        } else {
            std::fs::rename(staging.path(), &final_path)?;
        }
        make_readonly(&final_path)?;
        #[cfg(not(windows))]
        crate::recovery::sync_tree(&final_path)?;
        #[cfg(unix)]
        {
            std::fs::File::open(destination.path())?.sync_all()?;
            std::fs::File::open(blob.path())?.sync_all()?;
        }
        Ok(())
    }
    pub fn read_package(&self, digest: &str) -> Result<Package> {
        let package = self.read_package_trusted(digest)?;
        ensure!(
            !package.manifest.id.starts_with("local."),
            "Local package reads need the builder account"
        );
        Ok(package)
    }
    pub(crate) fn read_package_trusted(&self, digest: &str) -> Result<Package> {
        ensure!(trust::valid_digest(digest), "Invalid installed digest");
        let bytes = self.root.subdir("blobs/sha256")?.read(digest)?;
        Package::read(&bytes, digest, &self.moss)
    }
    pub fn pin(&self, access: &AccessContext, id: &str, version: Option<Version>) -> Result<()> {
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk_lock = self.disk_lock(true)?;
        let mut state = self.catalog.load()?;
        let revision = state.revision;
        let installed = state
            .installed
            .get_mut(id)
            .context("This module is not installed")?;
        self.manage(access, installed)?;
        ensure!(
            version
                .as_ref()
                .is_none_or(|v| v == &installed.manifest.version),
            "Install the selected version before pinning it"
        );
        installed.pin = version;
        state.revision += 1;
        self.catalog.commit(revision, &state)
    }
    /// Persist the exact offer declined by an administrator; later digests remain eligible.
    pub fn skip_update(&self, access: &AccessContext, id: &str, digest: &str) -> Result<()> {
        ensure!(trust::valid_digest(digest), "Invalid skipped digest");
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(true)?;
        let mut state = self.catalog.load()?;
        let revision = state.revision;
        let installed = state
            .installed
            .get_mut(id)
            .context("This module is not installed")?;
        self.manage(access, installed)?;
        installed.skipped_digest = Some(digest.into());
        state.revision += 1;
        self.catalog.commit(revision, &state)
    }
    pub fn remove(
        &self,
        access: &AccessContext,
        id: &str,
        delete_data: Option<&str>,
    ) -> Result<()> {
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk_lock = self.disk_lock(true)?;
        self.recover_locked()?;
        let mut state = self.catalog.load()?;
        let revision = state.revision;
        let module = state
            .installed
            .get(id)
            .or_else(|| state.retained.get(id))
            .cloned()
            .context("This module has no installed code or retained data")?;
        self.manage(access, &module)?;
        ensure!(
            module.manifest.removable(),
            "This module is part of Moss and cannot be removed"
        );
        ensure!(
            !state
                .installed
                .values()
                .any(|m| m.manifest.id != id && m.manifest.requires.contains_key(id)),
            "Remove dependent modules first"
        );
        if let Some(typed_name) = delete_data {
            ensure!(
                typed_name == module.manifest.name,
                "Type the module name to delete every account's data"
            );
        }
        self.lifecycle.pause_jobs(id)?;
        let snapshot = if delete_data.is_some() {
            match self.lifecycle.snapshot(id) {
                Ok(snapshot) => Some(snapshot),
                Err(error) => {
                    self.reconcile_module_runtime(id, self.catalog.load()?.installed.get(id))?;
                    return Err(error);
                }
            }
        } else {
            None
        };
        if let Some(snapshot) = &snapshot {
            self.begin_change(id, snapshot, None)?;
        }
        let outcome = (|| -> Result<()> {
            if delete_data.is_some() {
                crate::purge_hooks::purge(id)?;
                self.lifecycle.purge(id)?;
                state.retained.remove(id);
            } else {
                let mut retained = module.clone();
                retained.pin = None;
                state.retained.insert(id.into(), retained);
            }
            state.installed.remove(id);
            state.revision += 1;
            self.catalog.commit(revision, &state)?;
            Ok(())
        })();
        if let Some(snapshot) = &snapshot {
            self.complete_change(id, snapshot, outcome)?;
        } else {
            outcome?;
            self.lifecycle.resume_jobs(id)?;
        }
        match self.root.subdir("installed")?.subdir(id) {
            Ok(path) => {
                make_writable(path.path())?;
                std::fs::remove_dir_all(path.path())?;
            }
            Err(vault::VaultError::NotFound(_)) => (),
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
    /// Return exactly the packages and permission changes a person must review. Consent to
    /// one entry never approves another entry or a different base version.
    pub fn preview_list(
        &self,
        access: &AccessContext,
        list: &ModuleList,
        catalogs: &BTreeMap<String, Catalog>,
    ) -> Result<Vec<ModuleApproval>> {
        self.admin(access)?;
        let state = self.catalog.load()?;
        let installed = state
            .installed
            .iter()
            .map(|(id, m)| (id.clone(), m.manifest.version.clone()))
            .collect();
        let mut preview = Vec::new();
        for item in &list.modules {
            if state.installed.get(&item.id).is_some_and(|m| {
                item.version
                    .as_ref()
                    .is_none_or(|v| v == &m.manifest.version)
            }) {
                continue;
            }
            let catalog = catalogs
                .get(&item.registry)
                .context("The registry is not configured")?;
            let seen = state
                .registries
                .get(&item.registry)
                .context("Refresh the registry first")?;
            catalog.assert_current(seen)?;
            let artifact = catalog.select(
                &item.id,
                item.version.as_ref(),
                &self.moss,
                &installed,
                seen,
            )?;
            let package = catalog.download(artifact, &self.moss)?;
            preview.push(ModuleApproval {
                id: item.id.clone(),
                registry: item.registry.clone(),
                consent: Consent {
                    digest: artifact.digest.clone(),
                    previous: state.installed.get(&item.id).map(|m| m.digest.clone()),
                },
                changes: self.approval(&package, artifact.urgent)?,
            });
        }
        Ok(preview)
    }
    /// Only listed modules are added or pinned. A missing name is never a removal request.
    pub fn apply_list(
        &self,
        access: &AccessContext,
        list: &ModuleList,
        catalogs: &BTreeMap<String, Catalog>,
        approvals: &BTreeMap<String, Consent>,
    ) -> Result<()> {
        self.admin(access)?;
        for item in &list.modules {
            let catalog = catalogs
                .get(&item.registry)
                .context("The module list names an unconfigured registry")?;
            let state = self.catalog.load()?;
            if let Some(module) = state.installed.get(&item.id) {
                match &item.version {
                    None => continue,
                    Some(version) if version == &module.manifest.version => {
                        self.pin(access, &item.id, Some(version.clone()))?;
                        continue;
                    }
                    _ => (),
                }
            }
            let installed = state
                .installed
                .iter()
                .map(|(id, m)| (id.clone(), m.manifest.version.clone()))
                .collect();
            let seen = state
                .registries
                .get(&item.registry)
                .context("Refresh the registry before importing the module list")?;
            let artifact = catalog.select(
                &item.id,
                item.version
                    .as_ref()
                    .or_else(|| state.installed.get(&item.id).and_then(|m| m.pin.as_ref())),
                &self.moss,
                &installed,
                seen,
            )?;
            if state
                .installed
                .get(&item.id)
                .is_none_or(|m| m.digest != artifact.digest)
            {
                let expected = Consent {
                    digest: artifact.digest.clone(),
                    previous: state.installed.get(&item.id).map(|m| m.digest.clone()),
                };
                ensure!(
                    approvals.get(&item.id) == Some(&expected),
                    "Review and approve this module's exact permission changes first"
                );
                self.install_selected(
                    access,
                    catalog,
                    artifact,
                    true,
                    item.version.clone(),
                    Some(&expected),
                    &|_| Ok(()),
                )?;
            }
            if let Some(version) = &item.version {
                self.pin(access, &item.id, Some(version.clone()))?;
            }
        }
        Ok(())
    }
    /// The caller schedules this at start, daily, or on opening the future module screen.
    /// Quiet-time updates narrow permissions only; urgent updates use the same approval gate.
    pub fn update(
        &self,
        access: &AccessContext,
        catalog: &Catalog,
        quiet_time: bool,
    ) -> Result<UpdateReport> {
        self.admin(access)?;
        let state = self.catalog.load()?;
        let mut report = UpdateReport::default();
        let seen = state
            .registries
            .get(&catalog.trust.identity.id)
            .context("Refresh the registry before checking updates")?;
        catalog.assert_current(seen)?;
        let installed = state
            .installed
            .iter()
            .map(|(id, m)| (id.clone(), m.manifest.version.clone()))
            .collect();
        for (id, module) in &state.installed {
            if module.registry != catalog.trust.identity.id
                || module.pin.is_some()
                || module.is_blocked()
            {
                continue;
            }
            let result = (|| -> Result<Option<Approval>> {
                let artifact = catalog.select(id, None, &self.moss, &installed, seen)?;
                if artifact.version <= module.manifest.version
                    || module.skipped_digest.as_deref() == Some(&artifact.digest)
                {
                    return Ok(None);
                }
                let package = catalog.download(artifact, &self.moss)?;
                let approval = self.approval(&package, artifact.urgent)?;
                if approval.required() {
                    return Ok(Some(approval));
                }
                if state.update_policy.automatic && (quiet_time || artifact.urgent) {
                    self.install(access, catalog, artifact, false)?;
                }
                Ok(None)
            })();
            match result {
                Ok(Some(approval)) => report.pending.push((id.clone(), approval)),
                Ok(None) => (),
                Err(error) => {
                    // Preserve the private cause before reducing it to the public failure category.
                    if std::env::var_os("MOSS_TEST_REFRESH_DIAGNOSTICS").is_some() {
                        eprintln!("Module {id} update failed: {error:#}");
                    }
                    report.failures.push((id.clone(), error.to_string()));
                }
            }
        }
        Ok(report)
    }
    /// Hold the same fences as removal while a trusted host operation uses a module's data.
    /// The callback must not call another Installer method.
    pub fn while_installed<T>(&self, id: &str, action: impl FnOnce() -> Result<T>) -> Result<T> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk_lock = self.disk_lock(false)?;
        ensure!(
            self.catalog.load()?.installed.contains_key(id),
            "This module is not installed"
        );
        action()
    }

    pub fn export_list(&self) -> Result<ModuleList> {
        Ok(ModuleList {
            modules: self
                .catalog
                .load()?
                .installed
                .into_iter()
                .filter(|(_, m)| m.local_owner.is_none() && !m.manifest.id.starts_with("local."))
                .map(|(id, m)| ModulePin {
                    id,
                    registry: m.registry,
                    version: m.pin,
                })
                .collect(),
        })
    }
    pub fn data_path(&self) -> PathBuf {
        self.root.path().to_path_buf()
    }
}
fn make_readonly(path: &Path) -> Result<()> {
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            make_readonly(&entry.path())?;
        } else {
            let mut p = entry.metadata()?.permissions();
            p.set_readonly(true);
            std::fs::set_permissions(entry.path(), p)?;
        }
    }
    Ok(())
}
fn make_writable(path: &Path) -> Result<()> {
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            make_writable(&entry.path())?;
        } else {
            let mut p = entry.metadata()?.permissions();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                p.set_mode(0o600);
            }
            #[cfg(not(unix))]
            p.set_readonly(false);
            std::fs::set_permissions(entry.path(), p)?;
        }
    }
    Ok(())
}
