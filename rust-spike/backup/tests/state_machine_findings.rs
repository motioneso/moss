//! Proofs for the state machine audit. Each ignored test fails while its finding is open.
//! Findings are described in docs/architecture/state-machines.md.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use moss_backup::import;
use moss_backup::ledger::{self, Entry};
use moss_backup::settings::{self, Settings};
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
            last_check_failed: false,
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
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "good", 100 * DAY, true);
    add_newer(root.path());
    let archive = ledger::archive_path(root.path(), "good").unwrap();
    assert!(archive
        .to_string_lossy()
        .ends_with(moss_backup::ARCHIVE_SUFFIX));
    let bytes = fs::read(&archive).unwrap();

    // A link to itself cannot be opened by anyone, root included.
    fs::remove_file(&archive).unwrap();
    std::os::unix::fs::symlink(&archive, &archive).unwrap();
    let error = check(root.path(), "good");
    assert!(error.contains("symbolic link"), "{error}");
    fs::remove_file(&archive).unwrap();
    fs::write(&archive, bytes).unwrap();

    ledger::prune(root.path()).unwrap();
    assert!(
        archive.exists(),
        "the last verified backup was removed after a check that never read it"
    );
    assert!(entry(root.path(), "good").verified);
    assert!(entry(root.path(), "good").last_check_failed);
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
    assert!(entry(root.path(), "good").last_check_failed);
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

/// Sixty newer unverified backups, so only the verified rules protect an old one.
fn add_newer(instance: &Path) {
    for day in 0..60 {
        add_backup(instance, &format!("newer-{day}"), (200 + day) * DAY, false);
    }
}

/// F-07-9: a read can fail once on an archive that is whole.
#[test]
fn a_read_that_fails_once_does_not_cost_the_only_verified_backup() {
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "good", 100 * DAY, true);
    add_newer(root.path());
    let archive = ledger::archive_path(root.path(), "good").unwrap();
    let bytes = fs::read(&archive).unwrap();

    // A directory fails the check's reads. The file then comes back unchanged.
    fs::remove_file(&archive).unwrap();
    fs::create_dir(&archive).unwrap();
    check(root.path(), "good");
    assert!(entry(root.path(), "good").verified);
    assert!(entry(root.path(), "good").last_check_failed);
    fs::remove_dir(&archive).unwrap();
    fs::write(&archive, bytes).unwrap();

    ledger::prune(root.path()).unwrap();
    assert!(archive.exists(), "the only verified backup was removed");
}

/// F-07-9: a backup that now fails its check must not push out one that has not.
#[test]
fn a_verified_backup_that_fails_a_check_does_not_cost_an_older_one() {
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "older", 100 * DAY, true);
    add_backup(root.path(), "failing", 101 * DAY, true);
    add_newer(root.path());

    check(root.path(), "failing");

    ledger::prune(root.path()).unwrap();
    for id in ["older", "failing"] {
        let archive = ledger::archive_path(root.path(), id).unwrap();
        assert!(archive.exists(), "{id} was removed");
    }
}

#[test]
fn marking_verified_clears_the_failed_check_flag() {
    let root = tempfile::tempdir().unwrap();
    add_backup(root.path(), "good", 100 * DAY, true);
    check(root.path(), "good");
    ledger::set_verified(root.path(), "good", true).unwrap();
    assert!(!entry(root.path(), "good").last_check_failed);
}
