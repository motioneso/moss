use super::*;
use moss_module_host::bundle::{Bundle, BundleItem};

#[test]
fn first_start_resumes_then_restarts_and_app_updates_leave_the_catalog_alone() {
    let data = tempfile::tempdir().unwrap();
    let actor = uuid::Uuid::new_v4();
    let access = AccessContext::new(actor, "first-start");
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
    let public = common::Keys::public(&keys.publisher);
    let mut manifest = common::manifest("1.0.0");
    manifest.id = "tasks".into();
    let bytes = moss_module_host::archive::pack(&common::files(&manifest)).unwrap();
    let digest = trust::digest(&bytes);
    let signature = common::Keys::sign(&keys.publisher, digest.as_bytes());
    let item = BundleItem {
        package: BundledPackage {
            id: "tasks",
            digest: &digest,
            signature: &signature,
        },
        bytes: &bytes,
        default: true,
    };
    // Crash after one activation, with its dependent still pending.
    installer
        .install_bundled(&access, "moss", &public, &item.package, &bytes)
        .unwrap();
    let mut dependent = common::manifest("1.0.0");
    dependent.id = "calendar".into();
    dependent
        .requires
        .insert("tasks".into(), "^1.0.0".parse().unwrap());
    let dependent_bytes = moss_module_host::archive::pack(&common::files(&dependent)).unwrap();
    let dependent_digest = trust::digest(&dependent_bytes);
    let dependent_signature = common::Keys::sign(&keys.publisher, dependent_digest.as_bytes());
    let items = [
        item,
        BundleItem {
            package: BundledPackage {
                id: "calendar",
                digest: &dependent_digest,
                signature: &dependent_signature,
            },
            bytes: &dependent_bytes,
            default: true,
        },
    ];
    let bundle = Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    };
    bundle.bootstrap_once(&installer, &access).unwrap();
    assert!(state.load().unwrap().bundled_bootstrap_complete);
    assert_eq!(state.load().unwrap().installed.len(), 2);
    installer
        .pin(&access, "tasks", Some("1.0.0".parse().unwrap()))
        .unwrap();
    installer
        .call(
            "tasks",
            access.clone(),
            "route",
            r#"{"operation":"set","resource":"counter","parameters":{"count":7}}"#,
        )
        .unwrap();
    let revision = state.load().unwrap().revision;
    // Reopen the installed, read-only packages with a new host, as the desktop
    // does after restarting. User data and catalog choices must survive.
    drop(installer);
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
    bundle.bootstrap_once(&installer, &access).unwrap();
    // A different release's bundle must not replace or reinstall anything, even offline.
    Bundle {
        registry: "different-release",
        first_party_key: "different-key",
        packages: &[],
    }
    .bootstrap_once(&installer, &access)
    .unwrap();
    assert_eq!(state.load().unwrap().revision, revision);
    assert_eq!(state.load().unwrap().installed["tasks"].digest, digest);
    assert_eq!(
        state.load().unwrap().installed["tasks"]
            .pin
            .as_ref()
            .unwrap()
            .to_string(),
        "1.0.0"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(
            &installer
                .call(
                    "tasks",
                    access,
                    "route",
                    r#"{"operation":"get","resource":"counter","parameters":{}}"#
                )
                .unwrap()
        )
        .unwrap(),
        serde_json::json!({"count":7})
    );
}

#[test]
fn a_default_bundle_missing_a_dependency_fails_with_its_cause_and_stays_unfinished() {
    let data = tempfile::tempdir().unwrap();
    let actor = uuid::Uuid::new_v4();
    let access = AccessContext::new(actor, "first-start");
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
    let public = common::Keys::public(&keys.publisher);
    let mut manifest = common::manifest("1.0.0");
    manifest.id = "calendar".into();
    manifest
        .requires
        .insert("tasks".into(), "^1.0.0".parse().unwrap());
    let bytes = moss_module_host::archive::pack(&common::files(&manifest)).unwrap();
    let digest = trust::digest(&bytes);
    let signature = common::Keys::sign(&keys.publisher, digest.as_bytes());
    let items = [BundleItem {
        package: BundledPackage {
            id: "calendar",
            digest: &digest,
            signature: &signature,
        },
        bytes: &bytes,
        default: true,
    }];
    let bundle = Bundle {
        registry: "moss",
        first_party_key: &public,
        packages: &items,
    };
    let error = bundle.bootstrap_once(&installer, &access).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Default bundle dependencies are missing, incompatible or cyclic"
    );
    let state = state.load().unwrap();
    assert!(!state.bundled_bootstrap_complete);
    assert!(state.installed.is_empty());
}
