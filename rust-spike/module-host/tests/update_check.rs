mod common;
use moss_module_host::{
    archive::pack,
    store::{check_installed, Installed, State},
    trust,
};
use safety_core::secret::Secret;

fn installed(data: &std::path::Path, code: Vec<u8>) -> State {
    let manifest = common::manifest("1.0.0");
    let mut files = common::files(&manifest);
    files.insert("code/module.wasm".into(), code);
    let bytes = pack(&files).unwrap();
    let digest = trust::digest(&bytes);
    let blobs = data.join("modules/blobs/sha256");
    std::fs::create_dir_all(&blobs).unwrap();
    std::fs::write(blobs.join(&digest), bytes).unwrap();
    let mut state = State::default();
    state.installed.insert(
        manifest.id.clone(),
        Installed {
            manifest,
            local_owner: None,
            digest,
            publisher_key: String::new(),
            publisher_public_key: String::new(),
            registry: String::new(),
            pin: None,
            skipped_digest: None,
            previous: None,
            disabled: None,
            revocations: Vec::new(),
        },
    );
    state
}

fn check(data: &std::path::Path, state: &State) -> bool {
    let key = Secret::new("test-only-cache-key-with-thirty-two-bytes");
    let cache = Some((data.join("compiled-code"), key));
    check_installed(data, state, &"0.1.0".parse().unwrap(), cache).is_ok()
}

#[test]
fn a_good_module_passes_and_keeps_its_compiled_code() {
    let data = tempfile::tempdir().unwrap();
    let state = installed(data.path(), common::wasm());
    assert!(check(data.path(), &state));
    let kept = std::fs::read_dir(data.path().join("compiled-code")).unwrap();
    assert_eq!(kept.count(), 1);
}

#[test]
fn a_module_that_cannot_compile_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let state = installed(data.path(), b"not a component".to_vec());
    assert!(!check(data.path(), &state));
}

#[test]
fn a_damaged_package_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let state = installed(data.path(), common::wasm());
    let digest = &state.installed.values().next().unwrap().digest;
    let blob = data.path().join("modules/blobs/sha256").join(digest);
    std::fs::write(blob, b"damaged").unwrap();
    assert!(!check(data.path(), &state));
}
