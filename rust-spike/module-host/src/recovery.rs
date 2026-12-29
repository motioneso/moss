//! Write-ahead lifecycle journal. A committed catalog revision is the activation boundary.
//! Recovery is repeatable: snapshots are copied, never consumed, until their retention ends.
use crate::store::{Installed, Installer, State};
use access_context::AccessContext;
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    pub module: String,
    pub id: String,
    pub created: DateTime<Utc>,
    pub expires: DateTime<Utc>,
    pub reason: String,
    pub previous: Option<Installed>,
}
#[derive(Serialize, Deserialize)]
struct Journal {
    module: String,
    snapshot: String,
    before: State,
    target: Option<String>,
}
impl Journal {
    /// Whether the saved catalog holds this change.
    fn committed(&self, current: &State) -> bool {
        current.revision == self.before.revision + 1
            && match &self.target {
                Some(digest) => current
                    .installed
                    .get(&self.module)
                    .is_some_and(|m| &m.digest == digest),
                None => {
                    !current.installed.contains_key(&self.module)
                        && !current.retained.contains_key(&self.module)
                }
            }
    }
}
impl Installer {
    /// The caller holds the startup disk fence; no guest or worker can run yet.
    pub(crate) fn apply_cached_revocations(&self) -> Result<()> {
        let mut state = self.catalog.load()?;
        let revision = state.revision;
        if state.apply_revocations() {
            state.revision += 1;
            self.catalog.commit(revision, &state)?;
        }
        self.reconcile_runtime(&state)
    }

    /// Pauses jobs, takes a snapshot and opens the journal. No data has changed when a step
    /// fails, so the module goes back to its saved state.
    pub(crate) fn open_change(&self, id: &str, target: Option<String>) -> Result<()> {
        ensure!(
            !self.root.path().join("operation.json").exists(),
            "A module change needs recovery first"
        );
        let opened = (|| {
            self.lifecycle.pause_jobs(id)?;
            let snapshot = self.lifecycle.snapshot(id)?;
            self.begin_change(id, &snapshot, target)
        })();
        opened.map_err(|error: anyhow::Error| {
            let resumed = self.clear_journal().and_then(|()| {
                self.reconcile_module_runtime(id, self.catalog.load()?.installed.get(id))
            });
            match resumed {
                Ok(()) => error,
                Err(resume) => {
                    error.context(format!("Resuming the queue remains pending: {resume}"))
                }
            }
        })
    }

    fn begin_change(&self, id: &str, snapshot: &str, target: Option<String>) -> Result<()> {
        // A late save from an earlier change must land before this revision is recorded.
        let before = self.catalog.load_settled()?;
        let now = Utc::now();
        let meta = Snapshot {
            module: id.into(),
            id: snapshot.into(),
            created: now,
            expires: now + Duration::days(30),
            reason: if target.is_some() {
                "upgrade"
            } else {
                "delete-data"
            }
            .into(),
            previous: before
                .installed
                .get(id)
                .or_else(|| before.retained.get(id))
                .cloned(),
        };
        self.root
            .subdir("snapshots")?
            .subdir(id)?
            .subdir(snapshot)?
            .write("snapshot.json", &serde_json::to_vec(&meta)?)?;
        sync_tree(
            self.root
                .subdir("snapshots")?
                .subdir(id)?
                .subdir(snapshot)?
                .path(),
        )?;
        sync_directory(self.root.subdir("snapshots")?.subdir(id)?.path())?;
        sync_directory(self.root.subdir("snapshots")?.path())?;
        self.root.write(
            "operation.json",
            &serde_json::to_vec(&Journal {
                module: id.into(),
                snapshot: snapshot.into(),
                before,
                target,
            })?,
        )?;
        sync_directory(self.root.path())
    }
    /// Ends an open change. An error can arrive after the catalog saved the change, so the
    /// catalog decides whether the change stands or the snapshot returns.
    pub(crate) fn complete_change(&self, id: &str, result: Result<()>) -> Result<()> {
        let Err(error) = result else {
            self.reconcile_module_runtime(id, self.catalog.load()?.installed.get(id))
                .context("Resuming the queue remains pending")?;
            return self.clear_journal();
        };
        match self.settle_journal() {
            Ok(Some(true)) => Ok(()),
            Ok(_) => Err(error),

            // The open journal keeps calls and jobs fenced until recovery succeeds.
            Err(pending) => Err(anyhow::anyhow!(
                "Module change failed: {error}; Recovery remains pending: {pending}"
            )),
        }
    }

    /// Ends a removal which keeps its data. It has no snapshot, so only the catalog can have
    /// changed.
    pub(crate) fn complete_removal(&self, id: &str, before: u64, result: Result<()>) -> Result<()> {
        let Err(error) = result else {
            return self.lifecycle.resume_jobs(id);
        };
        let settled = self.catalog.load_settled().and_then(|state| {
            self.reconcile_module_runtime(id, state.installed.get(id))?;
            Ok(state)
        });
        match settled {
            Ok(state)
                if state.revision == before + 1
                    && !state.installed.contains_key(id)
                    && state.retained.contains_key(id) =>
            {
                Ok(())
            }
            Ok(_) => Err(error),
            Err(resume) => {
                Err(error.context(format!("Resuming the queue remains pending: {resume}")))
            }
        }
    }
    fn clear_journal(&self) -> Result<()> {
        let path = self.root.path().join("operation.json");
        if path.exists() {
            std::fs::remove_file(path)?;
            sync_directory(self.root.path())?;
        }
        Ok(())
    }
    /// Called under the data-folder lock before startup accepts any guest calls.
    pub(crate) fn recover_locked(&self) -> Result<()> {
        self.settle_journal().map(drop)
    }
    /// Settles an open journal from the saved catalog. Returns whether the change committed,
    /// or `None` without a journal. Data stays untouched while the catalog cannot answer.
    fn settle_journal(&self) -> Result<Option<bool>> {
        let bytes = match self.root.read("operation.json") {
            Ok(bytes) => bytes,
            Err(vault::VaultError::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let journal: Journal = serde_json::from_slice(&bytes)?;
        ensure!(
            crate::manifest::package_identifier(&journal.module)
                && uuid::Uuid::parse_str(&journal.snapshot).is_ok(),
            "Invalid lifecycle journal"
        );
        let current = self.catalog.load_settled()?;
        let committed = journal.committed(&current);
        ensure!(
            committed || current.revision == journal.before.revision,
            "The catalog changed while recovery was pending; keep this module fenced"
        );
        self.lifecycle.pause_jobs(&journal.module)?;
        if !committed {
            self.lifecycle.restore(&journal.module, &journal.snapshot)?;
        }
        self.reconcile_module_runtime(&journal.module, current.installed.get(&journal.module))?;
        self.clear_journal()?;
        Ok(Some(committed))
    }
    /// Finish recovery before a service reports a failed change. Leave the journal intact
    /// when recovery is still unavailable so the next trusted child can try again.
    pub fn recover_lifecycle(&self) -> Result<()> {
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.change_lock()?;
        self.reconcile_runtime(&self.catalog.load()?)
    }
    /// Configuration metadata for the lifecycle service. Private local activations still
    /// require their builder; instance administrator status never overrides that ownership.
    pub fn lifecycle_status(
        &self,
        access: &AccessContext,
        id: &str,
    ) -> Result<(u64, bool, Option<Installed>)> {
        let state = self.catalog.load()?;
        let module = state
            .installed
            .get(id)
            .or_else(|| state.retained.get(id))
            .cloned();
        if let Some(module) = &module {
            self.manage(access, module)?;
        } else {
            self.admin(access)?;
        }
        Ok((state.revision, state.installed.contains_key(id), module))
    }
    /// Resolve only host-owned metadata, including an expired snapshot's small tombstone.
    pub fn snapshot_for_restore(
        &self,
        access: &AccessContext,
        module: &str,
        id: &str,
    ) -> Result<Snapshot> {
        ensure!(
            crate::manifest::package_identifier(module) && uuid::Uuid::parse_str(id).is_ok(),
            "Invalid snapshot identity"
        );
        if module.starts_with("local.") {
            ensure!(
                module.starts_with(&format!("local.{}.", access.actor_user_id())),
                "Module is unavailable for this account"
            );
        } else {
            self.admin(access)?;
        }
        let snapshot = match self
            .snapshots_internal()?
            .into_iter()
            .find(|s| s.module == module && s.id == id)
        {
            Some(snapshot) => snapshot,
            None => {
                let bytes = self
                    .root
                    .create_subdir("expired-snapshots")?
                    .read(&format!("{id}.json"))
                    .map_err(|_| anyhow::anyhow!("The snapshot is unavailable"))?;
                serde_json::from_slice::<Snapshot>(&bytes)?
            }
        };
        ensure!(
            snapshot.module == module && snapshot.id == id,
            "The snapshot is unavailable"
        );
        ensure!(snapshot.expires > Utc::now(), "The snapshot has expired");
        Ok(snapshot)
    }
    pub fn snapshots(&self, access: &AccessContext) -> Result<Vec<Snapshot>> {
        let admin = self.lifecycle.is_admin(access)?;
        Ok(self
            .snapshots_internal()?
            .into_iter()
            .filter(|s| {
                if s.module.starts_with("local.") {
                    s.module
                        .starts_with(&format!("local.{}.", access.actor_user_id()))
                } else {
                    admin
                }
            })
            .collect())
    }
    /// Read-only result projection after an attempted data change. A pending recovery
    /// journal must never be presented as a completed restore.
    pub fn completed_recovery_version(
        &self,
        access: &AccessContext,
        id: &str,
        digest: &str,
    ) -> Result<Option<String>> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        match self.root.read("operation.json") {
            Err(vault::VaultError::NotFound(_)) => {}
            Ok(_) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let (_, installed, current) = self.lifecycle_status(access, id)?;
        Ok(current
            .filter(|m| installed && m.digest == digest)
            .map(|m| m.manifest.version.to_string()))
    }
    /// Management history includes metadata-only expiry tombstones so the selector can
    /// explain a saved snapshot link after its retained data has been discarded.
    pub fn snapshot_history(&self, access: &AccessContext) -> Result<Vec<Snapshot>> {
        let mut snapshots = self.snapshots(access)?;
        let admin = self.lifecycle.is_admin(access)?;
        let root = match self.root.subdir("expired-snapshots") {
            Ok(root) => root,
            Err(vault::VaultError::NotFound(_)) => return Ok(snapshots),
            Err(error) => return Err(error.into()),
        };
        for entry in root.list("")? {
            let snapshot: Snapshot = serde_json::from_slice(&root.read(&entry.name)?)?;
            ensure!(
                entry.name == format!("{}.json", snapshot.id)
                    && uuid::Uuid::parse_str(&snapshot.id).is_ok()
                    && crate::manifest::package_identifier(&snapshot.module),
                "Invalid expired snapshot identity"
            );
            let visible = if snapshot.module.starts_with("local.") {
                snapshot
                    .module
                    .starts_with(&format!("local.{}.", access.actor_user_id()))
            } else {
                admin
            };
            if visible && !snapshots.iter().any(|s| s.id == snapshot.id) {
                snapshots.push(snapshot);
            }
        }
        Ok(snapshots)
    }
    fn snapshots_internal(&self) -> Result<Vec<Snapshot>> {
        let mut snapshots = Vec::new();
        let root = self.root.subdir("snapshots")?;
        for module in root.list("")? {
            ensure!(
                module.kind == vault::EntryKind::Dir
                    && crate::manifest::package_identifier(&module.name),
                "Invalid snapshot module folder"
            );
            let module_root = root.subdir(&module.name)?;
            for entry in module_root.list("")? {
                ensure!(
                    entry.kind == vault::EntryKind::Dir
                        && uuid::Uuid::parse_str(&entry.name).is_ok(),
                    "Invalid snapshot folder"
                );
                let folder = module_root.subdir(&entry.name)?;
                match folder.read("snapshot.json") {
                    Ok(bytes) => {
                        let snapshot: Snapshot = serde_json::from_slice(&bytes)?;
                        ensure!(
                            snapshot.module == module.name && snapshot.id == entry.name,
                            "Snapshot identity mismatch"
                        );
                        snapshots.push(snapshot);
                    }
                    // An interrupted snapshot before journaling changed no live data. It is
                    // discarded on startup, including any incomplete database snapshot schema.
                    Err(vault::VaultError::NotFound(_)) => {
                        self.lifecycle.discard_snapshot(&module.name, &entry.name)?
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        snapshots.sort_by_key(|s| s.created);
        Ok(snapshots)
    }
    pub(crate) fn cleanup_snapshots(&self, now: DateTime<Utc>) -> Result<()> {
        ensure!(
            !self.root.path().join("operation.json").exists(),
            "Do not expire snapshots during recovery"
        );
        for snapshot in self.snapshots_internal()? {
            if snapshot.expires <= now {
                // Save the expiry reason before deleting data, so a restart can still explain
                // a refused restore. The tombstone contains no previous module or saved rows.
                let mut tombstone = snapshot.clone();
                tombstone.previous = None;
                let expired = self.root.create_subdir("expired-snapshots")?;
                expired.write(
                    &format!("{}.json", snapshot.id),
                    &serde_json::to_vec(&tombstone)?,
                )?;
                sync_directory(expired.path())?;
                sync_directory(self.root.path())?;
                self.lifecycle
                    .discard_snapshot(&snapshot.module, &snapshot.id)?;
            }
        }
        Ok(())
    }
    pub fn expire_snapshots(&self, access: &AccessContext, now: DateTime<Utc>) -> Result<()> {
        self.admin(access)?;
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(true)?;
        self.cleanup_snapshots(now)
    }
    /// Restoring replaces all accounts' data for this module. Callers must show that loss
    /// explicitly; typing the name is separate from acknowledging intervening writes are lost.
    pub fn restore_snapshot(
        &self,
        access: &AccessContext,
        snapshot: &Snapshot,
        typed_name: &str,
        acknowledge_data_loss: bool,
    ) -> Result<()> {
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.change_lock()?;
        let stored = self.snapshot_for_restore(access, &snapshot.module, &snapshot.id)?;
        let mut module = stored
            .previous
            .context("This snapshot contains no previous module data")?;
        self.manage(access, &module)?;
        ensure!(
            typed_name == module.manifest.name && acknowledge_data_loss,
            "Confirm the module name and that newer writes will be lost"
        );
        let mut state = self.catalog.load()?;
        let revision = state.revision;
        if let Some(current) = state
            .installed
            .get(&snapshot.module)
            .or_else(|| state.retained.get(&snapshot.module))
        {
            module.disabled = current.disabled.clone();
        }
        self.open_change(&snapshot.module, Some(module.digest.clone()))?;
        let outcome = (|| {
            self.lifecycle.restore(&snapshot.module, &snapshot.id)?;
            let package = self.read_package_trusted(&module.digest)?;
            let bytes = self.root.subdir("blobs/sha256")?.read(&module.digest)?;
            self.stage(&package, &bytes)?;
            state.retained.remove(&snapshot.module);
            state.installed.insert(snapshot.module.clone(), module);
            state.apply_revocations();
            state.revision += 1;
            self.catalog.commit(revision, &state)
        })();
        self.complete_change(&snapshot.module, outcome)
    }
}
pub(crate) fn sync_tree(path: &std::path::Path) -> Result<()> {
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(!kind.is_symlink(), "Cannot sync a linked module folder");
        if kind.is_dir() {
            sync_tree(&entry.path())?;
        } else {
            std::fs::OpenOptions::new()
                .read(true)
                .write(cfg!(windows))
                .open(entry.path())?
                .sync_all()?;
        }
    }
    sync_directory(path)
}
fn sync_directory(path: &std::path::Path) -> Result<()> {
    #[cfg(unix)]
    std::fs::File::open(path)?.sync_all()?;
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lifecycle::FileLifecycle,
        local::LocalPorts,
        runtime::{Host, Limits},
        sql::LegacyInventory,
        store::{CatalogStore, Lifecycle},
    };
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Memory(Mutex<State>);
    impl CatalogStore for Memory {
        fn load(&self) -> Result<State> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn commit(&self, expected: u64, next: &State) -> Result<()> {
            let mut s = self.0.lock().unwrap();
            ensure!(s.revision == expected, "Stale state");
            *s = next.clone();
            Ok(())
        }
    }
    #[test]
    fn startup_recovers_uncommitted_changes_but_keeps_committed_purge_and_expires_snapshots() {
        let data = tempfile::tempdir().unwrap();
        let actor = uuid::Uuid::new_v4();
        let access = AccessContext::new(actor, "recovery");
        let catalog = Arc::new(Memory::default());
        let lifecycle = Arc::new(FileLifecycle::new(data.path(), [actor].into()).unwrap());
        let open = || {
            Installer::new(
                data.path(),
                catalog.clone(),
                lifecycle.clone(),
                Host::new(Limits::default()).unwrap(),
                Arc::new(LocalPorts::new(data.path()).unwrap()),
                "0.1.0".parse().unwrap(),
                LegacyInventory::default(),
            )
            .unwrap()
        };
        let installer = open();
        let files = vault::Root::create(&data.path().join("modules/files/sample.data")).unwrap();
        files.write("account.json", b"before").unwrap();
        let snapshot = lifecycle.snapshot("sample.data").unwrap();
        installer
            .begin_change("sample.data", &snapshot, Some("a".repeat(64)))
            .unwrap();
        files
            .write("account.json", b"interrupted migration")
            .unwrap();
        drop(installer);
        let installer = open();
        assert_eq!(files.read("account.json").unwrap(), b"before");
        assert!(!data.path().join("modules/operation.json").exists());
        let interrupted = lifecycle.snapshot("sample.data").unwrap();
        installer
            .begin_change("sample.data", &interrupted, Some("b".repeat(64)))
            .unwrap();
        files
            .write("account.json", b"another interrupted install")
            .unwrap();
        // Even an absent catalog entry must not make removal skip pending recovery.
        assert!(installer.remove(&access, "sample.data", None).is_err());
        assert!(!data.path().join("modules/operation.json").exists());
        assert_eq!(files.read("account.json").unwrap(), b"before");
        let snapshot = lifecycle.snapshot("sample.data").unwrap();
        installer
            .begin_change("sample.data", &snapshot, None)
            .unwrap();
        lifecycle.purge("sample.data").unwrap();
        let mut committed = catalog.load().unwrap();
        committed.revision += 1;
        catalog.commit(0, &committed).unwrap();
        drop(installer);
        let installer = open();
        assert!(!data.path().join("modules/files/sample.data").exists());
        assert_eq!(installer.snapshots(&access).unwrap().len(), 3);
        installer
            .expire_snapshots(&access, Utc::now() + Duration::days(31))
            .unwrap();
        assert!(installer.snapshots(&access).unwrap().is_empty());
    }
}
