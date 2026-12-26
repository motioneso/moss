//! Proofs for the state machine audit (JS-780).
//! Each test asserts the correct behaviour. One whose bug still exists stays ignored.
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
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
        Arc, Mutex,
    },
};

const WORKS: u8 = 0;
const FAILS_BEFORE_COMMIT: u8 = 1;
const COMMITS_THEN_LOSES_CONNECTION: u8 = 2;
const COMMITS_THEN_GOES_DOWN: u8 = 3;
const DOWN: u8 = 4;
const FAILS_THEN_GOES_DOWN: u8 = 5;
const COMMITS_LATE: u8 = 6;

#[derive(Default)]
struct Catalog {
    state: Mutex<State>,
    mode: AtomicU8,
    /// A change the database is still saving after its client lost the connection.
    in_flight: Mutex<Option<State>>,
}
impl Catalog {
    fn finish_in_flight(&self) {
        if let Some(saved) = self.in_flight.lock().unwrap().take() {
            *self.state.lock().unwrap() = saved;
        }
    }
}
impl CatalogStore for Catalog {
    fn load_settled(&self) -> Result<State> {
        self.finish_in_flight();
        self.load()
    }
    fn load(&self) -> Result<State> {
        ensure!(self.mode.load(SeqCst) != DOWN, "Catalog down");
        Ok(self.state.lock().unwrap().clone())
    }
    fn commit(&self, expected: u64, next: &State) -> Result<()> {
        ensure!(
            self.mode.load(SeqCst) != FAILS_BEFORE_COMMIT,
            "Catalog down"
        );
        if self.mode.load(SeqCst) == FAILS_THEN_GOES_DOWN {
            self.mode.store(DOWN, SeqCst);
            bail!("Catalog down");
        }
        self.finish_in_flight();
        let mut state = self.state.lock().unwrap();
        ensure!(state.revision == expected, "Stale catalog");
        if self.mode.load(SeqCst) == COMMITS_LATE {
            *self.in_flight.lock().unwrap() = Some(next.clone());
            bail!("Connection lost before the commit reply");
        }
        *state = next.clone();
        if self.mode.load(SeqCst) == COMMITS_THEN_LOSES_CONNECTION {
            bail!("Connection lost before the commit reply");
        }
        if self.mode.load(SeqCst) == COMMITS_THEN_GOES_DOWN {
            self.mode.store(DOWN, SeqCst);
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
    /// Reports a snapshot folder which does not exist, so the change journal cannot be written.
    loses_snapshots: AtomicBool,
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
        if self.loses_snapshots.load(SeqCst) {
            return Ok(uuid::Uuid::new_v4().to_string());
        }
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
        loses_snapshots: AtomicBool::default(),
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

#[test]
fn a_removal_which_keeps_data_finishes_after_a_lost_commit_reply() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = installed(data.path(), registry.path(), &common::Keys::new());
    f.catalog.mode.store(COMMITS_THEN_LOSES_CONNECTION, SeqCst);
    let removed = f.installer.remove(&f.access, "sample.counter", None);
    f.catalog.mode.store(WORKS, SeqCst);
    let state = f.catalog.load().unwrap();
    assert!(state.retained.contains_key("sample.counter"));
    assert!(removed.is_ok(), "The removal was saved: {removed:?}");
}

#[test]
fn lost_commit_reply_keeps_the_data_of_a_committed_update() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    let f = installed(data.path(), registry.path(), &keys);
    let second = keys.write(registry.path(), "1.1.0", 2, vec![]);
    let root = common::Keys::public(&keys.root);
    let source = Source::Folder(registry.path().into());
    let index = f
        .installer
        .refresh(&f.access, source, &root, &root, "sample-registry")
        .unwrap();
    f.catalog.mode.store(COMMITS_THEN_LOSES_CONNECTION, SeqCst);
    let updated = f.installer.install(&f.access, &index, &second, true);
    f.catalog.mode.store(WORKS, SeqCst);
    let state = f.catalog.load().unwrap();
    assert_eq!(state.installed["sample.counter"].digest, second.digest);
    assert!(
        f.lifecycle.restored.lock().unwrap().is_empty(),
        "The new version is installed, so the old data must not come back"
    );
    assert!(updated.is_ok(), "The update was saved: {updated:?}");
    assert!(f.lifecycle.paused.lock().unwrap().is_empty());
}

#[test]
fn an_unreadable_catalog_never_brings_old_data_back() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = installed(data.path(), registry.path(), &common::Keys::new());
    f.catalog.mode.store(COMMITS_THEN_GOES_DOWN, SeqCst);
    let removed = f
        .installer
        .remove(&f.access, "sample.counter", Some("Sample counter"));
    assert!(removed.is_err());
    assert!(
        f.lifecycle.restored.lock().unwrap().is_empty(),
        "Nobody knows yet whether the change was saved"
    );
    let journal = data.path().join("modules/operation.json");
    assert!(journal.exists());
    f.catalog.mode.store(WORKS, SeqCst);
    f.installer.recover_lifecycle().unwrap();
    assert!(f.lifecycle.restored.lock().unwrap().is_empty());
    assert!(!journal.exists());
}

#[test]
fn a_failed_commit_still_brings_the_old_data_back() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = installed(data.path(), registry.path(), &common::Keys::new());
    f.catalog.mode.store(FAILS_BEFORE_COMMIT, SeqCst);
    assert!(f
        .installer
        .remove(&f.access, "sample.counter", Some("Sample counter"))
        .is_err());
    assert_eq!(*f.lifecycle.restored.lock().unwrap(), ["sample.counter"]);
    assert!(f.lifecycle.paused.lock().unwrap().is_empty());
    assert!(!data.path().join("modules/operation.json").exists());
}

#[test]
fn recovery_waits_for_a_commit_in_flight() {
    for delete_data in [Some("Sample counter"), None] {
        let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let f = installed(data.path(), registry.path(), &common::Keys::new());
        f.catalog.mode.store(COMMITS_LATE, SeqCst);
        let removed = f.installer.remove(&f.access, "sample.counter", delete_data);
        assert!(removed.is_ok(), "The removal was saved: {removed:?}");
        assert!(f.lifecycle.restored.lock().unwrap().is_empty());
        let state = f.catalog.load().unwrap();
        assert!(!state.installed.contains_key("sample.counter"));
    }
}

#[test]
fn a_removal_during_an_outage_resumes_jobs_on_recovery() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = installed(data.path(), registry.path(), &common::Keys::new());
    f.catalog.mode.store(FAILS_THEN_GOES_DOWN, SeqCst);
    assert!(f
        .installer
        .remove(&f.access, "sample.counter", None)
        .is_err());
    f.catalog.mode.store(WORKS, SeqCst);
    f.installer.recover_lifecycle().unwrap();
    assert!(f.lifecycle.paused.lock().unwrap().is_empty());
}

/// Installs 1.0.0 again over 1.1.0, so a second restore targets the installed package.
/// Returns that restore's snapshot and the file which holds the live account data.
fn ready_to_restore(
    f: &Fixture,
    data: &Path,
    registry: &Path,
    keys: &common::Keys,
) -> (moss_module_host::recovery::Snapshot, std::path::PathBuf) {
    let folder = data.join("modules/files/sample.counter");
    std::fs::create_dir_all(&folder).unwrap();
    let live = folder.join("account.json");
    std::fs::write(&live, "snapshot").unwrap();
    update(f, registry, keys).unwrap();
    let snapshots = f.installer.snapshots(&f.access).unwrap();
    let saved = snapshots
        .into_iter()
        .find(|s| s.previous.is_some())
        .unwrap();
    f.installer
        .restore_snapshot(&f.access, &saved, "Sample counter", true)
        .unwrap();
    std::fs::write(&live, "live").unwrap();
    f.lifecycle.restored.lock().unwrap().clear();
    (saved, live)
}

#[test]
fn a_catalog_save_never_hides_an_unfinished_restore() {
    type Save = fn(&Fixture, &Path, &common::Keys) -> Result<()>;
    let id = "sample.counter";
    let mut hidden = Vec::new();
    let saves: [(&str, Save); 7] = [
        ("pin", |f, _, _| {
            f.installer.pin(&f.access, "sample.counter", None)
        }),
        ("skip update", |f, _, _| {
            let digest = "a".repeat(64);
            f.installer
                .skip_update(&f.access, "sample.counter", &digest)
        }),
        ("update policy", |f, _, _| {
            let policy = f.installer.update_policy(&f.access)?;
            f.installer.set_update_policy(&f.access, policy)
        }),
        ("server switch", |f, _, _| {
            f.installer
                .set_server_enabled(&f.access, "sample.counter", true)
        }),
        ("update", |f, registry, keys| {
            let root = common::Keys::public(&keys.root);
            let mut seen = f.catalog.load()?.registries["sample-registry"].clone();
            let source = Source::Folder(registry.into());
            let index =
                moss_module_host::registry::Catalog::fetch(source, &root, &root, &mut seen)?;
            f.installer
                .install(&f.access, &index, &index.index.modules[0], true)
        }),
        ("registry refresh", |f, registry, keys| {
            let root = &common::Keys::public(&keys.root);
            let source = Source::Folder(registry.into());
            f.installer
                .refresh(&f.access, source, root, root, "sample-registry")
                .map(drop)
        }),
        ("registry removal", |f, _, _| {
            f.installer.remove_registry(&f.access, "sample-registry")
        }),
    ];
    for (name, save) in saves {
        let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let keys = common::Keys::new();
        let f = installed(data.path(), registry.path(), &keys);
        let (saved, live) = ready_to_restore(&f, data.path(), registry.path(), &keys);
        f.catalog.mode.store(FAILS_THEN_GOES_DOWN, SeqCst);
        assert!(f
            .installer
            .restore_snapshot(&f.access, &saved, "Sample counter", true)
            .is_err());
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "snapshot");
        assert!(f.lifecycle.paused.lock().unwrap().contains(id), "{name}");

        f.catalog.mode.store(WORKS, SeqCst);
        let settled = save(&f, registry.path(), &keys).and_then(|()| {
            f.installer.recover_lifecycle()?;
            ensure!(
                std::fs::read_to_string(&live)? == "live",
                "The live data never returned"
            );
            ensure!(
                f.lifecycle.paused.lock().unwrap().is_empty(),
                "Jobs stayed paused"
            );
            Ok(())
        });
        if let Err(error) = settled {
            hidden.push(format!("{name}: {error}"));
        }
    }
    assert!(
        hidden.is_empty(),
        "The restore was never saved, so it must be undone: {hidden:#?}"
    );
}

#[test]
fn a_late_save_from_an_earlier_change_never_blocks_the_next_one() {
    let mut wrong = Vec::new();
    for restore in [false, true] {
        let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let keys = common::Keys::new();
        let f = installed(data.path(), registry.path(), &keys);
        let (saved, live) = ready_to_restore(&f, data.path(), registry.path(), &keys);
        let before = f.catalog.load().unwrap().revision;
        f.catalog.mode.store(COMMITS_LATE, SeqCst);
        assert!(f.installer.pin(&f.access, "sample.counter", None).is_err());
        assert_eq!(f.catalog.load().unwrap().revision, before);

        f.catalog.mode.store(WORKS, SeqCst);
        let changed = if restore {
            f.installer
                .restore_snapshot(&f.access, &saved, "Sample counter", true)
        } else {
            f.installer
                .remove(&f.access, "sample.counter", Some("Sample counter"))
        };
        assert_eq!(f.catalog.load().unwrap().revision, before + 1);
        let refused = changed.is_err();
        let data_kept = std::fs::read_to_string(&live).is_ok_and(|text| text == "live");
        let recovered = f.installer.recover_lifecycle().is_ok();
        let jobs_run = f.lifecycle.paused.lock().unwrap().is_empty();
        if !(refused && data_kept && recovered && jobs_run) {
            wrong.push(format!(
                "restore {restore}: refused {refused}, data kept {data_kept}, \
                 recovered {recovered}, jobs run {jobs_run}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "Only the earlier save landed, so the next change must be undone: {wrong:#?}"
    );
}

#[test]
fn lost_commit_reply_finishes_a_committed_restore() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    let f = installed(data.path(), registry.path(), &keys);
    let (saved, live) = ready_to_restore(&f, data.path(), registry.path(), &keys);
    f.catalog.mode.store(COMMITS_THEN_LOSES_CONNECTION, SeqCst);
    f.installer
        .restore_snapshot(&f.access, &saved, "Sample counter", true)
        .unwrap();
    assert_eq!(std::fs::read_to_string(&live).unwrap(), "snapshot");
    assert!(f.lifecycle.paused.lock().unwrap().is_empty());
}

#[test]
fn a_change_which_never_started_resumes_jobs() {
    let (data, registry) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let keys = common::Keys::new();
    let f = installed(data.path(), registry.path(), &keys);
    update(&f, registry.path(), &keys).unwrap();
    let snapshots = f.installer.snapshots(&f.access).unwrap();
    let saved = snapshots.iter().find(|s| s.previous.is_some()).unwrap();
    f.lifecycle.loses_snapshots.store(true, SeqCst);
    let resumed = || f.lifecycle.paused.lock().unwrap().is_empty();

    let name = Some("Sample counter");
    assert!(f
        .installer
        .remove(&f.access, "sample.counter", name)
        .is_err());
    assert!(resumed(), "after a removal");
    assert!(f
        .installer
        .restore_snapshot(&f.access, saved, "Sample counter", true)
        .is_err());
    assert!(resumed(), "after a restore");
    let third = keys.write(registry.path(), "1.2.0", 3, vec![]);
    let root = common::Keys::public(&keys.root);
    let source = Source::Folder(registry.path().into());
    let index = f
        .installer
        .refresh(&f.access, source, &root, &root, "sample-registry")
        .unwrap();
    assert!(f
        .installer
        .install(&f.access, &index, &third, true)
        .is_err());
    assert!(resumed(), "after an update");
    assert!(!data.path().join("modules/operation.json").exists());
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
#[ignore = "JS-780: a restore can install a version that a dependent module refuses"]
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
#[ignore = "JS-780: an update can install a version that a dependent module refuses"]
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
