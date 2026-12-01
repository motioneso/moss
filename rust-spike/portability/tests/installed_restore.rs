use portability::installed_instances as instances;
use serde_json::json;
use std::fs;

#[test]
fn restored_generation_joins_inventory_before_publication_and_blocks_updates() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("programs");
    let install = root.join("versions/new");
    fs::create_dir_all(&install).unwrap();
    fs::write(root.join("current"), "new\n").unwrap();
    let stage = temp.path().join("staged");
    let destination = temp.path().join("restored");
    fs::create_dir_all(stage.join("database")).unwrap();
    fs::write(stage.join("network.json"), "{}").unwrap();
    fs::write(
        stage.join(instances::BINDING),
        json!({
            "programs": "old-computer", "version": "old", "instance": "old-server"
        })
        .to_string(),
    )
    .unwrap();
    let registration = instances::prepare_restore(&install, &stage, &destination).unwrap();
    assert!(registration.is_some());
    assert!(
        instances::freeze(&root).is_err(),
        "update cannot freeze inventory during publication"
    );
    assert!(
        instances::check(&install, &stage, false).is_err(),
        "unpublished staging cannot start"
    );
    fs::rename(&stage, &destination).unwrap();
    instances::check(&install, &destination, false).unwrap();
    drop(registration);
    let _freeze = instances::freeze(&root).unwrap();
    let members = instances::cohort(&install, &destination).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(
        members[0].canonicalize().unwrap(),
        destination.canonicalize().unwrap()
    );
}

#[test]
fn restore_refuses_existing_destination_and_stale_installed_version() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("programs");
    let install = root.join("versions/new");
    fs::create_dir_all(&install).unwrap();
    fs::write(root.join("current"), "new\n").unwrap();
    let stage = temp.path().join("staged");
    let destination = temp.path().join("restored");
    fs::create_dir(&stage).unwrap();
    fs::create_dir(&destination).unwrap();
    assert!(instances::prepare_restore(&install, &stage, &destination).is_err());
    fs::remove_dir(&destination).unwrap();
    fs::write(root.join("current"), "different\n").unwrap();
    assert!(instances::prepare_restore(&install, &stage, &destination).is_err());
    assert!(!stage.join(instances::BINDING).exists());
}
