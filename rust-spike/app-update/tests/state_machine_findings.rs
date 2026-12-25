//! Proofs for the state machine audit. Each ignored test fails while its finding is open.
//! Findings are described in docs/architecture/state-machines.md.

use moss_app_update::{load_seen, save_seen, Seen};

/// F-06-1: a check killed between creating and renaming its temporary file.
#[test]
#[ignore = "state machine audit finding F-06-1"]
fn a_killed_update_check_does_not_block_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-seen.json");
    // The state a kill leaves: the temporary file exists and was never renamed.
    std::fs::write(path.with_extension("next"), b"{").unwrap();

    let seen = Seen {
        serial: 7,
        index_digest: "digest".into(),
        key_fingerprint: "key".into(),
    };
    let saved = save_seen(&path, &seen);
    assert!(saved.is_ok(), "the next check must save: {saved:?}");
    assert_eq!(load_seen(&path).unwrap(), seen);
}
