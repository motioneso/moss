mod common;
use access_context::AccessContext;
use moss_module_host::{ai::Intelligence, services::ServicePorts};
use moss_module_host::{
    lifecycle::FileLifecycle,
    local::LocalPorts,
    registry::Source,
    runtime::{Host, Limits},
    sql::LegacyInventory,
    store::{CatalogStore, Installer, State},
};
use safety_core::secret::{Secret, SecretCipher};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Catalog(Mutex<State>);
impl CatalogStore for Catalog {
    fn load(&self) -> anyhow::Result<State> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn commit(&self, expected: u64, next: &State) -> anyhow::Result<()> {
        let mut state = self.0.lock().unwrap();
        anyhow::ensure!(state.revision == expected, "stale revision");
        *state = next.clone();
        Ok(())
    }
}

struct NoAi;
impl Intelligence for NoAi {
    fn generate(
        &self,
        _: &moss_module_host::runtime::CallScope,
        _: &moss_module_host::runtime::Request,
    ) -> anyhow::Result<serde_json::Value> {
        anyhow::bail!("No configured AI")
    }
    fn embed(
        &self,
        _: &moss_module_host::runtime::CallScope,
        _: &moss_module_host::runtime::Request,
    ) -> anyhow::Result<serde_json::Value> {
        anyhow::bail!("No configured embeddings")
    }
}

const ID: &str = "sample.counter";

struct Rig {
    data: tempfile::TempDir,
    installer: Arc<Installer>,
    _services: Arc<ServicePorts>,
    admin: AccessContext,
    other: AccessContext,
    _registry: tempfile::TempDir,
}

/// A host with the sample module installed and a Plaid-style instance credential declared on it.
fn rig() -> Rig {
    let data = tempfile::tempdir().unwrap();
    let registry = tempfile::tempdir().unwrap();
    let keys = common::Keys::new();
    let (admin_id, other_id) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let admin = AccessContext::new(admin_id, "keys-test");
    let state = Arc::new(Catalog::default());
    let installer = Arc::new(
        Installer::new(
            data.path(),
            state.clone(),
            Arc::new(FileLifecycle::new(data.path(), BTreeSet::from([admin_id])).unwrap()),
            Host::new(Limits::default()).unwrap(),
            Arc::new(LocalPorts::new(data.path()).unwrap()),
            "0.1.0".parse().unwrap(),
            LegacyInventory::default(),
        )
        .unwrap(),
    );
    let services = Arc::new(
        ServicePorts::new(
            data.path(),
            Arc::new(SecretCipher::connectors(&Default::default()).unwrap()),
            Arc::new(NoAi),
            Arc::new(LocalPorts::new(data.path()).unwrap()),
        )
        .unwrap(),
    );
    services.bind(&installer);
    let artifact = keys.write(registry.path(), "1.0.0", 1, vec![]);
    let catalog = installer
        .refresh(
            &admin,
            Source::Folder(registry.path().into()),
            &common::Keys::public(&keys.root),
            &common::Keys::public(&keys.publisher),
            "sample-registry",
        )
        .unwrap();
    installer
        .install(&admin, &catalog, &artifact, true)
        .unwrap();
    let mut next = state.load().unwrap();
    let declared = serde_json::json!({"scope":"instance","hosts":["production.plaid.com"],
        "attachment":{"kind":"fields","name":{"client_id":"clientId","secret":"clientSecret"}}});
    next.installed
        .get_mut(ID)
        .unwrap()
        .manifest
        .credentials
        .insert(
            "plaid-keys".into(),
            serde_json::from_value(declared).unwrap(),
        );
    let revision = next.revision;
    state.commit(revision, &next).unwrap();
    Rig {
        data,
        installer,
        _services: services,
        admin,
        other: AccessContext::new(other_id, "keys-test"),
        _registry: registry,
    }
}

fn files_holding(root: &Path, needle: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if std::fs::read(&path)
                .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
            {
                found.push(path.display().to_string());
            }
        }
    }
    found
}

fn saved(rig: &Rig) -> Vec<(String, bool)> {
    let mut slots: Vec<_> = rig
        .installer
        .instance_keys(&rig.admin, ID)
        .unwrap()
        .into_iter()
        .map(|k| (k.field, k.saved))
        .collect();
    slots.sort();
    slots
}

#[test]
fn a_saved_key_is_stored_sealed_and_reads_say_only_saved() {
    let rig = rig();
    let secret = "PLAID-SENTINEL-8f3a1c77d2";
    assert_eq!(
        saved(&rig),
        vec![("clientId".into(), false), ("clientSecret".into(), false)]
    );
    rig.installer
        .save_instance_key(
            &rig.admin,
            ID,
            "plaid-keys",
            "clientSecret",
            Secret::new(secret),
        )
        .unwrap();
    assert_eq!(
        saved(&rig),
        vec![("clientId".into(), false), ("clientSecret".into(), true)]
    );
    let listing =
        serde_json::to_string(&rig.installer.instance_keys(&rig.admin, ID).unwrap()).unwrap();
    assert!(!listing.contains(secret), "the read reply holds the key");
    let leaks = files_holding(rig.data.path(), secret);
    assert!(
        leaks.is_empty(),
        "the key sits unsealed on disk in {leaks:?}"
    );
}

#[test]
fn saving_one_field_keeps_the_other() {
    let rig = rig();
    for (field, value) in [
        ("clientId", "id-value-1"),
        ("clientSecret", "secret-value-1"),
    ] {
        rig.installer
            .save_instance_key(&rig.admin, ID, "plaid-keys", field, Secret::new(value))
            .unwrap();
    }
    rig.installer
        .save_instance_key(
            &rig.admin,
            ID,
            "plaid-keys",
            "clientSecret",
            Secret::new("secret-value-2"),
        )
        .unwrap();
    assert_eq!(
        saved(&rig),
        vec![("clientId".into(), true), ("clientSecret".into(), true)]
    );
}

#[test]
fn a_person_who_is_not_an_admin_cannot_save_or_read() {
    let rig = rig();
    assert!(rig
        .installer
        .save_instance_key(
            &rig.other,
            ID,
            "plaid-keys",
            "clientId",
            Secret::new("x-value")
        )
        .is_err());
    assert!(rig.installer.instance_keys(&rig.other, ID).is_err());
    assert_eq!(
        saved(&rig),
        vec![("clientId".into(), false), ("clientSecret".into(), false)]
    );
}

#[test]
fn undeclared_keys_and_bad_values_are_refused() {
    let rig = rig();
    let try_save = |credential: &str, field: &str, value: &str| {
        rig.installer
            .save_instance_key(&rig.admin, ID, credential, field, Secret::new(value))
    };
    assert!(try_save("plaid-keys", "nope", "value").is_err());
    assert!(try_save("other", "clientId", "value").is_err());
    assert!(try_save("plaid-keys", "clientId", "  ").is_err());
    assert!(try_save("plaid-keys", "clientId", "line\nbreak").is_err());
    let error = format!(
        "{:#}",
        try_save("plaid-keys", "clientId", "SENTINEL-7731\nrest").unwrap_err()
    );
    assert!(!error.contains("SENTINEL-7731"), "{error}");
}

#[test]
fn a_save_never_overwrites_stored_keys_it_cannot_read() {
    let rig = rig();
    rig.installer
        .save_instance_key(
            &rig.admin,
            ID,
            "plaid-keys",
            "clientSecret",
            Secret::new("secret-value-1"),
        )
        .unwrap();
    let record = find_file(rig.data.path(), "credential-plaid-keys.json");
    std::fs::write(&record, b"\"damaged\"").unwrap();
    let before = std::fs::read(&record).unwrap();
    let result = rig.installer.save_instance_key(
        &rig.admin,
        ID,
        "plaid-keys",
        "clientId",
        Secret::new("id-value-1"),
    );
    assert!(
        result.is_err(),
        "a save went ahead over a record that could not be read"
    );
    assert_eq!(
        std::fs::read(&record).unwrap(),
        before,
        "the unreadable record was overwritten"
    );
}

fn find_file(root: &Path, name: &str) -> std::path::PathBuf {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().is_some_and(|n| n == name) {
                return path;
            }
        }
    }
    panic!("no {name} under {}", root.display());
}
