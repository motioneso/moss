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

/// Builds a fake `gh` binary that supports `secret list` (returning `list_json`) and
/// `secret set` (recording every call's exact argv and stdin into `log_dir`, optionally
/// failing on `fail_set_on` with an error that echoes stdin to stderr).
#[cfg(unix)]
fn make_fake_gh(
    dir: &Path,
    log_dir: &Path,
    list_json: &str,
    fail_set_on: Option<usize>,
) -> PathBuf {
    fs::create_dir_all(log_dir).unwrap();
    let script = dir.join("fake-gh");
    let fail_clause = match fail_set_on {
        Some(n) => format!(
            "if [ \"$n\" -eq {n} ]; then\n\
               input=$(cat \"$log_dir/call-$n.stdin\")\n\
               printf 'simulated gh failure on call %s echoing stdin: %s\\n' \"$n\" \"$input\" >&2\n\
               exit 2\n\
             fi\n"
        ),
        None => String::new(),
    };
    let body = format!(
        "#!/bin/sh\n\
         set -eu\n\
         log_dir=\"{log_dir}\"\n\
         if [ \"${{1:-}}\" = \"secret\" ] && [ \"${{2:-}}\" = \"list\" ]; then\n\
           printf '%s\\0' \"$@\" > \"$log_dir/list.argv\"\n\
           printf '%s' '{list_json}'\n\
           exit 0\n\
         fi\n\
         count_file=\"$log_dir/count\"\n\
         n=0\n\
         if [ -f \"$count_file\" ]; then n=$(cat \"$count_file\"); fi\n\
         n=$((n + 1))\n\
         printf '%s' \"$n\" > \"$count_file\"\n\
         printf '%s\\0' \"$@\" > \"$log_dir/call-$n.argv\"\n\
         cat > \"$log_dir/call-$n.stdin\"\n\
         {fail_clause}",
        log_dir = log_dir.display(),
        list_json = list_json,
        fail_clause = fail_clause,
    );
    write_executable(&script, &body);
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
    let fake_gh = make_fake_gh(root, &log_dir, "[]", None);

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

    // Check stdout reports the four secret names and public halves (ASCII only, no em dashes).
    let stdout_str = String::from_utf8(result.stdout.clone()).unwrap();
    assert!(
        stdout_str.is_ascii(),
        "stdout should stay plain ASCII for terminal portability"
    );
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

    // Verify `gh secret list` ran before setting secrets.
    let list_argv: Vec<String> = fs::read(log_dir.join("list.argv"))
        .unwrap()
        .split(|b| *b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8(part.to_vec()).unwrap())
        .collect();
    assert_eq!(
        list_argv,
        [
            "secret",
            "list",
            "--app",
            "actions",
            "--repo",
            "motioneso/moss-test",
            "--json",
            "name",
        ]
    );

    // Verify all four fake gh `secret set` invocations used stdin and exact arguments.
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

    // A feed signed with a different Ed25519 key (same key ID) must FAIL signature verification.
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
    let other_stderr = String::from_utf8_lossy(&check_other.stderr);
    assert!(
        other_stderr.contains("The signature does not match"),
        "expected signature mismatch error, got: {other_stderr}"
    );

    // A feed signed with the module registry key must also FAIL signature verification.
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
    let cross_stderr = String::from_utf8_lossy(&check_cross.stderr);
    assert!(
        cross_stderr.contains("The signature does not match"),
        "expected signature mismatch error, got: {cross_stderr}"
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
    let wrong_reg_err = trust::verify(registry_public, registry_payload, &wrong_reg_sig)
        .unwrap_err()
        .to_string();
    assert!(
        wrong_reg_err.contains("The signature does not match"),
        "unexpected registry verification error: {wrong_reg_err}"
    );

    let app_der = STANDARD.decode(app_private.trim()).unwrap();
    let app_pair = Ed25519KeyPair::from_pkcs8(&app_der).unwrap();
    let cross_reg_sig = STANDARD.encode(app_pair.sign(registry_payload).as_ref());
    let cross_reg_err = trust::verify(registry_public, registry_payload, &cross_reg_sig)
        .unwrap_err()
        .to_string();
    assert!(
        cross_reg_err.contains("The signature does not match"),
        "unexpected cross-key registry error: {cross_reg_err}"
    );
}

#[cfg(unix)]
#[test]
fn refuses_to_overwrite_existing_github_secrets_unless_replace_existing_is_passed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let log_dir = root.join("gh-log");
    let fake_gh = make_fake_gh(
        root,
        &log_dir,
        r#"[{"name":"MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY"},{"name":"OTHER_SECRET"}]"#,
        None,
    );

    let keys_dir = root.join("keys-blocked");
    let blocked = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&keys_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&fake_gh)
        .output()
        .unwrap();
    assert!(!blocked.status.success());
    let stderr = String::from_utf8_lossy(&blocked.stderr);
    assert!(
        stderr.contains("MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY"),
        "stderr must name the existing secret: {stderr}"
    );
    assert!(
        !keys_dir.exists(),
        "must not create output folder when secrets already exist"
    );
    assert!(
        !log_dir.join("count").exists(),
        "must not call gh secret set when secrets already exist"
    );

    // Explicit --replace-existing permits replacing them intentionally.
    let replaced_dir = root.join("keys-replaced");
    let replaced = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&replaced_dir)
        .args([
            "--repo",
            "motioneso/moss-test",
            "--replace-existing",
            "--gh",
        ])
        .arg(&fake_gh)
        .output()
        .unwrap();
    assert!(
        replaced.status.success(),
        "--replace-existing failed: {}",
        String::from_utf8_lossy(&replaced.stderr)
    );
    assert_eq!(fs::read_to_string(log_dir.join("count")).unwrap(), "4");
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
    let fake_gh = make_fake_gh(&bin_dir, &log_dir, "[]", None);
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
    let fake_gh = make_fake_gh(root, &log_dir, "[]", None);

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

    // 5. Missing gh binary fails cleanly before creating any key files and includes the OS cause.
    let missing_gh_dir = root.join("missing-gh-dir");
    let missing = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&missing_gh_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(root.join("no-such-gh"))
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(
        !missing_gh_dir.exists(),
        "missing gh must fail before creating key folder"
    );
    let missing_err = String::from_utf8_lossy(&missing.stderr);
    assert!(
        missing_err.contains("No such file or directory"),
        "expected underlying OS error in stderr, got: {missing_err}"
    );
}

#[cfg(unix)]
#[test]
fn failed_gh_exits_nonzero_and_redacts_echoed_private_key() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let keys_dir = root.join("keys-on-gh-error");
    let log_dir = root.join("gh-log");
    let failing_gh = make_fake_gh(root, &log_dir, "[]", Some(1));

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
    assert!(
        stderr_str.contains("Secrets already updated in motioneso/moss-test: none"),
        "expected summary of already-updated secrets, got: {stderr_str}"
    );
}

#[cfg(unix)]
#[test]
fn partial_upload_failure_reports_completed_secrets_and_redacts_echoed_key() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let keys_dir = root.join("keys-on-partial-error");
    let log_dir = root.join("gh-log");
    // Succeed on calls 1 and 2 (registry private + key ID), fail on call 3 (app private key).
    let failing_gh = make_fake_gh(root, &log_dir, "[]", Some(3));

    let out = Command::new(env!("CARGO_BIN_EXE_moss-signing-keys"))
        .args(["--out"])
        .arg(&keys_dir)
        .args(["--repo", "motioneso/moss-test", "--gh"])
        .arg(&failing_gh)
        .output()
        .unwrap();

    assert!(!out.status.success());

    let registry_private = fs::read_to_string(keys_dir.join("registry-private.b64")).unwrap();
    let app_private = fs::read_to_string(keys_dir.join("app-private.b64")).unwrap();
    for (name, secret) in [("registry", &registry_private), ("app", &app_private)] {
        assert_no_private_material(&format!("partial stdout ({name})"), &out.stdout, secret);
        assert_no_private_material(&format!("partial stderr ({name})"), &out.stderr, secret);
    }

    let stderr_str = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr_str.contains("Set GitHub secret: MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY")
            && stderr_str.contains("Set GitHub secret: MOSS_RUST_REGISTRY_SIGNING_KEY_ID"),
        "expected completed secrets logged to stderr, got: {stderr_str}"
    );
    assert!(
        stderr_str.contains(
            "Secrets already updated in motioneso/moss-test: MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY, MOSS_RUST_REGISTRY_SIGNING_KEY_ID"
        ),
        "expected already-updated summary in stderr, got: {stderr_str}"
    );
    assert!(
        stderr_str.contains("MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY")
            && stderr_str.contains("[REDACTED]"),
        "expected failed secret name and redacted stderr detail, got: {stderr_str}"
    );
}
