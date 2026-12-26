mod common;
use access_context::AccessContext;
use anyhow::{ensure, Result};
use moss_module_host::{
    bundle::{Bundle, BundleItem, BundledPackage},
    lifecycle::FileLifecycle,
    local::LocalPorts,
    runtime::{Host, Limits},
    sql::LegacyInventory,
    store::{CatalogStore, Installer, State},
    trust,
};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Memory(Mutex<State>);
impl CatalogStore for Memory {
    fn load(&self) -> Result<State> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn commit(&self, expected: u64, next: &State) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        ensure!(state.revision == expected, "Stale catalog");
        *state = next.clone();
        Ok(())
    }
}

struct Built {
    id: String,
    digest: String,
    signature: String,
    bytes: Vec<u8>,
}
fn build(id: &str, version: &str, key: &ring::signature::Ed25519KeyPair) -> Built {
    build_requiring(id, version, key, &[])
}
fn build_requiring(
    id: &str,
    version: &str,
    key: &ring::signature::Ed25519KeyPair,
    requires: &[(&str, &str)],
) -> Built {
    let mut manifest = common::manifest(version);
    manifest.id = id.into();
    for (module, req) in requires {
        manifest
            .requires
            .insert((*module).into(), req.parse().unwrap());
    }
    let bytes = moss_module_host::archive::pack(&common::files(&manifest)).unwrap();
    let digest = trust::digest(&bytes);
    let signature = common::Keys::sign(key, digest.as_bytes());
    Built {
        id: id.into(),
        digest,
        signature,
        bytes,
    }
}
impl Built {
    fn entry(&self) -> BundledPackage<'_> {
        BundledPackage {
            id: &self.id,
            digest: &self.digest,
            signature: &self.signature,
        }
    }
}

struct Rig {
    _data: tempfile::TempDir,
    state: Arc<Memory>,
    installer: Installer,
    access: AccessContext,
}
fn rig() -> Rig {
    let data = tempfile::tempdir().unwrap();
    let actor = uuid::Uuid::new_v4();
    let state = Arc::new(Memory::default());
    let installer = Installer::new(
        data.path(),
        state.clone(),
        Arc::new(FileLifecycle::new(data.path(), BTreeSet::from([actor])).unwrap()),
        Host::new(Limits::default()).unwrap(),
        Arc::new(LocalPorts::new(data.path()).unwrap()),
        "0.1.0".parse().unwrap(),
        LegacyInventory::default(),
    )
    .unwrap();
    Rig {
        _data: data,
        state,
        installer,
        access: AccessContext::new(actor, "bundle"),
    }
}
/// Installs `id` at `version` from an older bundle signed with `old_key`.
fn install_old(rig: &Rig, id: &str, version: &str, old_key: &ring::signature::Ed25519KeyPair) {
    let old = build(id, version, old_key);
    rig.installer
        .install_bundled(
            &rig.access,
            "moss",
            &common::Keys::public(old_key),
            &old.entry(),
            &old.bytes,
        )
        .unwrap();
}
fn upgrade_with(rig: &Rig, new: &Built, key: &ring::signature::Ed25519KeyPair) -> usize {
    upgrade_all(rig, &[new], key).len()
}
fn upgrade_all(
    rig: &Rig,
    all: &[&Built],
    key: &ring::signature::Ed25519KeyPair,
) -> Vec<(String, semver::Version, semver::Version)> {
    let items: Vec<BundleItem<'_>> = all
        .iter()
        .map(|new| BundleItem {
            package: new.entry(),
            bytes: &new.bytes,
            default: true,
        })
        .collect();
    let public = common::Keys::public(key);
    let bundle = Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    };
    bundle.upgrade_installed(&rig.installer, &rig.access)
}
/// Calls the single-module upgrade directly so an `Err` cannot pass for a no-op.
fn upgrade_direct(
    rig: &Rig,
    new: &Built,
    key: &ring::signature::Ed25519KeyPair,
) -> Result<Option<(semver::Version, semver::Version)>> {
    rig.installer.upgrade_bundled(
        &rig.access,
        "moss",
        &common::Keys::public(key),
        &new.entry(),
        &new.bytes,
    )
}
fn has_upgrades(rig: &Rig, new: &Built, key: &ring::signature::Ed25519KeyPair) -> bool {
    let items = [BundleItem {
        package: new.entry(),
        bytes: &new.bytes,
        default: true,
    }];
    let public = common::Keys::public(key);
    let bundle = Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    };
    bundle.has_upgrades(&rig.state.load().unwrap())
}
fn set(rig: &Rig, edit: impl FnOnce(&mut State)) {
    let mut state = rig.state.load().unwrap();
    edit(&mut state);
    state.revision += 1;
    *rig.state.0.lock().unwrap() = state;
}

#[test]
fn newer_bundled_copy_replaces_the_installed_one_and_repins_its_key() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.0.0", &old_keys.publisher);
    let new = build("tasks", "1.1.0", &new_keys.publisher);
    assert_eq!(upgrade_with(&rig, &new, &new_keys.publisher), 1);
    let state = rig.state.load().unwrap();
    let now = &state.installed["tasks"];
    assert_eq!(now.manifest.version.to_string(), "1.1.0");
    assert_eq!(now.digest, new.digest);
    assert_eq!(
        now.publisher_public_key,
        common::Keys::public(&new_keys.publisher)
    );
    assert!(now.local_owner.is_none());
}

#[test]
fn same_or_older_bundled_copy_changes_nothing() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.1.0", &old_keys.publisher);
    let before = rig.state.load().unwrap();
    for version in ["1.1.0", "1.0.0"] {
        let other = build("tasks", version, &new_keys.publisher);
        assert!(upgrade_direct(&rig, &other, &new_keys.publisher)
            .unwrap()
            .is_none());
        assert_eq!(upgrade_with(&rig, &other, &new_keys.publisher), 0);
    }
    let after = rig.state.load().unwrap();
    assert_eq!(after.revision, before.revision);
    assert_eq!(
        after.installed["tasks"].manifest.version.to_string(),
        "1.1.0"
    );
}

#[test]
fn locally_signed_and_registry_modules_are_never_replaced() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.0.0", &old_keys.publisher);
    let new = build("tasks", "1.1.0", &new_keys.publisher);

    // A local owner marks the module as locally signed.
    let mut state = rig.state.load().unwrap();
    state.installed.get_mut("tasks").unwrap().local_owner = Some(uuid::Uuid::new_v4());
    state.revision += 1;
    *rig.state.0.lock().unwrap() = state;
    assert!(upgrade_direct(&rig, &new, &new_keys.publisher)
        .unwrap()
        .is_none());
    assert!(!has_upgrades(&rig, &new, &new_keys.publisher));
    assert_eq!(upgrade_with(&rig, &new, &new_keys.publisher), 0);

    // A module that came from another source is left alone.
    let mut state = rig.state.load().unwrap();
    let module = state.installed.get_mut("tasks").unwrap();
    module.local_owner = None;
    module.registry = "someone-else".into();
    *rig.state.0.lock().unwrap() = state;
    assert!(upgrade_direct(&rig, &new, &new_keys.publisher)
        .unwrap()
        .is_none());
    assert!(!has_upgrades(&rig, &new, &new_keys.publisher));
    assert_eq!(upgrade_with(&rig, &new, &new_keys.publisher), 0);

    // Once any registry has been seen, the bundle no longer upgrades anything.
    let mut state = rig.state.load().unwrap();
    state.installed.get_mut("tasks").unwrap().registry = "moss".into();
    state.registries.insert("sample".into(), Default::default());
    *rig.state.0.lock().unwrap() = state;
    assert!(upgrade_direct(&rig, &new, &new_keys.publisher)
        .unwrap()
        .is_none());
    assert!(!has_upgrades(&rig, &new, &new_keys.publisher));
    assert_eq!(upgrade_with(&rig, &new, &new_keys.publisher), 0);
    assert_eq!(
        rig.state.load().unwrap().installed["tasks"]
            .manifest
            .version
            .to_string(),
        "1.0.0"
    );
}

#[test]
fn a_bundled_copy_with_a_bad_signature_keeps_the_old_version() {
    let (old_keys, new_keys, other_keys) = (
        common::Keys::new(),
        common::Keys::new(),
        common::Keys::new(),
    );
    let rig = rig();
    install_old(&rig, "tasks", "1.0.0", &old_keys.publisher);
    let new = build("tasks", "1.1.0", &other_keys.publisher);
    assert!(upgrade_direct(&rig, &new, &new_keys.publisher).is_err());
    assert_eq!(upgrade_with(&rig, &new, &new_keys.publisher), 0);
    assert_eq!(
        rig.state.load().unwrap().installed["tasks"]
            .manifest
            .version
            .to_string(),
        "1.0.0"
    );
}

#[test]
fn pinned_modules_are_skipped_and_do_not_trigger_the_upgrade_path() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.0.0", &old_keys.publisher);
    let new = build("tasks", "1.1.0", &new_keys.publisher);
    assert!(has_upgrades(&rig, &new, &new_keys.publisher));
    set(&rig, |s| {
        s.installed.get_mut("tasks").unwrap().pin = Some("1.0.0".parse().unwrap())
    });
    assert!(!has_upgrades(&rig, &new, &new_keys.publisher));
    assert!(upgrade_direct(&rig, &new, &new_keys.publisher)
        .unwrap()
        .is_none());
}

#[test]
fn has_upgrades_is_false_for_the_same_package_and_for_older_ones() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.1.0", &old_keys.publisher);
    let older = build("tasks", "1.0.0", &new_keys.publisher);
    assert!(!has_upgrades(&rig, &older, &new_keys.publisher));
    let same = build("tasks", "1.1.0", &new_keys.publisher);
    assert!(!has_upgrades(&rig, &same, &new_keys.publisher));
    let installed = rig.state.load().unwrap().installed["tasks"].digest.clone();
    let mut same_digest = build("tasks", "1.1.0", &old_keys.publisher);
    same_digest.digest = installed;
    assert!(!has_upgrades(&rig, &same_digest, &new_keys.publisher));
    let newer = build("tasks", "1.2.0", &new_keys.publisher);
    assert!(has_upgrades(&rig, &newer, &new_keys.publisher));
}

#[test]
fn an_upgrade_keeps_the_module_switched_off() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.0.0", &old_keys.publisher);
    set(&rig, |s| {
        s.installed.get_mut("tasks").unwrap().disabled = Some("off".into())
    });
    let new = build("tasks", "1.1.0", &new_keys.publisher);
    assert_eq!(upgrade_with(&rig, &new, &new_keys.publisher), 1);
    let state = rig.state.load().unwrap();
    assert_eq!(
        state.installed["tasks"].manifest.version.to_string(),
        "1.1.0"
    );
    assert_eq!(state.installed["tasks"].disabled.as_deref(), Some("off"));
}

#[test]
fn modules_that_need_each_other_upgrade_in_dependency_order() {
    let (old_keys, new_keys) = (common::Keys::new(), common::Keys::new());
    let rig = rig();
    install_old(&rig, "tasks", "1.0.0", &old_keys.publisher);
    let old_calendar = build_requiring(
        "calendar",
        "1.0.0",
        &old_keys.publisher,
        &[("tasks", "^1.0")],
    );
    rig.installer
        .install_bundled(
            &rig.access,
            "moss",
            &common::Keys::public(&old_keys.publisher),
            &old_calendar.entry(),
            &old_calendar.bytes,
        )
        .unwrap();
    let tasks = build("tasks", "1.1.0", &new_keys.publisher);
    let calendar = build_requiring(
        "calendar",
        "1.1.0",
        &new_keys.publisher,
        &[("tasks", "^1.1")],
    );
    // The bundle lists the dependent module first.
    let done = upgrade_all(&rig, &[&calendar, &tasks], &new_keys.publisher);
    assert_eq!(done.len(), 2);
    let state = rig.state.load().unwrap();
    assert_eq!(
        state.installed["tasks"].manifest.version.to_string(),
        "1.1.0"
    );
    assert_eq!(
        state.installed["calendar"].manifest.version.to_string(),
        "1.1.0"
    );
}
