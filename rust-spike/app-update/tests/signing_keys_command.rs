use base64::{engine::general_purpose::STANDARD, Engine};
use moss_app_update::trust;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(unix)]
fn write_executable(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(unix)]
fn make_fake_gh(dir: &Path, log_dir: &Path) -> PathBuf {
    fs::create_dir_all(log_dir).unwrap();
    let script = dir.join("fake-gh");
    let body = format!(
        "#!/bin/sh\n\
         set -eu\n\
         log_dir=\"{}\"\n\
         count_file=\"$log_dir/count\"\n\
         n=0\n\
         if [ -f \"$count_file\" ]; then n=$(cat \"$count_file\"); fi\n\
         n=$((n + 1))\n\
         printf '%s' \"$n\" > \"$count_file\"\n\
         printf '%s\\0' \"$@\" > \"$log_dir/call-$n.argv\"\n\
         cat > \"$log_dir/call-$n.stdin\"\n",
        log_dir.display()
    );
    write_executable(&script, &body);
    script
}

#[cfg(unix)]
fn make_echoing_failing_gh(dir: &Path) -> PathBuf {
    let script = dir.join("failing-gh");
    let body = "#!/bin/sh\n\
                set -eu\n\
                input=$(cat)\n\
                printf 'simulated gh failure echoing stdin: %s\\n' \"$input\" >&2\n\
                exit 2\n";
    write_executable(&script, body);
    script
}

fn parse_labeled_values(stdout: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = trimmed.split_once(": ") {
            map.insert(key.to_owned(), value.to_owned());
        }
    }
    map
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn assert_no_private_material(label: &str, haystack: &[u8], private_b64: &str) {
    let der = STANDARD.decode(private_b64).unwrap();
    assert_eq!(der.len(), 83, "expected 83-byte PKCS#8 v2 DER");
    let pair = Ed25519KeyPair::from_pkcs8(&der).unwrap();
    let seed = &der[16..48];
    assert!(
        Ed25519KeyPair::from_seed_and_public_key(seed, pair.public_key().as_ref()).is_ok(),
        "expected bytes [16..48] to be the 32-byte Ed25519 private seed"
    );
    let seed_b64 = STANDARD.encode(seed);
    let seed_slice_in_pkcs8_b64 = &private_b64[24..56];

    assert!(
        !contains_bytes(haystack, private_b64.as_bytes()),
        "full base64 private key leaked into {label}"
    );
    assert!(
        !contains_bytes(haystack, &der),
        "raw PKCS#8 DER private key leaked into {label}"
    );
    assert!(
        !contains_bytes(haystack, seed),
        "raw 32-byte Ed25519 seed leaked into {label}"
    );
    assert!(
        !contains_bytes(haystack, seed_b64.as_bytes()),
        "base64 Ed25519 seed leaked into {label}"
    );
    assert!(
        !contains_bytes(haystack, seed_slice_in_pkcs8_b64.as_bytes()),
        "base64 private seed slice leaked into {label}"
    );
}

#[cfg(unix)]
#[test]
fn command_generates_keys_sets_secrets_via_stdin_verifies_feeds_and_never_leaks_private_material() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let keys_dir = root.join("private-keys");
    let log_dir = root.join("gh-log");
    let fake_gh = make_fake_gh(root, &log_dir);

    let result = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&keys_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&fake_gh)
        .output()
        .unwrap();

    assert!(
        result.status.success(),
        "moss-signing-keys failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );

    // Output directory and private key files must be owner-only.
    let dir_mode = fs::symlink_metadata(&keys_dir)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700, "private key directory must be 0700");

    let mut written_files: Vec<_> = fs::read_dir(&keys_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    written_files.sort();
    assert_eq!(written_files, ["app-private.b64", "registry-private.b64"]);

    let registry_private = fs::read_to_string(keys_dir.join("registry-private.b64")).unwrap();
    let app_private = fs::read_to_string(keys_dir.join("app-private.b64")).unwrap();
    for name in ["registry-private.b64", "app-private.b64"] {
        let mode = fs::symlink_metadata(keys_dir.join(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "{name} must be owner-only (0600)");
    }
    assert_eq!(registry_private.len(), 112);
    assert_eq!(app_private.len(), 112);
    assert!(!registry_private.contains('\n') && !registry_private.contains('\r'));
    assert!(!app_private.contains('\n') && !app_private.contains('\r'));
    assert_ne!(
        registry_private, app_private,
        "registry and app update private keys must be distinct"
    );

    // Check stdout reports the four secret names and public halves.
    let stdout_str = String::from_utf8(result.stdout.clone()).unwrap();
    for secret_name in [
        "MOSS_RUST_REGISTRY_SIGNING_KEY_ID",
        "MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY",
        "MOSS_APP_UPDATE_SIGNING_KEY_ID",
        "MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY",
    ] {
        assert!(
            stdout_str.contains(secret_name),
            "stdout missing secret name {secret_name}"
        );
    }

    let values = parse_labeled_values(&stdout_str);
    let registry_key_id = values.get("registry_key_id").expect("registry_key_id");
    let registry_public = values
        .get("registry_public_key")
        .expect("registry_public_key");
    let app_key_id = values.get("app_update_key_id").expect("app_update_key_id");
    let app_public = values
        .get("app_update_public_key")
        .expect("app_update_public_key");

    assert_eq!(registry_key_id, "moss-registry-2026");
    assert_eq!(app_key_id, "moss-app-2026");
    assert_eq!(registry_public.len(), 44);
    assert_eq!(app_public.len(), 44);
    assert_ne!(registry_public, app_public);

    // Verify all four fake gh invocations used stdin and exact arguments.
    let call_count: usize = fs::read_to_string(log_dir.join("count"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(call_count, 4, "expected 4 gh secret set calls");

    let mut received_secrets = BTreeMap::new();
    let mut all_gh_argv_bytes = Vec::new();
    let mut parsed_argvs = Vec::new();
    for idx in 1..=call_count {
        let raw_argv = fs::read(log_dir.join(format!("call-{idx}.argv"))).unwrap();
        all_gh_argv_bytes.extend_from_slice(&raw_argv);
        let argv: Vec<String> = raw_argv
            .split(|b| *b == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8(part.to_vec()).unwrap())
            .collect();
        parsed_argvs.push((idx, argv));
    }

    // No private material may reach stdout, stderr, or any fake gh argv.
    for (name, secret) in [("registry", &registry_private), ("app", &app_private)] {
        assert_no_private_material(&format!("stdout ({name})"), &result.stdout, secret);
        assert_no_private_material(&format!("stderr ({name})"), &result.stderr, secret);
        assert_no_private_material(
            &format!("fake gh argv ({name})"),
            &all_gh_argv_bytes,
            secret,
        );
    }

    for (idx, argv) in parsed_argvs {
        assert_eq!(argv.len(), 7, "unexpected gh argv: {argv:?}");
        assert_eq!(argv[0], "secret");
        assert_eq!(argv[1], "set");
        assert_eq!(argv[3], "--app");
        assert_eq!(argv[4], "actions");
        assert_eq!(argv[5], "--repo");
        assert_eq!(argv[6], "motioneso/moss-test");
        let stdin_val = fs::read_to_string(log_dir.join(format!("call-{idx}.stdin"))).unwrap();
        received_secrets.insert(argv[2].clone(), stdin_val);
    }

    assert_eq!(
        received_secrets
            .get("MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY")
            .unwrap(),
        &registry_private
    );
    assert_eq!(
        received_secrets
            .get("MOSS_RUST_REGISTRY_SIGNING_KEY_ID")
            .unwrap(),
        "moss-registry-2026"
    );
    assert_eq!(
        received_secrets
            .get("MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY")
            .unwrap(),
        &app_private
    );
    assert_eq!(
        received_secrets
            .get("MOSS_APP_UPDATE_SIGNING_KEY_ID")
            .unwrap(),
        "moss-app-2026"
    );

    // Prove an app update feed signed with the made key (taken from fake gh stdin)
    // verifies against ONLY the printed public half.
    let artifact = root.join("moss-artifact");
    fs::write(&artifact, b"signed-release-bytes").unwrap();
    let release_input = root.join("release-input.json");
    fs::write(
        &release_input,
        serde_json::json!([{
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "version": "1.2.3",
            "url": "https://github.com/motioneso/moss/releases/download/v1.2.3/moss",
            "file": artifact,
            "schemaMin": 40,
            "schemaMax": 45
        }])
        .to_string(),
    )
    .unwrap();

    let made_feed = root.join("feed-made");
    let sign_made = Command::new(env!("CARGO_BIN_EXE_moss-app-update"))
        .args(["release"])
        .arg(&release_input)
        .arg(&made_feed)
        .args(["1", "--configured-key"])
        .env(
            "MOSS_APP_UPDATE_SIGNING_KEY_ID",
            received_secrets
                .get("MOSS_APP_UPDATE_SIGNING_KEY_ID")
                .unwrap(),
        )
        .env(
            "MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY",
            received_secrets
                .get("MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY")
                .unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        sign_made.status.success(),
        "signing app update feed with generated key failed: {}",
        String::from_utf8_lossy(&sign_made.stderr)
    );
    assert_eq!(
        fs::read_to_string(made_feed.join("public-key.txt"))
            .unwrap()
            .trim(),
        app_public
    );

    let pinned_app_public = root.join("pinned-app-public-key.txt");
    fs::write(&pinned_app_public, app_public).unwrap();

    let check_made = Command::new(env!("CARGO_BIN_EXE_moss-app-update"))
        .args(["check"])
        .arg(&made_feed)
        .arg(app_key_id)
        .arg(&pinned_app_public)
        .arg(root.join("seen-made.json"))
        .arg("42")
        .arg(&artifact)
        .output()
        .unwrap();
    assert!(
        check_made.status.success(),
        "feed signed with made app key must verify against printed public half: {}",
        String::from_utf8_lossy(&check_made.stderr)
    );

    // A feed signed with a different Ed25519 key (same key ID) must FAIL against the printed public half.
    let other_pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let other_feed = root.join("feed-other");
    let sign_other = Command::new(env!("CARGO_BIN_EXE_moss-app-update"))
        .args(["release"])
        .arg(&release_input)
        .arg(&other_feed)
        .args(["2", "--configured-key"])
        .env("MOSS_APP_UPDATE_SIGNING_KEY_ID", app_key_id)
        .env(
            "MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY",
            STANDARD.encode(other_pkcs8.as_ref()),
        )
        .output()
        .unwrap();
    assert!(sign_other.status.success());

    let check_other = Command::new(env!("CARGO_BIN_EXE_moss-app-update"))
        .args(["check"])
        .arg(&other_feed)
        .arg(app_key_id)
        .arg(&pinned_app_public)
        .arg(root.join("seen-other.json"))
        .arg("42")
        .arg(&artifact)
        .output()
        .unwrap();
    assert!(
        !check_other.status.success(),
        "feed signed with a different key must fail verification"
    );

    // A feed signed with the module registry key must also FAIL against the app update public half.
    let cross_feed = root.join("feed-registry-key");
    let sign_cross = Command::new(env!("CARGO_BIN_EXE_moss-app-update"))
        .args(["release"])
        .arg(&release_input)
        .arg(&cross_feed)
        .args(["3", "--configured-key"])
        .env("MOSS_APP_UPDATE_SIGNING_KEY_ID", app_key_id)
        .env(
            "MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY",
            received_secrets
                .get("MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY")
                .unwrap(),
        )
        .output()
        .unwrap();
    assert!(sign_cross.status.success());

    let check_cross = Command::new(env!("CARGO_BIN_EXE_moss-app-update"))
        .args(["check"])
        .arg(&cross_feed)
        .arg(app_key_id)
        .arg(&pinned_app_public)
        .arg(root.join("seen-cross.json"))
        .arg("42")
        .arg(&artifact)
        .output()
        .unwrap();
    assert!(
        !check_cross.status.success(),
        "feed signed with the registry key must fail against the app update public key"
    );

    // Prove the module registry key parses identically to rust-spike/module-publisher/src/release.rs
    // and verifies against the printed registry public half while rejecting other keys.
    let reg_der = STANDARD
        .decode(
            received_secrets
                .get("MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY")
                .unwrap()
                .trim(),
        )
        .unwrap();
    let reg_pair = Ed25519KeyPair::from_pkcs8(&reg_der).unwrap();
    assert_eq!(
        STANDARD.encode(reg_pair.public_key().as_ref()),
        *registry_public
    );

    let registry_payload = br#"{"serial":1,"signingKey":"moss-registry-2026","modules":[]}"#;
    let reg_sig = STANDARD.encode(reg_pair.sign(registry_payload).as_ref());
    trust::verify(registry_public, registry_payload, &reg_sig).unwrap();

    let other_pair = Ed25519KeyPair::from_pkcs8(other_pkcs8.as_ref()).unwrap();
    let wrong_reg_sig = STANDARD.encode(other_pair.sign(registry_payload).as_ref());
    assert!(
        trust::verify(registry_public, registry_payload, &wrong_reg_sig).is_err(),
        "registry index signed with a different key must fail verification"
    );

    let app_der = STANDARD.decode(app_private.trim()).unwrap();
    let app_pair = Ed25519KeyPair::from_pkcs8(&app_der).unwrap();
    let cross_reg_sig = STANDARD.encode(app_pair.sign(registry_payload).as_ref());
    assert!(
        trust::verify(registry_public, registry_payload, &cross_reg_sig).is_err(),
        "registry index signed with the app update key must fail verification"
    );
}

#[cfg(unix)]
#[test]
fn existing_empty_folder_is_tightened_to_0700_and_gh_works_via_path() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let keys_dir = root.join("existing-empty");
    fs::create_dir(&keys_dir).unwrap();
    fs::set_permissions(&keys_dir, fs::Permissions::from_mode(0o755)).unwrap();

    let bin_dir = root.join("bin");
    fs::create_dir(&bin_dir).unwrap();
    let log_dir = root.join("gh-log");
    let fake_gh = make_fake_gh(&bin_dir, &log_dir);
    fs::rename(&fake_gh, bin_dir.join("gh")).unwrap();

    let path_env = match std::env::var_os("PATH") {
        Some(existing) => {
            let mut joined = std::ffi::OsString::from(bin_dir.as_os_str());
            joined.push(":");
            joined.push(existing);
            joined
        }
        None => std::ffi::OsString::from(bin_dir.as_os_str()),
    };

    let result = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&keys_dir)
        .args(["--repo", "motioneso/moss-test"])
        .env("PATH", path_env)
        .output()
        .unwrap();

    assert!(
        result.status.success(),
        "moss-signing-keys via PATH failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let dir_mode = fs::symlink_metadata(&keys_dir)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700, "existing folder must be tightened to 0700");
    assert_eq!(
        fs::read_to_string(log_dir.join("count")).unwrap(),
        "4",
        "expected 4 gh secret set calls via PATH"
    );
}

#[cfg(unix)]
#[test]
fn refuses_existing_files_symlinks_git_repos_and_invalid_options() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let log_dir = root.join("gh-log");
    let fake_gh = make_fake_gh(root, &log_dir);

    // 1. Existing non-empty folder (key file or unrelated file) must be refused untouched.
    let existing_dir = root.join("existing");
    fs::create_dir(&existing_dir).unwrap();
    fs::write(existing_dir.join("registry-private.b64"), "keep-me").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&existing_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&fake_gh)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        fs::read_to_string(existing_dir.join("registry-private.b64")).unwrap(),
        "keep-me"
    );
    assert!(!log_dir.join("count").exists(), "gh must not be called");

    let unrelated_dir = root.join("unrelated-non-empty");
    fs::create_dir(&unrelated_dir).unwrap();
    fs::write(unrelated_dir.join("notes.txt"), "existing").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&unrelated_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&fake_gh)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!unrelated_dir.join("registry-private.b64").exists());
    assert!(!log_dir.join("count").exists(), "gh must not be called");

    // 2. Output folder symlink is refused.
    let target_dir = root.join("real-target");
    fs::create_dir(&target_dir).unwrap();
    let link_dir = root.join("link-target");
    std::os::unix::fs::symlink(&target_dir, &link_dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&link_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&fake_gh)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!log_dir.join("count").exists(), "gh must not be called");

    // 3. Output folder inside a git repository is refused.
    let fake_repo = root.join("fake-repo");
    fs::create_dir_all(fake_repo.join(".git")).unwrap();
    let inside_repo = fake_repo.join("keys");
    let out = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&inside_repo)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&fake_gh)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!inside_repo.exists());
    assert!(!log_dir.join("count").exists(), "gh must not be called");

    // 4. Invalid repo / key IDs are refused before creating files or calling gh.
    let fresh_dir = root.join("should-not-exist");
    for bad_args in [
        vec!["--repo", "-bad/repo"],
        vec!["--repo", "motioneso/moss", "--registry-key-id", "Bad-Upper"],
        vec![
            "--repo",
            "motioneso/moss",
            "--registry-key-id",
            "same-id",
            "--app-key-id",
            "same-id",
        ],
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"));
        cmd.arg("--out")
            .arg(&fresh_dir)
            .args(&bad_args)
            .arg("--gh")
            .arg(&fake_gh);
        let out = cmd.output().unwrap();
        assert!(!out.status.success(), "expected failure for {bad_args:?}");
        assert!(!fresh_dir.exists());
        assert!(!log_dir.join("count").exists(), "gh must not be called");
    }
}

#[cfg(unix)]
#[test]
fn failed_gh_exits_nonzero_and_redacts_echoed_private_key() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let keys_dir = root.join("keys-on-gh-error");
    let failing_gh = make_echoing_failing_gh(root);

    let out = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&keys_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&failing_gh)
        .output()
        .unwrap();

    assert!(!out.status.success(), "must fail when gh exits non-zero");

    let registry_private = fs::read_to_string(keys_dir.join("registry-private.b64")).unwrap();
    let app_private = fs::read_to_string(keys_dir.join("app-private.b64")).unwrap();

    for (name, secret) in [("registry", &registry_private), ("app", &app_private)] {
        assert_no_private_material(&format!("error stdout ({name})"), &out.stdout, secret);
        assert_no_private_material(&format!("error stderr ({name})"), &out.stderr, secret);
    }

    let stderr_str = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr_str.contains("[REDACTED]"),
        "expected echoed secret to be redacted in stderr, got: {stderr_str}"
    );
}
