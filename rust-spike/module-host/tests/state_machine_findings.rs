//! Failing proofs for the state machine audit (JS-780).
//! Each test asserts the correct behaviour, so it stays ignored until the bug is fixed.
mod common;
use access_context::AccessContext;
use anyhow::{bail, ensure, Result};
use moss_module_host::{
    archive::Package,
    lifecycle::FileLifecycle,
    local::LocalPorts,
    registry::Source,
    runtime::{Host, Limits},
    sql::LegacyInventory,
    store::{CatalogStore, Installed, Installer, Lifecycle, State},
};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{
        atomic::{AtomicU8, Ordering::SeqCst},
        Arc, Mutex,
    },
};

const WORKS: u8 = 0;
const FAILS_BEFORE_COMMIT: u8 = 1;
const COMMITS_THEN_LOSES_CONNECTION: u8 = 2;

#[derive(Default)]
struct Catalog {
    state: Mutex<State>,
    mode: AtomicU8,
}
impl CatalogStore for Catalog {
    fn load(&self) -> Result<State> {
        Ok(self.state.lock().unwrap().clone())
    }
    fn commit(&self, expected: u64, next: &State) -> Result<()> {
        ensure!(
            self.mode.load(SeqCst) != FAILS_BEFORE_COMMIT,
            "Catalog down"
        );
        let mut state = self.state.lock().unwrap();
        ensure!(state.revision == expected, "Stale catalog");
        *state = next.clone();
        if self.mode.load(SeqCst) == COMMITS_THEN_LOSES_CONNECTION {
            bail!("Connection lost before the commit reply");
        }
        Ok(())
    }
}

/// Records which modules have paused jobs and which snapshots were restored.
struct Recorder {
    files: FileLifecycle,
    paused: Mutex<BTreeSet<String>>,
    restored: Mutex<Vec<String>>,
}
impl Lifecycle for Recorder {
    fn is_admin(&self, access: &AccessContext) -> Result<bool> {
        self.files.is_admin(access)
    }
    fn pause_jobs(&self, id: &str) -> Result<()> {
        self.paused.lock().unwrap().insert(id.into());
        Ok(())
    }
    fn resume_jobs(&self, id: &str) -> Result<()> {
        self.paused.lock().unwrap().remove(id);
        Ok(())
    }
    fn snapshot(&self, id: &str) -> Result<String> {
        self.files.snapshot(id)
    }
    fn migrate(&self, new: &Package, old: Option<&Installed>) -> Result<()> {
        self.files.migrate(new, old)
    }
    fn restore(&self, id: &str, snapshot: &str) -> Result<()> {
        self.restored.lock().unwrap().push(id.into());
        self.files.restore(id, snapshot)
    }
    fn purge(&self, id: &str) -> Result<()> {
        self.files.purge(id)
    }
    fn discard_snapshot(&self, id: &str, snapshot: &str) -> Result<()> {
        self.files.discard_snapshot(id, snapshot)
    }
}

struct Fixture {
    installer: Installer,
    catalog: Arc<Catalog>,
    lifecycle: Arc<Recorder>,
    access: AccessContext,
}

fn installed(data: &Path, registry: &Path, keys: &common::Keys) -> Fixture {
    let first = keys.write(registry, "1.0.0", 1, vec![]);
    let actor = uuid::Uuid::new_v4();
    let access = AccessContext::new(actor, "state-machines");
    let catalog = Arc::new(Catalog::default());
    let lifecycle = Arc::new(Recorder {
        files: FileLifecycle::new(data, BTreeSet::from([actor])).unwrap(),
        paused: Mutex::default(),
        restored: Mutex::default(),
    });
    let installer = Installer::new(
        data,
        catalog.clone(),
        lifecycle.clone(),
        Host::new(Limits::default()).unwrap(),
        Arc::new(LocalPorts::new(data).unwrap()),
        "0.1.0".parse().unwrap(),
        LegacyInventory::default(),
    )
    .unwrap();
    let root = common::Keys::public(&keys.root);
    let index = installer
        .refresh(
            &access,
            Source::Folder(registry.into()),
            &root,
            &root,
            "sample-registry",
        )
        .unwrap();
    installer.install(&access, &index, &first, true).unwrap();
    assert!(lifecycle.paused.lock().unwrap().is_empty());
    Fixture {
        installer,
        catalog,
        lifecycle,
        access,
    }
}

#[test]
#[ignore = "JS-780: F-05-1 a failed removal leaves the module's jobs paused until restart"]
fn failed_removal_resumes_jobs_of_the_still_installed_module() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = installed(data.path(), registry.path(), &common::Keys::new());
    f.catalog.mode.store(FAILS_BEFORE_COMMIT, SeqCst);
    assert!(f
        .installer
        .remove(&f.access, "sample.counter", None)
        .is_err());
    f.catalog.mode.store(WORKS, SeqCst);
    let state = f.catalog.load().unwrap();
    assert!(state.installed.contains_key("sample.counter"));
    assert!(
        f.lifecycle.paused.lock().unwrap().is_empty(),
        "The module is still installed, so its jobs must run"
    );
}

#[test]
#[ignore = "JS-780: F-05-2 a lost commit reply rolls back the data of a committed change"]
fn lost_commit_reply_does_not_roll_back_a_committed_change() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = installed(data.path(), registry.path(), &common::Keys::new());
    f.catalog.mode.store(COMMITS_THEN_LOSES_CONNECTION, SeqCst);
    let _ = f
        .installer
        .remove(&f.access, "sample.counter", Some("Sample counter"));
    f.catalog.mode.store(WORKS, SeqCst);
    let state = f.catalog.load().unwrap();
    assert!(!state.installed.contains_key("sample.counter"));
    assert!(
        f.lifecycle.restored.lock().unwrap().is_empty(),
        "The catalog says the data is deleted, so the old data must not come back"
    );
}

/// Adds an installed module which accepts only `range` of the sample module.
fn with_dependent(f: &Fixture, range: &str) {
    let mut state = f.catalog.state.lock().unwrap();
    let mut dependent = state.installed["sample.counter"].clone();
    dependent.manifest.id = "sample.reader".into();
    dependent
        .manifest
        .requires
        .insert("sample.counter".into(), range.parse().unwrap());
    state.installed.insert("sample.reader".into(), dependent);
}

fn update(f: &Fixture, registry: &Path, keys: &common::Keys) -> Result<()> {
    let second = keys.write(registry, "1.1.0", 2, vec![]);
    let root = common::Keys::public(&keys.root);
    let source = Source::Folder(registry.into());
    let index = f
        .installer
        .refresh(&f.access, source, &root, &root, "sample-registry")?;
    f.installer
        .install(&f.access, &index, &second, true)
        .map(drop)
}

/// Every installed module must find its required modules installed in a version it accepts.
fn dependencies_hold(state: &State) -> bool {
    state.installed.values().all(|m| {
        m.manifest.requires.iter().all(|(id, range)| {
            state
                .installed
                .get(id)
                .is_some_and(|d| range.matches(&d.manifest.version))
        })
    })
}

#[test]
#[ignore = "JS-780: F-05-3 a restore can install a version that a dependent module refuses"]
fn restore_keeps_dependent_modules_working() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    let f = installed(data.path(), registry.path(), &keys);
    update(&f, registry.path(), &keys).unwrap();
    with_dependent(&f, ">=1.1.0");
    assert!(dependencies_hold(&f.catalog.load().unwrap()));
    let snapshots = f.installer.snapshots(&f.access).unwrap();
    let old = snapshots.iter().find(|s| s.previous.is_some()).unwrap();
    let _ = f
        .installer
        .restore_snapshot(&f.access, old, "Sample counter", true);
    assert!(
        dependencies_hold(&f.catalog.load().unwrap()),
        "The dependent module no longer accepts the installed version"
    );
}

#[test]
#[ignore = "JS-780: F-05-3 an update can install a version that a dependent module refuses"]
fn update_keeps_dependent_modules_working() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    let f = installed(data.path(), registry.path(), &keys);
    with_dependent(&f, "=1.0.0");
    assert!(dependencies_hold(&f.catalog.load().unwrap()));
    let _ = update(&f, registry.path(), &keys);
    assert!(
        dependencies_hold(&f.catalog.load().unwrap()),
        "The dependent module no longer accepts the installed version"
    );
}
