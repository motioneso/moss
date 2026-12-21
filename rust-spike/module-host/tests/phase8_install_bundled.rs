//! Part 6f: an admin installs a cached optional module while the install has never seen a
//! registry. Every refusal asserts its own reason.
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
    path::Path,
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

struct Fixture {
    data: tempfile::TempDir,
    keys: common::Keys,
    actor: uuid::Uuid,
    installer: Installer,
    state: Arc<Memory>,
    finance: (String, String, Vec<u8>),
}

fn fixture() -> Fixture {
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
    let keys = common::Keys::new();
    let make = |id: &str| {
        let mut manifest = common::manifest("1.0.0");
        manifest.id = id.into();
        let bytes = moss_module_host::archive::pack(&common::files(&manifest)).unwrap();
        let digest = trust::digest(&bytes);
        let signature = common::Keys::sign(&keys.publisher, digest.as_bytes());
        (digest, signature, bytes)
    };
    let tasks = make("tasks");
    let finance = make("finance");
    let public = common::Keys::public(&keys.publisher);
    let items = [
        BundleItem {
            package: BundledPackage {
                id: "tasks",
                digest: &tasks.0,
                signature: &tasks.1,
            },
            bytes: &tasks.2,
            default: true,
        },
        BundleItem {
            package: BundledPackage {
                id: "finance",
                digest: &finance.0,
                signature: &finance.1,
            },
            bytes: &finance.2,
            default: false,
        },
    ];
    Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    }
    .bootstrap(&installer, &AccessContext::new(actor, "bundle"))
    .unwrap();
    Fixture {
        data,
        keys,
        actor,
        installer,
        state,
        finance,
    }
}

impl Fixture {
    fn entry(&self) -> BundledPackage<'_> {
        BundledPackage {
            id: "finance",
            digest: &self.finance.0,
            signature: &self.finance.1,
        }
    }
    fn public(&self) -> String {
        common::Keys::public(&self.keys.publisher)
    }
    fn access(&self) -> AccessContext {
        AccessContext::new(self.actor, "bundle")
    }
    fn install(&self) -> Result<()> {
        self.installer.install_cached_bundled(
            &self.access(),
            "moss",
            &self.public(),
            &self.entry(),
            &|_| Ok(()),
        )
    }
    fn blob(&self) -> std::path::PathBuf {
        find(self.data.path(), &self.finance.0).expect("cached blob")
    }
}

fn find(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == name) {
            return Some(path);
        }
        if path.is_dir() {
            if let Some(found) = find(&path, name) {
                return Some(found);
            }
        }
    }
    None
}

fn refusal(result: Result<()>) -> String {
    format!("{:#}", result.expect_err("expected a refusal"))
}

#[test]
fn an_admin_installs_a_cached_optional_module_on_a_fresh_install() {
    let f = fixture();
    assert!(f.installer.bundled_offer(&f.access(), &f.entry()).unwrap());
    let review = f
        .installer
        .review_cached_bundled(&f.access(), &f.public(), &f.entry())
        .unwrap();
    assert_eq!(review.manifest.id, "finance");
    f.install().unwrap();
    let installed = f.state.load().unwrap().installed.remove("finance").unwrap();
    assert_eq!(installed.digest, f.finance.0);
    assert_eq!(installed.registry, "moss");
    assert!(!f.installer.bundled_offer(&f.access(), &f.entry()).unwrap());
    assert!(refusal(f.install()).contains("cannot replace an existing module"));
}

#[test]
fn a_tampered_cached_package_refuses_and_installs_nothing() {
    let f = fixture();
    let mut bytes = std::fs::read(f.blob()).unwrap();
    bytes.push(0);
    std::fs::write(f.blob(), bytes).unwrap();
    assert!(!f.installer.bundled_offer(&f.access(), &f.entry()).unwrap());
    assert!(refusal(f.install()).contains("The cached package has changed"));
    assert!(!f.state.load().unwrap().installed.contains_key("finance"));
    std::fs::remove_file(f.blob()).unwrap();
    assert!(refusal(f.install()).contains("The cached package is missing"));
}

#[test]
fn registry_history_closes_the_door_even_after_the_registry_is_removed() {
    let f = fixture();
    let registry = tempfile::tempdir().unwrap();
    f.keys.write(registry.path(), "1.0.0", 1, vec![]);
    f.installer
        .refresh(
            &f.access(),
            moss_module_host::registry::Source::Folder(registry.path().into()),
            &common::Keys::public(&f.keys.root),
            &common::Keys::public(&f.keys.root),
            "sample-registry",
        )
        .unwrap();
    assert!(!f.installer.bundled_offer(&f.access(), &f.entry()).unwrap());
    assert!(refusal(f.install()).contains("Use the registry after its first refresh"));
    f.installer
        .remove_registry(&f.access(), "sample-registry")
        .unwrap();
    assert!(!f.installer.bundled_install_open(&f.access()).unwrap());
    assert!(!f.installer.bundled_offer(&f.access(), &f.entry()).unwrap());
    assert!(refusal(f.install()).contains("Use the registry after its first refresh"));
    assert!(!f.state.load().unwrap().installed.contains_key("finance"));
}

#[test]
fn only_an_admin_installs_a_cached_module() {
    let f = fixture();
    let stranger = AccessContext::new(uuid::Uuid::new_v4(), "stranger");
    let result =
        f.installer
            .install_cached_bundled(&stranger, "moss", &f.public(), &f.entry(), &|_| Ok(()));
    assert!(!refusal(result).is_empty());
    assert!(f.installer.bundled_offer(&stranger, &f.entry()).is_err());
    assert!(!f.state.load().unwrap().installed.contains_key("finance"));
}

#[test]
fn a_wrong_key_refuses() {
    let f = fixture();
    let other = common::Keys::new();
    let result = f.installer.install_cached_bundled(
        &f.access(),
        "moss",
        &common::Keys::public(&other.publisher),
        &f.entry(),
        &|_| Ok(()),
    );
    assert!(!refusal(result).is_empty());
    assert!(!f.state.load().unwrap().installed.contains_key("finance"));
}

#[test]
fn a_moved_install_gets_its_listed_optional_modules_once() {
    let f = fixture();
    let public = f.public();
    let items = [BundleItem {
        package: f.entry(),
        bytes: &f.finance.2,
        default: false,
    }];
    let bundle = Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    };
    // Names that are not bundled optional modules are ignored.
    let wanted = vec![
        "finance".to_owned(),
        "workshop".to_owned(),
        "tasks".to_owned(),
    ];
    let done = bundle
        .install_optional(&f.installer, &f.access(), &wanted)
        .unwrap();
    assert_eq!(done, vec!["finance".to_owned()]);
    assert!(f.state.load().unwrap().installed.contains_key("finance"));
    // A second start finds it installed and does nothing.
    assert!(bundle
        .install_optional(&f.installer, &f.access(), &wanted)
        .unwrap()
        .is_empty());
    // Only an admin can do it.
    let stranger = AccessContext::new(uuid::Uuid::new_v4(), "stranger");
    assert!(bundle
        .install_optional(&f.installer, &stranger, &wanted)
        .is_err());
}

#[test]
fn a_moved_install_that_has_seen_a_registry_installs_no_optional_module() {
    let f = fixture();
    let registry = tempfile::tempdir().unwrap();
    f.keys.write(registry.path(), "1.0.0", 1, vec![]);
    f.installer
        .refresh(
            &f.access(),
            moss_module_host::registry::Source::Folder(registry.path().into()),
            &common::Keys::public(&f.keys.root),
            &common::Keys::public(&f.keys.root),
            "sample-registry",
        )
        .unwrap();
    let public = f.public();
    let items = [BundleItem {
        package: f.entry(),
        bytes: &f.finance.2,
        default: false,
    }];
    let bundle = Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    };
    let done = bundle
        .install_optional(&f.installer, &f.access(), &["finance".to_owned()])
        .unwrap();
    assert!(done.is_empty());
    assert!(!f.state.load().unwrap().installed.contains_key("finance"));
}
