//! Proofs for the state machine audit. Each ignored test fails while its finding is open.
//! Findings are described in docs/architecture/state-machines.md.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use moss_backup::ledger::{self, Entry};
use moss_backup::settings::{self, Settings};
use moss_backup::{import, ARCHIVE_SUFFIX};
use serde_json::json;
use sha2::{Digest, Sha256};

const SETTINGS_FILE: &str = "backup-settings.json";
const DAY: u64 = 86_400;

fn add_backup(instance: &Path, id: &str, created_at: u64, verified: bool) {
    let bytes = format!("encrypted fixture bytes {id}");
    ledger::list(instance).unwrap();
    fs::write(ledger::archive_path(instance, id).unwrap(), &bytes).unwrap();
    ledger::update(instance, |entries| {
        entries.push(Entry {
            id: id.into(),
            created_at,
            size: bytes.len() as u64,
            sha256: hex::encode(Sha256::digest(bytes.as_bytes())),
            verified,
            verified_at: verified.then_some(created_at),
            pinned: false,
            verify_failed: false,
        });
        Ok(())
    })
    .unwrap();
}

/// F-07-2: a folder move stopped after the copy is in place and before the choice is saved.
#[test]
#[ignore = "state machine audit finding F-07-2"]
fn a_stopped_backup_folder_move_can_be_repeated() {
    let root = tempfile::tempdir().unwrap();
    let drive = tempfile::tempdir().unwrap();
    let mut saved = Settings::default();
    saved.save(root.path()).unwrap();
    add_backup(root.path(), "one", 100 * DAY, true);
    let before = fs::read(root.path().join(SETTINGS_FILE)).unwrap();
    settings::relocate(root.path(), drive.path(), &mut saved).unwrap();
    // The old settings file with the finished copy beside it is the state at that boundary.
    fs::write(root.path().join(SETTINGS_FILE), before).unwrap();

    let mut saved = Settings::default();
    let retry = settings::relocate(root.path(), drive.path(), &mut saved);
    assert!(retry.is_ok(), "the move must be repeatable: {retry:?}");
}

/// F-07-5: activation stopped after the server started and before `active` was saved.
#[test]
#[ignore = "state machine audit finding F-07-5"]
fn a_stopped_import_activation_can_be_finished() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    let report = json!({
        "kind": "moss-docker-import-reconciliation",
        "version": 1,
        "generation": "generation-1",
        "verified": { "fileHashes": {} },
        "preflight": { "placements": {} },
        "sourceFence": {},
    });
    let digest = hex::encode(Sha256::digest(serde_json::to_vec(&report).unwrap()));
    fs::write(folder.join(import::REPORT), report.to_string()).unwrap();
    let state = json!({ "state": "awaiting-approval", "reportDigest": digest });
    fs::write(folder.join(import::STATE), state.to_string()).unwrap();
    fs::write(folder.join(portability::update_fence::FILE), b"import").unwrap();

    let first = catch_unwind(AssertUnwindSafe(|| {
        import::activate(
            folder,
            &digest,
            true,
            |_| Ok(()),
            |_| panic!("cut off after the server started"),
        )
    }));
    assert!(first.is_err(), "the first attempt must be cut off");
    assert_eq!(
        import::reconciliation(folder).unwrap()["state"],
        "starting",
        "the start intent is saved before the cut-off"
    );

    let retry = import::activate(folder, &digest, true, |_| Ok(()), |_| Ok(()));
    assert!(retry.is_ok(), "the import must be finishable: {retry:?}");
}

/// F-07-9: a check that could not read the archive once removes its verified mark.
#[cfg(unix)]
#[test]
fn a_check_that_could_not_run_does_not_cost_the_only_verified_backup() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let programs = tempfile::tempdir().unwrap();
    fs::create_dir(programs.path().join("bin")).unwrap();
    for tool in ["postgres", "initdb"] {
        fs::write(programs.path().join("bin").join(tool), b"").unwrap();
    }
    let bundle = bundled_db::cluster::Bundle::new(programs.path()).unwrap();
    add_backup(root.path(), "good", 100 * DAY, true);
    for day in 0..60 {
        add_backup(
            root.path(),
            &format!("newer-{day}"),
            (200 + day) * DAY,
            false,
        );
    }

    let archive = ledger::archive_path(root.path(), "good").unwrap();
    assert!(archive.to_string_lossy().ends_with(ARCHIVE_SUFFIX));
    fs::set_permissions(&archive, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&archive).is_ok() {
        // Root reads any file, so this failure cannot be staged.
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let check = moss_backup::drill::verify(root.path(), &bundle, "good", scratch.path(), None);
    let error = check
        .err()
        .expect("an unreadable archive cannot be checked");
    assert!(error.contains("Permission denied"), "{error}");
    fs::set_permissions(&archive, fs::Permissions::from_mode(0o600)).unwrap();

    ledger::prune(root.path()).unwrap();
    assert!(
        archive.exists(),
        "the last verified backup was removed after a check that never read it"
    );
}

fn check(instance: &Path, id: &str) -> String {
    let programs = tempfile::tempdir().unwrap();
    fs::create_dir(programs.path().join("bin")).unwrap();
    for tool in ["postgres", "initdb"] {
        fs::write(programs.path().join("bin").join(tool), b"").unwrap();
    }
    let bundle = bundled_db::cluster::Bundle::new(programs.path()).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    moss_backup::drill::verify(instance, &bundle, id, scratch.path(), None)
        .err()
        .expect("a fixture archive never passes a check")
}

fn entry(instance: &Path, id: &str) -> Entry {
    ledger::find(instance, id).unwrap()
}

/// F-07-9: a check that fails on unchanged bytes keeps the mark those bytes earned.
#[test]
fn a_failed_check_of_an_unchanged_archive_keeps_its_verified_mark() {
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "good", 100 * DAY, true);
    let error = check(root.path(), "good");
    assert!(!error.contains("ledger"), "{error}");
    assert!(entry(root.path(), "good").verified);
    assert!(!entry(root.path(), "good").verify_failed);
}

#[test]
fn a_changed_or_missing_archive_loses_its_verified_mark() {
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "changed", 100 * DAY, true);
    add_backup(root.path(), "missing", 101 * DAY, true);
    fs::write(
        ledger::archive_path(root.path(), "changed").unwrap(),
        b"other bytes",
    )
    .unwrap();
    fs::remove_file(ledger::archive_path(root.path(), "missing").unwrap()).unwrap();
    for id in ["changed", "missing"] {
        check(root.path(), id);
        assert!(!entry(root.path(), id).verified, "{id}");
        assert!(entry(root.path(), id).verify_failed, "{id}");
    }
}

/// F-07-9: a file that opens but cannot be read through cannot be restored from.
#[cfg(unix)]
#[test]
fn an_archive_that_cannot_be_read_through_loses_its_verified_mark() {
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "unreadable", 100 * DAY, true);
    let archive = ledger::archive_path(root.path(), "unreadable").unwrap();

    // A directory opens like a file and fails on the first read.
    fs::remove_file(&archive).unwrap();
    fs::create_dir(&archive).unwrap();

    check(root.path(), "unreadable");
    assert!(!entry(root.path(), "unreadable").verified);
    assert!(entry(root.path(), "unreadable").verify_failed);
}
