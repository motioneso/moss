//! Proofs for the state machine audit. Each ignored test fails while its finding is open.
//! Findings are described in docs/architecture/state-machines.md.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};

use keystore::custody::{
    prepare_instance, read_bundle, unwrap_with_master, CustodyError, FakeMode, MasterKey,
    MemoryStore, OsKeyStore,
};

const CREDS: &[u8] = br#"{"app_url":"postgres://app:test-app-secret-1234@127.0.0.1/db","auth_secret":"test-auth-secret-5678-abcd","connector_key":"test-connector-key-9012"}"#;

/// A working key store whose process is cut off once, just before the key is stored.
struct CutOff {
    inner: MemoryStore,
    cut: bool,
    cut_after: bool,
}

impl OsKeyStore for CutOff {
    fn store_master(&mut self, service: &str, master: &MasterKey) -> Result<(), CustodyError> {
        if std::mem::take(&mut self.cut) {
            panic!("cut off before the key reached the key store");
        }
        self.inner.store_master(service, master)?;
        if std::mem::take(&mut self.cut_after) {
            panic!("cut off after the key reached the key store");
        }
        Ok(())
    }
    fn load_master(&self, service: &str) -> Result<MasterKey, CustodyError> {
        self.inner.load_master(service)
    }
    fn delete_master(&mut self, service: &str) -> Result<(), CustodyError> {
        self.inner.delete_master(service)
    }
    fn probe(&self) -> Result<(), CustodyError> {
        self.inner.probe()
    }
}

/// F-08-1: the bundle reaches the disk before its key reaches the key store.
#[test]
fn setup_can_be_retried_after_a_stop_between_bundle_and_key() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("credentials.json"), CREDS).unwrap();
    fs::create_dir_all(root.join("database")).unwrap();
    let mut store = CutOff {
        inner: MemoryStore::new(FakeMode::Working),
        cut: true,
        cut_after: false,
    };

    let first = catch_unwind(AssertUnwindSafe(|| {
        prepare_instance(root, &mut store, "svc").map(|_| ())
    }));
    assert!(first.is_err(), "the first attempt must be cut off");
    assert!(root.join("credentials.json").exists());

    let retry = prepare_instance(root, &mut store, "svc").map(|_| ());
    assert!(retry.is_ok(), "setup must be repeatable: {retry:?}");
}

/// F-08-1: a second preparation cut off at the same point also loses the finished first one.
#[test]
fn a_stopped_second_setup_leaves_a_bundle_the_stored_key_opens() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("credentials.json"), CREDS).unwrap();
    fs::create_dir_all(root.join("database")).unwrap();
    let mut store = CutOff {
        inner: MemoryStore::new(FakeMode::Working),
        cut: false,
        cut_after: false,
    };
    prepare_instance(root, &mut store, "svc")
        .map(|_| ())
        .unwrap();
    let master = store.load_master("svc").unwrap();
    unwrap_with_master(&read_bundle(root).unwrap(), &master).unwrap();

    store.cut = true;
    let second = catch_unwind(AssertUnwindSafe(|| {
        prepare_instance(root, &mut store, "svc").map(|_| ())
    }));
    assert!(second.is_err(), "the second attempt must be cut off");

    let master = store.load_master("svc").unwrap();
    let opened = unwrap_with_master(&read_bundle(root).unwrap(), &master).map(|_| ());
    assert!(
        opened.is_ok(),
        "the stored key must open the bundle on disk: {opened:?}"
    );
}

/// F-08-1: the key is stored and the process stops before the bundle is written.
#[test]
fn a_stop_after_the_key_is_stored_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("credentials.json"), CREDS).unwrap();
    fs::create_dir_all(root.join("database")).unwrap();
    let mut store = CutOff {
        inner: MemoryStore::new(FakeMode::Working),
        cut: false,
        cut_after: true,
    };
    let cut_off = |store: &mut CutOff| {
        store.cut_after = true;
        catch_unwind(AssertUnwindSafe(|| {
            prepare_instance(root, store, "svc").map(|_| ())
        }))
        .is_err()
    };

    assert!(cut_off(&mut store), "the first setup must be cut off");
    prepare_instance(root, &mut store, "svc")
        .map(|_| ())
        .expect("a first setup cut off here must be repeatable");

    assert!(cut_off(&mut store), "the second setup must be cut off");
    let master = store.load_master("svc").unwrap();
    unwrap_with_master(&read_bundle(root).unwrap(), &master)
        .expect("the stored key must still open the bundle on disk");
}

#[test]
fn a_key_file_left_by_a_stopped_setup_is_replaced_and_then_kept() {
    use keystore::custody::{write_key_file, KeyFileStore, MasterKey};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("instance");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("credentials.json"), b"{}").unwrap();
    let key_file = dir.path().join("master.key");
    let mut store = KeyFileStore::new(key_file.clone());

    // A setup that stopped after saving its key leaves a key file and no bundle.
    write_key_file(&key_file, &MasterKey::generate()).unwrap();
    let left_over = std::fs::read(&key_file).unwrap();
    prepare_instance(&root, &mut store, "headless")
        .map(|_| ())
        .unwrap();

    // With no bundle to reuse, the first attempt saves a new key over it.
    let first = std::fs::read(&key_file).unwrap();
    assert_ne!(first, left_over);

    // A second attempt saves the same key over the existing file.
    let prepared = prepare_instance(&root, &mut store, "headless").unwrap();
    assert_eq!(std::fs::read(&key_file).unwrap(), first);
    prepared
        .commit_with(&mut store, "headless")
        .map(|_| ())
        .unwrap();
}
