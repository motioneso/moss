mod common;
use access_context::AccessContext;
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Duration, Utc};
use ring::signature::KeyPair;
use moss_module_host::{
    bundle::BundledPackage,
    lifecycle::FileLifecycle,
    local::LocalPorts,
    registry::{Catalog, Index, SeenRegistry, Source},
    runtime::{Host, Limits},
    sql::LegacyInventory,
    store::{CatalogStore, Installer, State},
    trust::{
        self, Publisher, RegistryIdentity, TrustedRegistry, RELEASE_REGISTRY_ID,
        RELEASE_REGISTRY_KEY_ID, RELEASE_REGISTRY_PUBLIC_KEY,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::{Arc, Mutex},
};

const EXPECTED_REGISTRY_ID: &str = "moss";
const EXPECTED_REGISTRY_KEY_ID: &str = "moss-registry-2026";
const EXPECTED_REGISTRY_PUBLIC_KEY: &str = "m7/GNptTPDpD5TBbC3AIKWruIb6R8o84JM7WvG11xbM=";
const EXPECTED_REGISTRY_ROOT_FINGERPRINT: &str =
    "69bf02f6b6a46bc3a7ccd66ea440b666e20f41989a2a2e6402697d1a2f4a1b27";
const APP_UPDATE_PUBLIC_KEY: &str = "1uBvRhQOhD0JULsL6WkeMvaF5TXiUl4TnL1lXsTPCEY=";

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

#[test]
fn release_registry_trust_pins_real_production_key_and_rejects_test_keys() {
    assert_eq!(RELEASE_REGISTRY_ID, EXPECTED_REGISTRY_ID);
    assert_eq!(RELEASE_REGISTRY_KEY_ID, EXPECTED_REGISTRY_KEY_ID);
    assert_eq!(RELEASE_REGISTRY_PUBLIC_KEY, EXPECTED_REGISTRY_PUBLIC_KEY);
    assert_ne!(
        RELEASE_REGISTRY_PUBLIC_KEY, APP_UPDATE_PUBLIC_KEY,
        "Module registry key must remain separate from the app update key"
    );

    let decoded = STANDARD.decode(RELEASE_REGISTRY_PUBLIC_KEY).unwrap();
    assert_eq!(decoded.len(), 32, "Ed25519 public key must be 32 bytes");
    assert_eq!(STANDARD.encode(&decoded), RELEASE_REGISTRY_PUBLIC_KEY);
    assert_eq!(
        trust::digest(&decoded),
        EXPECTED_REGISTRY_ROOT_FINGERPRINT
    );

    // Bundled release trust pins the exact production registry id, public key, and fingerprint.
    let bundled = TrustedRegistry::bundled_release().unwrap();
    assert_eq!(bundled.identity.id, EXPECTED_REGISTRY_ID);
    assert_eq!(
        bundled.identity.root_fingerprint,
        EXPECTED_REGISTRY_ROOT_FINGERPRINT
    );
    let publisher = bundled.publisher("first-party", "tasks").unwrap();
    assert_eq!(publisher.key, EXPECTED_REGISTRY_PUBLIC_KEY);
    assert!(publisher.prefix.is_empty());

    // A throwaway/old test key signs a complete registry + index + package.
    let keys = common::Keys::new();
    let test_public = common::Keys::public(&keys.root);
    let dir = tempfile::tempdir().unwrap();
    for key_id in ["generated-ci", EXPECTED_REGISTRY_KEY_ID] {
        let folder = dir.path().join(key_id);
        fs::create_dir(&folder).unwrap();
        let identity = RegistryIdentity {
            id: EXPECTED_REGISTRY_ID.into(),
            name: "Test registry".into(),
            root_fingerprint: trust::digest(keys.root.public_key().as_ref()),
            index_keys: BTreeMap::from([(key_id.into(), test_public.clone())]),
            publishers: BTreeMap::from([(
                "first-party".into(),
                Publisher {
                    key: test_public.clone(),
                    prefix: String::new(),
                    replaces: BTreeSet::new(),
                },
            )]),
            lifted_revocations: BTreeSet::new(),
        };
        let identity_bytes = serde_json::to_vec(&identity).unwrap();
        let identity_sig = common::Keys::sign(&keys.root, &identity_bytes);
        fs::write(folder.join("registry.json"), &identity_bytes).unwrap();
        fs::write(folder.join("registry.json.sig"), &identity_sig).unwrap();

        let index = Index {
            publish_reviews: Default::default(),
            serial: 1,
            expires: Utc::now() + Duration::hours(1),
            signing_key: key_id.into(),
            modules: vec![],
            revoked: vec![],
        };
        let index_bytes = serde_json::to_vec(&index).unwrap();
        let index_sig = common::Keys::sign(&keys.root, &index_bytes);
        fs::write(folder.join("index.json"), &index_bytes).unwrap();
        fs::write(folder.join("index.json.sig"), &index_sig).unwrap();

        // Test verifier accepts its own test key...
        let mut test_seen = SeenRegistry::default();
        assert!(
            Catalog::fetch(
                Source::Folder(folder.clone()),
                &test_public,
                &test_public,
                &mut test_seen
            )
            .is_ok(),
            "test fixture registry must remain valid under its own test key"
        );

        // ...while the release verifier rejects it and leaves `SeenRegistry` untouched.
        let err = TrustedRegistry::open_release(&identity_bytes, &identity_sig)
            .err()
            .expect("open_release must reject test-key-signed registry.json");
        assert!(
            err.to_string().contains("signature does not match"),
            "unexpected open_release error: {err:#}"
        );

        let mut release_seen = SeenRegistry::default();
        let fetch_err = Catalog::fetch_release(Source::Folder(folder), &mut release_seen)
            .err()
            .expect("fetch_release must reject test-key-signed catalog");
        assert!(
            fetch_err.to_string().contains("signature does not match"),
            "unexpected fetch_release error: {fetch_err:#}"
        );
        assert_eq!(release_seen.serial, 0);
        assert!(release_seen.root_fingerprint.is_none());
    }

    // Bundled release package verification and installation reject a package signed by a test key.
    let mut manifest = common::manifest("1.0.0");
    manifest.id = "tasks".into();
    let bytes = moss_module_host::archive::pack(&common::files(&manifest)).unwrap();
    let digest = trust::digest(&bytes);
    let test_sig = common::Keys::sign(&keys.publisher, digest.as_bytes());
    assert!(bundled
        .verify_package("first-party", "tasks", &digest, &test_sig)
        .is_err());

    let data = tempfile::tempdir().unwrap();
    let actor = uuid::Uuid::new_v4();
    let installer = Installer::new(
        data.path(),
        Arc::new(Memory::default()),
        Arc::new(FileLifecycle::new(data.path(), BTreeSet::from([actor])).unwrap()),
        Host::new(Limits::default()).unwrap(),
        Arc::new(LocalPorts::new(data.path()).unwrap()),
        "0.1.0".parse().unwrap(),
        LegacyInventory::default(),
    )
    .unwrap();
    let entry = BundledPackage {
        id: "tasks",
        digest: &digest,
        signature: &test_sig,
    };
    let install_err = installer
        .install_bundled(
            &AccessContext::new(actor, "release-trust"),
            RELEASE_REGISTRY_ID,
            RELEASE_REGISTRY_PUBLIC_KEY,
            &entry,
            &bytes,
        )
        .expect_err("install_bundled with release key must reject test-key signature");
    assert!(
        install_err
            .to_string()
            .contains("signature does not match"),
        "unexpected install_bundled error: {install_err:#}"
    );
}
