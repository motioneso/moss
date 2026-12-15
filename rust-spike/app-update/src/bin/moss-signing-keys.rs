//! Operator command for Ruling D4: generate the real module-registry and app-update
//! Ed25519 signing keys in one sitting, write owner-only private backups to a chosen
//! folder, set the four GitHub Actions secrets through `gh secret set` via stdin, and
//! print only the public halves and secret names.
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use moss_app_update::trust;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs::{self, DirBuilder, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const REGISTRY_KEY_ID_SECRET: &str = "MOSS_RUST_REGISTRY_SIGNING_KEY_ID";
const REGISTRY_PRIVATE_KEY_SECRET: &str = "MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY";
const APP_KEY_ID_SECRET: &str = "MOSS_APP_UPDATE_SIGNING_KEY_ID";
const APP_PRIVATE_KEY_SECRET: &str = "MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY";

const ALL_SECRET_NAMES: [&str; 4] = [
    REGISTRY_KEY_ID_SECRET,
    REGISTRY_PRIVATE_KEY_SECRET,
    APP_KEY_ID_SECRET,
    APP_PRIVATE_KEY_SECRET,
];

/// Must match `moss_module_host::trust::RELEASE_REGISTRY_KEY_ID` (kept local so `moss-app-update`
/// stays free of `moss-module-host` and its Wasm runtime).
const DEFAULT_REGISTRY_KEY_ID: &str = "moss-registry-2026";
const DEFAULT_APP_KEY_ID: &str = moss_app_update::RELEASE_SIGNING_KEY_ID;

const REGISTRY_PRIVATE_FILE: &str = "registry-private.b64";
const APP_PRIVATE_FILE: &str = "app-private.b64";

struct SecretBuf(Vec<u8>);

impl SecretBuf {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn as_str(&self) -> Result<&str> {
        std::str::from_utf8(&self.0).context("Secret buffer is not UTF-8")
    }
}

impl Drop for SecretBuf {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

struct GeneratedKey {
    private_b64: SecretBuf,
    seed_b64: SecretBuf,
    public_b64: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    out: PathBuf,
    repo: String,
    registry_key_id: String,
    app_key_id: String,
    gh: PathBuf,
    replace_existing: bool,
}

#[derive(Deserialize)]
struct SecretListEntry {
    name: String,
}

fn usage() -> &'static str {
    "Usage: moss-signing-keys --out <PRIVATE_DIR> --repo <OWNER/REPO> \
     [--registry-key-id <ID>] [--app-key-id <ID>] [--replace-existing] [--gh <PATH>]\n\
     \n\
     Generates two distinct Ed25519 PKCS#8 v2 signing keys (module registry and app update),\n\
     writes each private half to an owner-only file in <PRIVATE_DIR>, sets the four GitHub\n\
     Actions repository secrets via `gh secret set` reading stdin, and prints only the public\n\
     halves, key IDs, secret names, and backup file paths.\n\
     \n\
     Refuses to overwrite existing signing secrets unless --replace-existing is passed.\n\
     \n\
     Defaults:\n\
       --registry-key-id  moss-registry-2026\n\
       --app-key-id       moss-app-2026\n\
       --gh               gh"
}

/// Exact identifier rule enforced by `rust-spike/module-host/src/manifest.rs` and
/// `rust-spike/module-publisher/src/release.rs`. Kept local so `moss-app-update` does
/// not pull in `moss-module-host` and its Wasm runtime.
fn valid_key_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.split('.').all(|part| {
            !part.is_empty()
                && part.as_bytes()[0].is_ascii_lowercase()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn valid_repo(repo: &str) -> bool {
    let parts: Vec<&str> = repo.split('/').collect();
    if !matches!(parts.len(), 2 | 3) {
        return false;
    }
    parts.iter().all(|part| {
        !part.is_empty()
            && *part != "."
            && *part != ".."
            && !part.starts_with('-')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

fn parse_args(args: &[String]) -> Result<Option<Options>> {
    if args.is_empty() {
        bail!("{}", usage());
    }
    let mut out: Option<PathBuf> = None;
    let mut repo: Option<String> = None;
    let mut registry_key_id: Option<String> = None;
    let mut app_key_id: Option<String> = None;
    let mut gh: Option<PathBuf> = None;
    let mut replace_existing = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!("{}", usage());
                return Ok(None);
            }
            "--out" => {
                ensure!(out.is_none(), "Duplicate --out option");
                i += 1;
                let value = args.get(i).context("Missing value for --out")?;
                ensure!(!value.is_empty(), "Empty --out path");
                out = Some(PathBuf::from(value));
            }
            "--repo" => {
                ensure!(repo.is_none(), "Duplicate --repo option");
                i += 1;
                let value = args.get(i).context("Missing value for --repo")?;
                repo = Some(value.clone());
            }
            "--registry-key-id" => {
                ensure!(
                    registry_key_id.is_none(),
                    "Duplicate --registry-key-id option"
                );
                i += 1;
                let value = args.get(i).context("Missing value for --registry-key-id")?;
                registry_key_id = Some(value.clone());
            }
            "--app-key-id" => {
                ensure!(app_key_id.is_none(), "Duplicate --app-key-id option");
                i += 1;
                let value = args.get(i).context("Missing value for --app-key-id")?;
                app_key_id = Some(value.clone());
            }
            "--gh" => {
                ensure!(gh.is_none(), "Duplicate --gh option");
                i += 1;
                let value = args.get(i).context("Missing value for --gh")?;
                ensure!(!value.is_empty(), "Empty --gh path");
                gh = Some(PathBuf::from(value));
            }
            "--replace-existing" => {
                ensure!(!replace_existing, "Duplicate --replace-existing option");
                replace_existing = true;
            }
            other => bail!("Unknown option: {other}\n\n{}", usage()),
        }
        i += 1;
    }

    let out = out.context("Missing required --out <PRIVATE_DIR>")?;
    let repo = repo.context("Missing required --repo <OWNER/REPO>")?;
    let registry_key_id = registry_key_id.unwrap_or_else(|| DEFAULT_REGISTRY_KEY_ID.into());
    let app_key_id = app_key_id.unwrap_or_else(|| DEFAULT_APP_KEY_ID.into());
    let gh = gh.unwrap_or_else(|| PathBuf::from("gh"));

    ensure!(
        valid_repo(&repo),
        "Invalid --repo value (expected OWNER/REPO or HOST/OWNER/REPO)"
    );
    ensure!(
        valid_key_id(&registry_key_id),
        "Invalid --registry-key-id (use lowercase ASCII letters, digits, hyphens, and dots, starting with a letter)"
    );
    ensure!(
        valid_key_id(&app_key_id),
        "Invalid --app-key-id (use lowercase ASCII letters, digits, hyphens, and dots, starting with a letter)"
    );
    ensure!(
        registry_key_id != app_key_id,
        "Registry and app update key IDs must be different"
    );

    Ok(Some(Options {
        out,
        repo,
        registry_key_id,
        app_key_id,
        gh,
        replace_existing,
    }))
}

fn ensure_outside_git_repo(path: &Path) -> Result<()> {
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("Could not resolve folder {}", path.display()))?;
    for ancestor in canonical.ancestors() {
        if ancestor.join(".git").exists() {
            bail!(
                "Refusing to write private keys inside a git repository ({}); pick a private folder outside the repo",
                ancestor.display()
            );
        }
    }
    Ok(())
}

/// Validate `--out` without creating or modifying anything on disk yet.
fn check_output_dir(out: &Path) -> Result<()> {
    match fs::symlink_metadata(out) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink(),
                "Output folder must not be a symlink: {}",
                out.display()
            );
            ensure!(
                meta.is_dir(),
                "Output path already exists and is not a directory: {}",
                out.display()
            );
            ensure_outside_git_repo(out)?;
            ensure!(
                fs::read_dir(out)
                    .with_context(|| format!("Could not read folder {}", out.display()))?
                    .next()
                    .is_none(),
                "Output folder must be empty (refusing to mix private keys into an existing non-empty folder): {}",
                out.display()
            );
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let parent = out
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            ensure_outside_git_repo(parent)?;
        }
        Err(err) => {
            return Err(err).with_context(|| format!("Could not inspect {}", out.display()));
        }
    }
    Ok(())
}

fn find_existing_secrets(json_bytes: &[u8]) -> Result<Vec<String>> {
    let entries: Vec<SecretListEntry> = serde_json::from_slice(json_bytes)
        .context("Could not parse JSON output from `gh secret list --json name`")?;
    let present: BTreeSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    Ok(ALL_SECRET_NAMES
        .iter()
        .filter(|name| present.contains(*name))
        .map(|name| (*name).to_owned())
        .collect())
}

fn check_existing_secrets(opts: &Options) -> Result<()> {
    let output = Command::new(&opts.gh)
        .args([
            "secret", "list", "--app", "actions", "--repo", &opts.repo, "--json", "name",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| {
            format!(
                "Could not run {} to check existing secrets in {}",
                opts.gh.display(),
                opts.repo
            )
        })?;
    if !output.status.success() {
        let detail = scrub_secrets(&String::from_utf8_lossy(&output.stderr), &[]);
        bail!(
            "gh secret list failed (status {}): {}",
            output.status,
            detail.trim()
        );
    }
    let existing = find_existing_secrets(&output.stdout)?;
    if !existing.is_empty() && !opts.replace_existing {
        bail!(
            "Refusing to overwrite existing signing secret(s) in {}: {}. \
             Replacing live signing keys breaks updates for existing installs and published registries. \
             Pass --replace-existing only if you intentionally want to replace them (for example, to retry after an unfinished first setup).",
            opts.repo,
            existing.join(", ")
        );
    }
    Ok(())
}

#[cfg(unix)]
fn prepare_output_dir(out: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    match fs::symlink_metadata(out) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink(),
                "Output folder must not be a symlink: {}",
                out.display()
            );
            ensure!(
                meta.is_dir(),
                "Output path already exists and is not a directory: {}",
                out.display()
            );
            ensure_outside_git_repo(out)?;
            ensure!(
                fs::read_dir(out)
                    .with_context(|| format!("Could not read folder {}", out.display()))?
                    .next()
                    .is_none(),
                "Output folder must be empty (refusing to mix private keys into an existing non-empty folder): {}",
                out.display()
            );
            fs::set_permissions(out, fs::Permissions::from_mode(0o700))
                .with_context(|| format!("Could not lock down folder {}", out.display()))?;
            let mode = fs::symlink_metadata(out)?.permissions().mode() & 0o777;
            ensure!(
                mode == 0o700,
                "Output folder permissions must be owner-only (0700), got {mode:04o}"
            );
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let parent = out
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            ensure_outside_git_repo(parent)?;
            DirBuilder::new()
                .mode(0o700)
                .create(out)
                .with_context(|| format!("Could not create output folder {}", out.display()))?;
            let mode = fs::symlink_metadata(out)?.permissions().mode() & 0o777;
            ensure!(
                mode == 0o700,
                "Created output folder permissions must be owner-only (0700), got {mode:04o}"
            );
        }
        Err(err) => {
            return Err(err).with_context(|| format!("Could not inspect {}", out.display()));
        }
    }

    for name in [REGISTRY_PRIVATE_FILE, APP_PRIVATE_FILE] {
        let candidate = out.join(name);
        ensure!(
            fs::symlink_metadata(&candidate).is_err(),
            "Refusing to overwrite existing key file: {}",
            candidate.display()
        );
    }
    Ok(())
}

fn generate_ed25519_key(rng: &SystemRandom) -> Result<GeneratedKey> {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(rng)
        .map_err(|_| anyhow::anyhow!("Could not generate Ed25519 PKCS#8 v2 key"))?;
    let der = pkcs8.as_ref();
    // ring emits standard RFC 8410 83-byte PKCS#8 v2 DER: 16-byte header, 32-byte private
    // seed at [16..48], 3-byte [1] IMPLICIT BIT STRING tag at [48..51], and 32-byte public
    // key at [51..83].
    ensure!(
        der.len() == 83,
        "Unexpected Ed25519 PKCS#8 v2 length: {}",
        der.len()
    );
    let pair = Ed25519KeyPair::from_pkcs8(der)
        .map_err(|_| anyhow::anyhow!("Generated Ed25519 key failed PKCS#8 v2 parse"))?;
    ensure!(
        &der[51..83] == pair.public_key().as_ref()
            && Ed25519KeyPair::from_seed_and_public_key(&der[16..48], pair.public_key().as_ref())
                .is_ok(),
        "Generated Ed25519 PKCS#8 v2 layout check failed"
    );
    let public_b64 = STANDARD.encode(pair.public_key().as_ref());
    let private_b64 = SecretBuf::from_bytes(STANDARD.encode(der).into_bytes());
    let seed_b64 = SecretBuf::from_bytes(STANDARD.encode(&der[16..48]).into_bytes());

    // Round-trip through the exact decode + parse + verify calls used by both workflows.
    let decoded = SecretBuf::from_bytes(
        STANDARD
            .decode(private_b64.as_str()?.trim())
            .map_err(|_| anyhow::anyhow!("Generated key failed base64 round-trip"))?,
    );
    let roundtrip = Ed25519KeyPair::from_pkcs8(decoded.as_bytes())
        .map_err(|_| anyhow::anyhow!("Generated key failed PKCS#8 round-trip"))?;
    ensure!(
        STANDARD.encode(roundtrip.public_key().as_ref()) == public_b64,
        "Generated public key mismatch on round-trip"
    );
    let probe = b"moss-signing-keys-self-check";
    let sig = STANDARD.encode(roundtrip.sign(probe).as_ref());
    trust::verify(&public_b64, probe, &sig)
        .context("Generated key failed Ed25519 signature self-check")?;

    Ok(GeneratedKey {
        private_b64,
        seed_b64,
        public_b64,
    })
}

#[cfg(unix)]
fn write_owner_only(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("Could not create private key file {}", path.display()))?;
    let mode = file.metadata()?.permissions().mode() & 0o777;
    ensure!(
        mode == 0o600,
        "Private key file permissions must be owner-only (0600), got {mode:04o}"
    );
    file.write_all(bytes)
        .with_context(|| format!("Could not write private key file {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("Could not sync private key file {}", path.display()))?;
    Ok(())
}

fn scrub_secrets(text: &str, secrets: &[&str]) -> String {
    let mut cleaned = text.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            cleaned = cleaned.replace(secret, "[REDACTED]");
        }
    }
    const MAX_LEN: usize = 400;
    if cleaned.len() > MAX_LEN {
        let mut cut = MAX_LEN;
        while !cleaned.is_char_boundary(cut) {
            cut -= 1;
        }
        cleaned.truncate(cut);
        cleaned.push_str("...");
    }
    cleaned
}

fn gh_secret_set_from_file(
    gh: &Path,
    repo: &str,
    secret_name: &str,
    file_path: &Path,
    redact: &[&str],
) -> Result<()> {
    let file = File::open(file_path)
        .with_context(|| format!("Could not open {} for gh secret set", file_path.display()))?;
    let output = Command::new(gh)
        .args([
            "secret",
            "set",
            secret_name,
            "--app",
            "actions",
            "--repo",
            repo,
        ])
        .stdin(Stdio::from(file))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("Could not run {} to set {secret_name}", gh.display()))?;
    if !output.status.success() {
        let detail = scrub_secrets(&String::from_utf8_lossy(&output.stderr), redact);
        bail!(
            "gh secret set {secret_name} failed (status {}): {}",
            output.status,
            detail.trim()
        );
    }
    Ok(())
}

fn gh_secret_set_from_value(
    gh: &Path,
    repo: &str,
    secret_name: &str,
    value: &str,
    redact: &[&str],
) -> Result<()> {
    let mut child = Command::new(gh)
        .args([
            "secret",
            "set",
            secret_name,
            "--app",
            "actions",
            "--repo",
            repo,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Could not run {} to set {secret_name}", gh.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(value.as_bytes())
            .with_context(|| format!("Could not write stdin for {secret_name}"))?;
    }
    let output = child
        .wait_with_output()
        .with_context(|| format!("Could not wait for {} setting {secret_name}", gh.display()))?;
    if !output.status.success() {
        let detail = scrub_secrets(&String::from_utf8_lossy(&output.stderr), redact);
        bail!(
            "gh secret set {secret_name} failed (status {}): {}",
            output.status,
            detail.trim()
        );
    }
    Ok(())
}

#[cfg(not(unix))]
fn run(_args: &[String]) -> Result<()> {
    bail!(
        "moss-signing-keys enforces owner-only permissions with POSIX modes and currently supports macOS and Linux only"
    );
}

#[cfg(unix)]
fn run(args: &[String]) -> Result<()> {
    let Some(opts) = parse_args(args)? else {
        return Ok(());
    };
    check_output_dir(&opts.out)?;
    check_existing_secrets(&opts)?;
    prepare_output_dir(&opts.out)?;

    let rng = SystemRandom::new();
    let registry_key = generate_ed25519_key(&rng)?;
    let app_key = generate_ed25519_key(&rng)?;
    ensure!(
        registry_key.public_b64 != app_key.public_b64
            && registry_key.private_b64.as_bytes() != app_key.private_b64.as_bytes(),
        "Generated registry and app update keys must be distinct"
    );

    let registry_path = opts.out.join(REGISTRY_PRIVATE_FILE);
    let app_path = opts.out.join(APP_PRIVATE_FILE);

    write_owner_only(&registry_path, registry_key.private_b64.as_bytes())?;
    if let Err(err) = write_owner_only(&app_path, app_key.private_b64.as_bytes()) {
        let _ = fs::remove_file(&registry_path);
        return Err(err);
    }

    let registry_b64 = registry_key.private_b64.as_str()?;
    let app_b64 = app_key.private_b64.as_str()?;
    let redact = [
        registry_b64,
        &registry_b64[16..68],
        registry_key.seed_b64.as_str()?,
        app_b64,
        &app_b64[16..68],
        app_key.seed_b64.as_str()?,
    ];

    let mut updated: Vec<&'static str> = Vec::new();
    let upload_result = (|| -> Result<()> {
        gh_secret_set_from_file(
            &opts.gh,
            &opts.repo,
            REGISTRY_PRIVATE_KEY_SECRET,
            &registry_path,
            &redact,
        )?;
        updated.push(REGISTRY_PRIVATE_KEY_SECRET);
        eprintln!("Set GitHub secret: {REGISTRY_PRIVATE_KEY_SECRET}");

        gh_secret_set_from_value(
            &opts.gh,
            &opts.repo,
            REGISTRY_KEY_ID_SECRET,
            &opts.registry_key_id,
            &redact,
        )?;
        updated.push(REGISTRY_KEY_ID_SECRET);
        eprintln!("Set GitHub secret: {REGISTRY_KEY_ID_SECRET}");

        gh_secret_set_from_file(
            &opts.gh,
            &opts.repo,
            APP_PRIVATE_KEY_SECRET,
            &app_path,
            &redact,
        )?;
        updated.push(APP_PRIVATE_KEY_SECRET);
        eprintln!("Set GitHub secret: {APP_PRIVATE_KEY_SECRET}");

        gh_secret_set_from_value(
            &opts.gh,
            &opts.repo,
            APP_KEY_ID_SECRET,
            &opts.app_key_id,
            &redact,
        )?;
        updated.push(APP_KEY_ID_SECRET);
        eprintln!("Set GitHub secret: {APP_KEY_ID_SECRET}");
        Ok(())
    })();

    if let Err(err) = upload_result {
        let done_summary = if updated.is_empty() {
            "none".to_owned()
        } else {
            updated.join(", ")
        };
        bail!(
            "{err:#}\nSecrets already updated in {}: {done_summary}.\n\
             Private key files remain in {} (owner-only). \
             If any secret was already updated, save these files or pass --replace-existing with a fresh empty folder to finish with a matching set.",
            opts.repo,
            opts.out.display()
        );
    }

    let summary = format!(
        "GitHub secrets updated in {}:\n\
         \x20 {REGISTRY_KEY_ID_SECRET}\n\
         \x20 {REGISTRY_PRIVATE_KEY_SECRET}\n\
         \x20 {APP_KEY_ID_SECRET}\n\
         \x20 {APP_PRIVATE_KEY_SECRET}\n\
         \n\
         Public keys (safe to share - paste these into the answer form):\n\
         \x20 registry_key_id: {}\n\
         \x20 registry_public_key: {}\n\
         \x20 app_update_key_id: {}\n\
         \x20 app_update_public_key: {}\n\
         \n\
         Private key files written (owner-only; save to your password manager, then delete):\n\
         \x20 {}\n\
         \x20 {}\n",
        opts.repo,
        opts.registry_key_id,
        registry_key.public_b64,
        opts.app_key_id,
        app_key.public_b64,
        registry_path.display(),
        app_path.display(),
    );

    // Defense in depth: refuse to emit stdout if any private key substring ever appeared.
    for secret in redact {
        ensure!(
            !summary.contains(secret),
            "Refused to print output containing private key material"
        );
    }
    print!("{summary}");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run(&args) {
        eprintln!("Error: {err:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_id_validation_matches_registry_rules() {
        assert!(valid_key_id("moss-registry-2026"));
        assert!(valid_key_id("moss-app-2026"));
        assert!(valid_key_id("a.b-1"));
        assert!(!valid_key_id(""));
        assert!(!valid_key_id("Moss-2026"));
        assert!(!valid_key_id("2026-moss"));
        assert!(!valid_key_id("moss_2026"));
        assert!(!valid_key_id("moss-2026\n"));
        assert!(!valid_key_id("moss..2026"));
    }

    #[test]
    fn repo_validation_rejects_flags_and_bad_shapes() {
        assert!(valid_repo("owner/repo"));
        assert!(valid_repo("github.example/owner/repo-1.2"));
        assert!(!valid_repo(""));
        assert!(!valid_repo("only-one"));
        assert!(!valid_repo("-owner/repo"));
        assert!(!valid_repo("owner/-repo"));
        assert!(!valid_repo("owner/repo extra"));
        assert!(!valid_repo("a/b/c/d"));
    }

    #[test]
    fn scrub_secrets_redacts_and_truncates_safely() {
        let out = scrub_secrets("failed with SECRET123 inside", &["SECRET123"]);
        assert_eq!(out, "failed with [REDACTED] inside");
        assert!(!out.contains("SECRET123"));
    }

    #[test]
    fn find_existing_secrets_matches_only_signing_names() {
        let raw = br#"[{"name":"UNRELATED"},{"name":"MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY"}]"#;
        assert_eq!(
            find_existing_secrets(raw).unwrap(),
            vec!["MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY"]
        );
        assert!(find_existing_secrets(b"[]").unwrap().is_empty());
    }

    #[test]
    fn parse_args_handles_replace_existing_flag() {
        let args: Vec<String> = [
            "--out",
            "/tmp/keys",
            "--repo",
            "owner/repo",
            "--replace-existing",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let parsed = parse_args(&args).unwrap().unwrap();
        assert!(parsed.replace_existing);
    }
}
