# F93: Operator command to generate the real update and registry signing keys

JS-661, 2026-12-14. Implements Ruling D4 (`docs/superpowers/plans/2026-11-25-rust-phase7-plan.md`, lines 192 and 311): one command Ben runs on his own computer to generate both the module registry signing key and the app update signing key in one sitting, write owner-only private backup files, upload the four GitHub Actions secrets through `gh secret set` reading standard input, and print only the public halves, key IDs, secret names, and backup file paths.

## Step-by-step for Ben

### Before you start

- Have Rust (`cargo`, 1.95.0 or newer) and the GitHub CLI (`gh`) installed on your own computer.
- Confirm `gh` is signed in with permission to manage repository secrets:

  ```sh
  gh auth status
  ```

- Pick a private folder that is **not** inside `~/Jarv1s` and **not** inside any cloud-synced folder (not iCloud Drive, Dropbox, or OneDrive). A fresh temporary directory from `mktemp -d` works on both macOS and Linux.

### Step 1: Run the command

From `~/Jarv1s`, replace `OWNER/REPO` with this repository and run:

```sh
KEY_DIR="$(mktemp -d)"
cargo run --locked --manifest-path rust-spike/app-update/Cargo.toml --bin moss-signing-keys -- \
  --out "$KEY_DIR" \
  --repo OWNER/REPO
```

Optional flags (defaults are already set to match the release conventions):

- `--registry-key-id moss-registry-2026`
- `--app-key-id moss-app-2026`
- `--gh /path/to/gh` (defaults to `gh` on `PATH`)

The command refuses to run if `--out` is inside a git repository, is a symlink, or is not empty. On macOS and Linux it locks the folder to `0700` and creates both private files atomically at `0600` (owner read/write only). It never prints any private key material and never passes a secret on `gh`'s command line.

### Step 2: Understand what each output is

When the command succeeds, it produces three things:

1. **Four GitHub Actions repository secrets in `OWNER/REPO`** (set through `gh secret set <NAME> --app actions --repo OWNER/REPO` reading stdin):
   - `MOSS_RUST_REGISTRY_SIGNING_KEY_ID` — public label for the module registry key (default `moss-registry-2026`).
   - `MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY` — module registry Ed25519 private key (112-character single-line base64 of 83-byte RFC 8410 PKCS#8 v2 DER).
   - `MOSS_APP_UPDATE_SIGNING_KEY_ID` — public label for the app update key (default `moss-app-2026`).
   - `MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY` — distinct app update Ed25519 private key in the same format.
2. **Two owner-only private backup files in `$KEY_DIR`** (never shared or committed):
   - `$KEY_DIR/registry-private.b64` — exact value uploaded to `MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY`.
   - `$KEY_DIR/app-private.b64` — exact value uploaded to `MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY`.
3. **Printed terminal output (safe to share)**:
   - The four GitHub secret names that were updated.
   - `registry_key_id` and `registry_public_key` (44-character base64 of the raw 32-byte Ed25519 public key).
   - `app_update_key_id` and `app_update_public_key` (44-character base64 of the raw 32-byte Ed25519 public key).
   - The paths (not contents) of the two private backup files.

You can confirm all four secrets exist in GitHub (names only — GitHub never displays values):

```sh
gh secret list --repo OWNER/REPO
```

### Step 3: Save both private files to your password manager

Create two password-manager entries — **"Moss registry signing key"** and **"Moss app update signing key"** — and store in each:

- The key ID (`moss-registry-2026` or `moss-app-2026`).
- The single-line contents of the matching private file (`$KEY_DIR/registry-private.b64` or `$KEY_DIR/app-private.b64`). On macOS you can copy a file without printing it to the terminal:

  ```sh
  pbcopy < "$KEY_DIR/registry-private.b64"
  ```

  Paste into the password manager entry, repeat for `app-private.b64`, then clear the clipboard by copying any harmless text.

- The matching public key line from the terminal output, labelled public.
- The date and format note: `Ed25519 PKCS#8 v2 DER, base64`.

Also keep an offline backup (printed or on an offline USB stick kept somewhere safe), because losing either key requires every existing Moss install to be reinstalled to trust a new key. Reopen both password-manager entries once to verify the full 112-character private line was saved cleanly before deleting the files.

### Step 4: Delete the private files and temporary folder

After confirming both password-manager entries are saved and readable:

- On macOS:

  ```sh
  rm -P "$KEY_DIR/registry-private.b64" "$KEY_DIR/app-private.b64"
  rmdir "$KEY_DIR"
  ```

- On Linux:

  ```sh
  rm -f "$KEY_DIR/registry-private.b64" "$KEY_DIR/app-private.b64"
  rmdir "$KEY_DIR"
  ```

### Step 5: Paste the public halves into the answer form

Copy only the four lines under `Public keys` from the command's terminal output into the answer form:

- `registry_key_id`
- `registry_public_key`
- `app_update_key_id`
- `app_update_public_key`

Never paste either `-private.b64` file or its contents into the answer form, chat, or the repository.

## Code contracts verified

All four contracts were read directly from the repository before writing `rust-spike/app-update/src/bin/moss-signing-keys.rs`:

- **Module registry workflow and publisher** (`.github/workflows/rust-modules-registry.yml` lines 27–28 and 143–144; `rust-spike/module-publisher/src/release.rs` lines 40–66; `rust-spike/module-host/src/manifest.rs` lines 268–278):
  - Reads `MOSS_RUST_REGISTRY_SIGNING_KEY_ID` (must satisfy `manifest::identifier`: lowercase ASCII letters, digits, hyphens, and dot-separated parts starting with a lowercase letter, no trailing newline) and `MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY` (base64-decoded and parsed with `ring::signature::Ed25519KeyPair::from_pkcs8`).
  - Derives the public key with `STANDARD.encode(key.public_key().as_ref())` (44 base64 chars) and compiles it into `registry.json` and `compiled_bundle.rs`.
- **App update release workflow and tool** (`.github/workflows/rust-phase7-update-feed.yml` lines 97–98, 107, 129; `rust-spike/app-update/src/main.rs` lines 84–96 and 131–148):
  - Reads `MOSS_APP_UPDATE_SIGNING_KEY_ID` and `MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY` (base64-decoded and parsed with `ring::signature::Ed25519KeyPair::from_pkcs8`).
  - Writes `public-key.txt` as `STANDARD.encode(key.public_key().as_ref())` (44 base64 chars) and verifies signatures through `rust-spike/module-host/src/trust_crypto.rs` (`UnparsedPublicKey::new(&ED25519, key)`).
- **Installed app public-key pinning** (`rust-spike/shell/connect/src/updates.rs` lines 86–98 and 169–190; `rust-spike/host-jobs/src/upgrade_jobs.rs` lines 80–96; `rust-spike/update-switch/src/main.rs` lines 272 and 393):
  - Installed Moss reads `update.json` (`feed`, `keyId`, `publicKey`, optional `feedCa`) in the program folder, requiring `publicKey` to be a plain filename inside the program folder (typically `public-key.txt`), and reads/trims the 44-character base64 public key from that file.
- **Why `ring` PKCS#8 v2 directly**: `Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())` produces the exact 83-byte RFC 8410 PKCS#8 v2 DER (112 base64 characters) that `Ed25519KeyPair::from_pkcs8` consumes in both workflows, avoiding macOS LibreSSL/OpenSSL v1 incompatibilities and hand-assembled ASN.1 headers.

## Implementation and verification

### Files changed

- `rust-spike/app-update/Cargo.toml` — set `default-run = "moss-app-update"` (no new dependencies; `Cargo.lock` unchanged).
- `rust-spike/app-update/src/bin/moss-signing-keys.rs` — operator CLI generating both distinct Ed25519 key pairs, self-verifying round-trip parse and signature checks, writing `0600` owner-only private files inside a `0700` empty non-git folder, invoking `gh secret set <NAME> --app actions --repo <REPO>` with stdin (from file descriptors for private keys, piped bytes with no trailing newline for key IDs), redacting any secret bytes from `gh` error stderr, and printing only secret names, public halves, key IDs, and backup paths.
- `rust-spike/app-update/tests/signing_keys_command.rs` — end-to-end integration tests with throwaway folders and a fake `gh` binary.
- `rust-spike/app-update/README.md` — documented `moss-signing-keys`.

### Checks run

All Rust commands ran with `RUSTUP_HOME="$HOME/.rustup"`, `CARGO_TARGET_DIR` and `TMPDIR` under the task's scratch folder, `nice -n 10`, and `-j 4`. No real key was generated, printed, or stored, and real `gh` was never called.

- `rustfmt +1.95.0 --edition 2021 --check rust-spike/app-update/src/bin/moss-signing-keys.rs rust-spike/app-update/tests/signing_keys_command.rs`: PASS (exit 0).
- `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/app-update/Cargo.toml --all-targets -j 4 -- -D warnings`: PASS (exit 0, 0 warnings).
- `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/app-update/Cargo.toml -j 4 -- --nocapture --test-threads=1`: PASS (10 passed / 0 failed / 0 ignored: 3 unit tests in `moss-signing-keys`, 3 existing tests in `phase7_update_feed`, and 4 new integration tests in `signing_keys_command`).
  - Verified throwaway run against fake `gh`: directory `0700`, private files `0600` (112 chars, single line, distinct), 4 `gh secret set --app actions --repo ...` calls via stdin, real `moss-app-update release --configured-key` + `moss-app-update check` passes against printed `app_update_public_key` and fails against both another random key and the registry key, registry key parses via `Ed25519KeyPair::from_pkcs8` and verifies via `trust::verify` while rejecting other keys, and zero private material (full base64, raw DER, raw 32-byte seed, base64 seed, or seed slice) reaches stdout, stderr, or fake `gh` argv.
  - Verified existing empty `0755` folder is tightened to `0700` and default `gh` lookup via `PATH` succeeds.
  - Verified refusal of existing non-empty folders, symlinks, paths inside `.git` repositories, and invalid repo/key ID flags before creating files or calling `gh`.
  - Verified non-zero `gh` failure redacts echoed private key material from stderr.
- Existing feed guard controls (`python3 rust-spike/app-update/tools/negative-controls.py`): PASS (all 8 controls failed at their named assertions with exit 101).
- Signing-keys leak negative controls (isolated scratch copies, working tree untouched): all 3 mutations (`stdout-leak`, `gh-argv-leak`, `stderr-redaction-removed`) failed at their named assertions with exit 101.
- `pnpm test:rust-phase8-rehearsal-unit`: PASS (78 tests in 0.27s, exit 0).

## Not proven

- **Real GitHub execution and secret storage:** The command was never run against real `gh` or GitHub, no real repository secrets were set, and no real production keys were generated, printed, or saved.
- **macOS and Windows execution:** All tests ran on Linux x86_64. Owner-only directory (`0700`) and file (`0600`) permission enforcement uses POSIX mode bits (`#[cfg(unix)]`) and has not been tested on macOS or Windows (Windows NTFS ACL hardening is not implemented or tested here).
- **Live GitHub Actions workflow logs:** Whether `.github/workflows/rust-modules-registry.yml` and `.github/workflows/rust-phase7-update-feed.yml` execute cleanly without stray key output on a real `workflow_dispatch` from `main` requires Ben's first real secret provisioning and manual dispatch.
- **Password manager backup and physical deletion:** Backing up `registry-private.b64` and `app-private.b64`, verifying password-manager retrieval, and securely deleting temporary files on Ben's machine are manual operator steps.
