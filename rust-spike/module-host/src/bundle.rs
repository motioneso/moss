//! The release compiles these values into its bootstrap. Never deserialize an allowlist
//! from a downloaded folder. A browser request may only name a module id; the digest, key
//! and signature come from the compiled allowlist and the bytes from the package cache.
use crate::{
    archive::Package,
    install_progress::{InstallStage, Progress},
    store::{Activation, Installer},
    trust,
};
use access_context::AccessContext;
use anyhow::{ensure, Result};

pub struct BundledPackage<'a> {
    pub id: &'a str,
    pub digest: &'a str,
    pub signature: &'a str,
}
impl Installer {
    /// Fresh first-party bootstrap only. Once an index has been observed, all new
    /// installations use normal registry policy, even when bundled bytes are available.
    /// The key, registry and entry must come from the release-compiled allowlist.
    pub fn install_bundled(
        &self,
        access: &AccessContext,
        registry: &str,
        first_party_key: &str,
        entry: &BundledPackage<'_>,
        bytes: &[u8],
    ) -> Result<()> {
        self.install_bundled_with(access, registry, first_party_key, entry, bytes, &|_| Ok(()))
    }

    /// The cached bytes of a compiled bundle entry. They must still match the compiled digest.
    pub fn cached_bundled_bytes(&self, entry: &BundledPackage<'_>) -> Result<Vec<u8>> {
        let blobs = self.root.subdir("blobs/sha256")?;
        let bytes = blobs
            .read(entry.digest)
            .map_err(|_| anyhow::anyhow!("The cached package is missing"))?;
        ensure!(
            trust::digest(&bytes) == entry.digest,
            "The cached package has changed"
        );
        Ok(bytes)
    }

    /// True while this install has never seen a registry. Removing a registry keeps its
    /// history, so a removed registry still closes this door.
    pub fn bundled_install_open(&self, access: &AccessContext) -> Result<bool> {
        self.admin(access)?;
        Ok(self.catalog.load()?.registries.is_empty())
    }

    /// Whether a cached optional module could be installed now. A module whose requirements cannot be met is skipped.
    pub fn bundled_offer(
        &self,
        access: &AccessContext,
        entry: &BundledPackage<'_>,
    ) -> Result<bool> {
        if !self.bundled_install_open(access)? {
            return Ok(false);
        }
        let state = self.catalog.load()?;
        Ok(!state.installed.contains_key(entry.id)
            && !state.retained.contains_key(entry.id)
            && self.cached_bundled_bytes(entry).is_ok())
    }

    /// Reads and checks a cached package for the review screen. Installs nothing.
    pub fn review_cached_bundled(
        &self,
        access: &AccessContext,
        first_party_key: &str,
        entry: &BundledPackage<'_>,
    ) -> Result<Package> {
        self.admin(access)?;
        let bytes = self.cached_bundled_bytes(entry)?;
        let package = Package::read(&bytes, entry.digest, &self.moss)?;
        ensure!(
            package.manifest.id == entry.id && !entry.id.contains('.'),
            "Wrong bundled module"
        );
        trust::verify(first_party_key, entry.digest.as_bytes(), entry.signature)?;
        Ok(package)
    }

    /// Installs a cached optional module with the same checks bootstrap runs. The bytes come
    /// from the package cache and are checked against the compiled digest first.
    pub fn install_cached_bundled(
        &self,
        access: &AccessContext,
        registry: &str,
        first_party_key: &str,
        entry: &BundledPackage<'_>,
        progress: Progress<'_>,
    ) -> Result<()> {
        self.admin(access)?;
        progress(InstallStage::Verifying)?;
        let bytes = self.cached_bundled_bytes(entry)?;
        self.install_bundled_with(access, registry, first_party_key, entry, &bytes, progress)
    }

    fn install_bundled_with(
        &self,
        access: &AccessContext,
        registry: &str,
        first_party_key: &str,
        entry: &BundledPackage<'_>,
        bytes: &[u8],
        progress: Progress<'_>,
    ) -> Result<()> {
        self.admin(access)?;
        let package = Package::read(bytes, entry.digest, &self.moss)?;
        ensure!(
            package.manifest.id == entry.id && !entry.id.contains('.'),
            "Wrong bundled module"
        );
        trust::verify(first_party_key, entry.digest.as_bytes(), entry.signature)?;
        let trust = trust::TrustedRegistry::bundled(registry, first_party_key)?;
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(true)?;
        let state = self.catalog.load()?;
        ensure!(
            state.registries.is_empty(),
            "Use the registry after its first refresh"
        );
        ensure!(
            !state.installed.contains_key(entry.id) && !state.retained.contains_key(entry.id),
            "Bundle bootstrap cannot replace an existing module"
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
            &trust,
            "first-party",
            Activation {
                approved: true,
                pin_override: None,
            },
            progress,
        )
    }
}

impl Installer {
    /// Replaces an installed first-party module with a newer bundled copy and re-pins its key.
    /// The entry, key and registry must come from the release-compiled allowlist. Returns the
    /// installed and new versions, or `None` when nothing applies. Registry, locally signed,
    /// retained and pinned-elsewhere modules are never touched, and a version never goes down.
    pub fn upgrade_bundled(
        &self,
        access: &AccessContext,
        registry: &str,
        first_party_key: &str,
        entry: &BundledPackage<'_>,
        bytes: &[u8],
    ) -> Result<Option<(semver::Version, semver::Version)>> {
        self.admin(access)?;
        let package = Package::read(bytes, entry.digest, &self.moss)?;
        ensure!(
            package.manifest.id == entry.id && !entry.id.contains('.'),
            "Wrong bundled module"
        );
        trust::verify(first_party_key, entry.digest.as_bytes(), entry.signature)?;
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(true)?;
        self.recover_locked()?;
        let state = self.catalog.load()?;
        let Some(old) = state.installed.get(entry.id) else {
            return Ok(None);
        };
        if !state.registries.is_empty()
            || old.local_owner.is_some()
            || old.registry != registry
            || old.publisher_key != "first-party"
            || old.pin.is_some()
            || package.manifest.version <= old.manifest.version
        {
            return Ok(None);
        }
        for (id, range) in &package.manifest.requires {
            ensure!(
                state
                    .installed
                    .get(id)
                    .is_some_and(|m| range.matches(&m.manifest.version)),
                "A required module is missing or incompatible"
            );
        }
        let from = old.manifest.version.clone();
        let to = package.manifest.version.clone();
        self.activate_verified(
            access,
            package,
            bytes,
            crate::activation::Origin {
                publisher_key: "first-party".into(),
                public_key: first_party_key.into(),
                source: registry.into(),
                local_owner: None,
            },
            Activation {
                approved: true,
                pin_override: None,
            },
            &|_| Ok(()),
        )?;
        Ok(Some((from, to)))
    }
}

pub struct BundleItem<'a> {
    pub package: BundledPackage<'a>,
    pub bytes: &'a [u8],
    pub default: bool,
}
/// Values and package bytes are embedded in the stand-in bootstrap executable.
pub struct Bundle<'a> {
    pub registry: &'a str,
    pub first_party_key: &'a str,
    pub packages: &'a [BundleItem<'a>],
}
impl Bundle<'_> {
    /// Native first start only. Persist completion in the same Postgres catalog as activation,
    /// so restarts and app updates never reapply defaults or replace installed versions.
    /// The caller serializes this with other instance installers.
    pub fn bootstrap_once(&self, installer: &Installer, access: &AccessContext) -> Result<()> {
        installer.admin(access)?;
        let state = installer.catalog.load()?;
        if state.bundled_bootstrap_complete || !state.registries.is_empty() {
            return Ok(());
        }
        ensure!(
            !self.packages.is_empty(),
            "The native module bundle is missing"
        );
        self.bootstrap(installer, access)?;
        let _fence = installer
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = installer.disk_lock(true)?;
        let mut state = installer.catalog.load()?;
        let expected = state.revision;
        state.bundled_bootstrap_complete = true;
        state.revision += 1;
        installer.catalog.commit(expected, &state)
    }

    /// Whether `id` is a bundled module that is not installed by default.
    pub fn is_optional(&self, id: &str) -> bool {
        self.packages
            .iter()
            .any(|item| !item.default && item.package.id == id)
    }

    /// Installs the cached optional modules named in `wanted` that are not installed yet, for a
    /// moved install whose old modules were active. Names that are not bundled optional
    /// modules are ignored. Nothing installs once a registry has been seen. Returns the ids
    /// installed now.
    pub fn install_optional(
        &self,
        installer: &Installer,
        access: &AccessContext,
        wanted: &[String],
    ) -> Result<Vec<String>> {
        installer.admin(access)?;
        let mut pending: Vec<&BundleItem<'_>> = self
            .packages
            .iter()
            .filter(|item| !item.default && wanted.iter().any(|id| id == item.package.id))
            .collect();
        let mut done = Vec::new();
        while !pending.is_empty() {
            let state = installer.catalog.load()?;
            if !state.registries.is_empty() {
                break;
            }
            pending.retain(|item| {
                !state.installed.contains_key(item.package.id)
                    && !state.retained.contains_key(item.package.id)
            });
            if pending.is_empty() {
                break;
            }
            // A module goes in once everything it requires is installed.
            let Some(at) = pending.iter().position(|item| {
                Package::read(item.bytes, item.package.digest, &installer.moss)
                    .map(|p| {
                        p.manifest.requires.iter().all(|(id, range)| {
                            state
                                .installed
                                .get(id)
                                .is_some_and(|m| range.matches(&m.manifest.version))
                        })
                    })
                    .unwrap_or(false)
            }) else {
                // The rest need something that is not installed and cannot be; the caller reports them.
                break;
            };
            let item = pending.remove(at);
            installer.install_cached_bundled(
                access,
                self.registry,
                self.first_party_key,
                &item.package,
                &|_| Ok(()),
            )?;
            done.push(item.package.id.to_owned());
        }
        Ok(done)
    }

    /// True when some installed first-party module has a newer bundled copy that
    /// `upgrade_installed` would try. Unpacks a package only when its digest differs.
    pub fn has_upgrades(&self, state: &crate::store::State) -> bool {
        state.registries.is_empty()
            && self.packages.iter().any(|item| {
                state.installed.get(item.package.id).is_some_and(|old| {
                    old.local_owner.is_none()
                        && old.registry == self.registry
                        && old.publisher_key == "first-party"
                        && old.pin.is_none()
                        && old.digest != item.package.digest
                        && Package::read_for_review(item.bytes, item.package.digest)
                            .is_ok_and(|p| p.manifest.version > old.manifest.version)
                })
            })
    }

    /// Upgrades installed first-party modules to their newer bundled copies, a module's
    /// dependencies first. Each module is tried once. A failure leaves that module on its old
    /// version and is logged by id only. Returns the upgrades as (id, from, to).
    pub fn upgrade_installed(
        &self,
        installer: &Installer,
        access: &AccessContext,
    ) -> Vec<(String, semver::Version, semver::Version)> {
        let mut pending: Vec<(&BundleItem<'_>, Vec<String>)> = self
            .packages
            .iter()
            .map(|item| {
                let requires = Package::read_for_review(item.bytes, item.package.digest)
                    .map(|package| package.manifest.requires.keys().cloned().collect())
                    .unwrap_or_default();
                (item, requires)
            })
            .collect();
        let mut done = Vec::new();
        while !pending.is_empty() {
            let next = pending
                .iter()
                .position(|(_, requires)| {
                    !requires
                        .iter()
                        .any(|id| pending.iter().any(|(other, _)| other.package.id == id))
                })
                .unwrap_or(0);
            let (item, _) = pending.remove(next);
            match installer.upgrade_bundled(
                access,
                self.registry,
                self.first_party_key,
                &item.package,
                item.bytes,
            ) {
                Ok(Some((from, to))) => {
                    eprintln!(
                        "Module upgraded from the app: {} {from} -> {to}",
                        item.package.id
                    );
                    done.push((item.package.id.to_owned(), from, to));
                }
                Ok(None) => {}
                Err(_) => eprintln!(
                    "Module upgrade from the app failed; the old version keeps running: {}",
                    item.package.id
                ),
            }
        }
        done
    }

    pub fn bootstrap(&self, installer: &Installer, access: &AccessContext) -> Result<()> {
        use std::collections::{BTreeMap, BTreeSet};
        installer.admin(access)?;
        let mut packages = BTreeMap::new();
        // Validate every package, including optional ones, before writing any bytes.
        for item in self.packages {
            let package = Package::read(item.bytes, item.package.digest, &installer.moss)?;
            ensure!(
                package.manifest.id == item.package.id && !item.package.id.contains('.'),
                "Wrong bundled module"
            );
            trust::verify(
                self.first_party_key,
                item.package.digest.as_bytes(),
                item.package.signature,
            )?;
            crate::sql::check(&package, &installer.inventory)?;
            ensure!(
                packages.insert(item.package.id, (item, package)).is_none(),
                "Repeated bundled module"
            );
        }
        // Check every module's code at once. Compiling is the slow part of a first start.
        let checks: Vec<_> = packages.values().map(|(_, package)| package).collect();
        crate::warmup::run_parallel(checks.len(), crate::warmup::threads(), |at| {
            match checks[at].files.get("code/module.wasm") {
                Some(wasm) => installer.host.validate(wasm, &checks[at].manifest),
                None => Ok(()),
            }
        })?;
        let mut ordered = Vec::new();
        let mut available = BTreeMap::new();
        let mut remaining: BTreeSet<_> = packages
            .iter()
            .filter(|(_, (item, _))| item.default)
            .map(|(id, _)| *id)
            .collect();
        while !remaining.is_empty() {
            let id = remaining.iter().copied().find(|id| {
                packages[id].1.manifest.requires.iter().all(|(dep, range)| {
                    available
                        .get(dep.as_str())
                        .is_some_and(|v| range.matches(v))
                })
            });
            let id = id.ok_or_else(|| {
                anyhow::anyhow!("Default bundle dependencies are missing, incompatible or cyclic")
            })?;
            remaining.remove(id);
            available.insert(id, packages[id].1.manifest.version.clone());
            ordered.push(id);
        }
        {
            let _fence = installer
                .fence
                .write()
                .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
            let _disk = installer.disk_lock(true)?;
            let state = installer.catalog.load()?;
            ensure!(
                state.registries.is_empty(),
                "Use the registry after its first refresh"
            );
            let blobs = installer.root.subdir("blobs/sha256")?;
            for (item, _) in packages.values() {
                match blobs.read(item.package.digest) {
                    Ok(bytes) => ensure!(
                        trust::digest(&bytes) == item.package.digest,
                        "The cached package has changed"
                    ),
                    Err(vault::VaultError::NotFound(_)) => {
                        blobs.write(item.package.digest, item.bytes)?
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        for id in ordered {
            let item = packages[id].0;
            // Resume an interrupted bootstrap only when that exact compiled digest is active.
            if installer
                .catalog
                .load()?
                .installed
                .get(id)
                .is_some_and(|old| {
                    old.digest == item.package.digest
                        && old.publisher_public_key == self.first_party_key
                })
            {
                continue;
            }
            installer.install_bundled(
                access,
                self.registry,
                self.first_party_key,
                &item.package,
                item.bytes,
            )?;
        }
        Ok(())
    }
}

use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleEntry {
    pub id: String,
    pub version: semver::Version,
    pub digest: String,
    pub publisher_key: String,
    pub signature: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleManifest {
    pub registry: String,
    pub index_digest: String,
    pub serial: u64,
    pub signing_key: String,
    pub default: Vec<BundleEntry>,
    pub optional: Vec<BundleEntry>,
}
