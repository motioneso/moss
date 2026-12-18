//! Host-only refusal proofs. These never start Docker, a database or a service.
use super::*;

#[test]
fn folder_without_a_retired_marker_is_refused() {
    let instance = tempfile::tempdir().unwrap();
    let err = require_frozen(instance.path()).unwrap_err();
    assert!(err.starts_with("reconcile_not_frozen:"), "{err}");
}

#[test]
fn invalid_retired_markers_are_refused_even_with_a_branch() {
    let instance = tempfile::tempdir().unwrap();
    // A record alone must not let an unfrozen instance pass the marker check.
    std::fs::write(
        instance.path().join(crate::branch::BRANCH_FILE),
        json!({"kind":"moss-rollback-branch"}).to_string(),
    )
    .unwrap();
    for marker in [
        json!({"kind":"wrong","writes":true}),
        json!({"kind":"moss-instance-retired","writes":false}),
        json!({"kind":"moss-instance-retired"}),
    ] {
        std::fs::write(
            instance.path().join(portability::update_fence::RETIRED),
            marker.to_string(),
        )
        .unwrap();
        let err = require_frozen(instance.path()).unwrap_err();
        assert!(err.starts_with("reconcile_not_frozen:"), "{marker}: {err}");
    }
}

#[test]
fn a_frozen_instance_without_its_branch_is_refused() {
    let instance = tempfile::tempdir().unwrap();
    std::fs::write(
        instance.path().join(portability::update_fence::RETIRED),
        json!({"kind":"moss-instance-retired","writes":true}).to_string(),
    )
    .unwrap();
    let err = require_frozen(instance.path()).unwrap_err();
    assert!(err.starts_with("reconcile_no_branch:"), "{err}");
}

#[test]
fn non_volume_mounts_are_refused_before_copying() {
    for kind in ["bind", "tmpfs", "unknown"] {
        let err = volumes(&json!({"Mounts":[{
            "Type":kind,"Name":"source","Destination":"/data","RW":true
        }]}))
        .unwrap_err();
        assert!(err.starts_with("reconcile_bind_mount:"), "{kind}: {err}");
    }
    assert_eq!(
        volumes(&json!({"Mounts":[{
            "Type":"volume","Name":"source","Destination":"/data","RW":false
        }]}))
        .unwrap(),
        vec![("source".into(), "/data".into(), true)]
    );
}

#[test]
fn a_receipt_with_the_wrong_container_count_is_refused() {
    for others in [vec!["app", "worker", "extra"], vec!["app"], vec![]] {
        let containers: Vec<Value> = std::iter::once("db")
            .chain(others)
            .map(|id| json!({"id":id}))
            .collect();
        let err = names(&json!({
            "originalDigest":{"databaseContainer":"db"},"containers":containers
        }))
        .unwrap_err();
        assert!(err.starts_with("reconcile_shape:"), "{err}");
    }
    assert_eq!(
        names(&json!({"originalDigest":{"databaseContainer":"db"},
            "containers":[{"id":"app"},{"id":"worker"},{"id":"db"}]}))
        .unwrap(),
        ("db".into(), "app".into(), "worker".into())
    );
}

#[test]
fn public_recovery_entrypoints_refuse_an_unfrozen_instance() {
    let instance = tempfile::tempdir().unwrap();
    let absent = instance.path().join("absent");
    for result in [
        prepare(&absent, instance.path(), &absent),
        accept(&absent, instance.path(), &absent, "wrong"),
    ] {
        let err = result.unwrap_err();
        assert!(err.starts_with("reconcile_not_frozen:"), "{err}");
    }
}
