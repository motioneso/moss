# F93: Operator command to generate the real update and registry signing keys

JS-661, 2026-12-14. Implements Ruling D4 (`docs/superpowers/plans/2026-11-25-rust-phase7-plan.md`, lines 192 and 311): one command Ben runs on his own computer to make both the module registry signing key and the app update signing key in one sitting, save owner-only private backup files, store the four GitHub secrets through `gh secret set` via standard input, and print only the public halves, key IDs, secret names, and backup file paths.

## Step-by-step for Ben

### Before you start

- Run this on macOS or Linux (the command checks owner-only permissions using Unix file modes and refuses to run on Windows).
- Have Rust (`cargo`, 1.95.0 or newer) and the GitHub CLI (`gh`) installed.
- Confirm `gh` is signed in with permission to manage this repository's secrets:

  ```sh
  gh auth status
  ```

- Pick a private folder that is **not** inside `~/Jarv1s` and **not** inside a cloud-synced folder (not iCloud Drive, Dropbox, or OneDrive). A fresh temporary folder from `mktemp -d` works well.

### Step 1: Run the command

From `~/Jarv1s`, replace `OWNER/REPO` with this repository and run:

```sh
KEY_DIR="$(mktemp -d)"
cargo run --locked --manifest-path rust-spike/app-update/Cargo.toml --bin moss-signing-keys -- \
  --out "$KEY_DIR" \
  --repo OWNER/REPO
```

Optional flags (defaults match the key IDs in `docs/superpowers/plans/2026-12-11-signing-keys-guide.md`):

- `--registry-key-id moss-registry-2026`
- `--app-key-id moss-app-2026`
- `--replace-existing` (only if you intentionally need to overwrite existing signing secrets, such as finishing after an interrupted first setup; never use this once real installs or a published registry already trust the live keys)
- `--gh /path/to/gh` (defaults to `gh` on `PATH`)

Before making any key files, the command checks that `--out` is empty, not a symlink, and outside any git folder, and asks GitHub (via `gh secret list`) whether any of the four signing secrets already exist. If any already exist and you did not pass `--replace-existing`, it stops without touching anything. It never prints a private key and never puts a secret on `gh`'s command line.

### Step 2: What each output is

When the command finishes, it produces three things:

1. **Four GitHub repository secrets in `OWNER/REPO`** (for GitHub Actions):
   - `MOSS_RUST_REGISTRY_SIGNING_KEY_ID` - the public label for the module registry key.
   - `MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY` - the private signing key for first-party module releases.
   - `MOSS_APP_UPDATE_SIGNING_KEY_ID` - the public label for the app update key.
   - `MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY` - the separate private signing key for app update feeds.
2. **Two private backup files in `$KEY_DIR`** (readable only by your user account; never share or commit them):
   - `$KEY_DIR/registry-private.b64` - backup copy of the module registry private key.
   - `$KEY_DIR/app-private.b64` - backup copy of the app update private key.
3. **Printed terminal output (safe to share)**:
   - The four GitHub secret names that were updated.
   - `registry_key_id` and `registry_public_key` - the public half of the module registry key.
   - `app_update_key_id` and `app_update_public_key` - the public half of the app update key.
   - The folder paths (never contents) of the two private backup files.

You can double-check that all four secret names are present in GitHub (GitHub never displays values):

```sh
gh secret list --repo OWNER/REPO
```

### Step 3: Save both private files to your password manager

Create two password-manager entries - **"Moss registry signing key"** and **"Moss app update signing key"** - and store in each:

- The key ID (`moss-registry-2026` or `moss-app-2026`).
- The matching private file (`$KEY_DIR/registry-private.b64` or `$KEY_DIR/app-private.b64`). Prefer attaching/importing the file directly in your password manager so the private key never touches the clipboard. If your password manager only accepts pasted text on a Mac, turn off Handoff / Universal Clipboard first so the clipboard does not sync to other Apple devices, paste the file's single line, then immediately copy harmless text to clear the clipboard and turn Handoff back on.
- The matching public key line from the terminal output, labelled public.
- Today's date and a note that this is an Ed25519 PKCS#8 v2 base64 key.

Also keep one offline backup (printed, or on an offline USB stick kept somewhere safe), because losing either key means every existing Moss install must be reinstalled to trust a new key. Reopen both password-manager entries once to verify the full private key is saved before deleting the temporary files.

### Step 4: Delete the private files and temporary folder

After confirming both password-manager entries are saved and readable, delete the private files and the temporary folder:

```sh
rm "$KEY_DIR/registry-private.b64" "$KEY_DIR/app-private.b64"
rmdir "$KEY_DIR"
```

Note: modern SSDs do not guarantee in-place overwrite on delete, which is why Step 1 kept `$KEY_DIR` outside cloud-synced folders and backups.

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
- **Key generation and permissions details**:
  - `Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())` produces standard 83-byte RFC 8410 PKCS#8 v2 DER (112 single-line base64 characters, no trailing newline), consumed directly by `Ed25519KeyPair::from_pkcs8` in both workflows without macOS LibreSSL/OpenSSL v1 incompatibilities.
  - On Unix, `--out` is created or tightened to mode `0700`, and both private files are created with `create_new(true)` (fails if a file already exists) and mode `0600` (verified on the open file descriptor before writing). Private keys are passed to `gh secret set <NAME> --app actions --repo <REPO>` via `Stdio::from(File::open(...))` and key IDs via piped stdin without trailing newlines. Non-Unix platforms are refused rather than claiming unenforced owner-only permissions.

## Implementation and verification

### Files changed

- `rust-spike/app-update/Cargo.toml` — set `default-run = "moss-app-update"` (no new dependencies; `Cargo.lock` unchanged).
- `rust-spike/app-update/src/bin/moss-signing-keys.rs` — operator CLI with preflight `gh secret list --app actions --repo <REPO> --json name` guard (refusing overwrites unless `--replace-existing` is passed), key generation and self-check, `0700`/`0600` owner-only output handling, stdin-only `gh secret set`, progress/cause-chain error reporting, stderr redaction, and ASCII-only stdout summary.
- `rust-spike/app-update/tests/signing_keys_command.rs` — end-to-end integration tests with throwaway folders and a fake `gh` binary.
- `rust-spike/app-update/tools/signing-keys-negative-controls.py` — reproducible negative controls proving that removing stdout, `gh` argv, or stderr-redaction protections causes `signing_keys_command` to fail at its named leak assertions.
- `rust-spike/app-update/README.md` — documented `moss-signing-keys`.

### Checks run

All Rust commands ran with `RUSTUP_HOME="$HOME/.rustup"`, `CARGO_TARGET_DIR` and `TMPDIR` under the task's scratch folder, `nice -n 10`, and `-j 4`. No real key was generated, printed, or stored, and real `gh` was never called.

- `rustfmt +1.95.0 --edition 2021 --check rust-spike/app-update/src/bin/moss-signing-keys.rs rust-spike/app-update/tests/signing_keys_command.rs`: PASS (exit 0).
- `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/app-update/Cargo.toml --all-targets -j 4 -- -D warnings`: PASS (exit 0, 0 warnings).
- `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/app-update/Cargo.toml -j 4 -- --nocapture --test-threads=1`: PASS (14 passed / 0 failed / 0 ignored: 5 unit tests in `moss-signing-keys`, 3 existing tests in `phase7_update_feed`, and 6 integration tests in `signing_keys_command`).
  - Verified throwaway run against fake `gh`: `gh secret list` preflight runs first, directory is `0700`, private files are `0600` (112 chars, single line, distinct), 4 `gh secret set --app actions --repo ...` calls pass values via stdin only, real `moss-app-update release --configured-key` + `moss-app-update check` passes against the printed `app_update_public_key` and fails with `"The signature does not match"` against both another random key and the registry key, registry key parses via `Ed25519KeyPair::from_pkcs8` and verifies via `trust::verify` while rejecting other keys with `"The signature does not match"`, and zero private material (full base64, raw DER, raw 32-byte seed, base64 seed, or seed slice) reaches stdout, stderr, or fake `gh` argv.
  - Verified existing GitHub signing secrets are refused before creating any files or calling `gh secret set`, and `--replace-existing` permits intentional replacement.
  - Verified existing empty `0755` folder is tightened to `0700` and default `gh` lookup via `PATH` succeeds.
  - Verified refusal of existing non-empty folders, symlinks, paths inside `.git` repositories, invalid repo/key ID flags, and missing `gh` (preserving the OS cause) before creating files or calling `gh secret set`.
  - Verified initial and mid-upload `gh` failures report which secrets already succeeded, preserve the error cause, and redact echoed private key material from stderr.
- Existing feed guard controls (`python3 rust-spike/app-update/tools/negative-controls.py`): PASS (all 8 controls failed at their named assertions with exit 101).
- Signing-keys leak negative controls (`python3 rust-spike/app-update/tools/signing-keys-negative-controls.py`): PASS (all 3 controls `stdout-leak`, `gh-argv-leak`, `stderr-redaction-removed` failed at their named assertions with exit 101).
- `pnpm test:rust-phase8-rehearsal-unit`: PASS (78 tests, exit 0).

## Not proven

- **Real GitHub execution and secret storage:** The command was never run against real `gh` or GitHub, no real repository secrets were set, and no real production keys were generated, printed, or saved.
- **Full `moss-module-publisher` release run with the generated registry key:** The registry key was verified through `ring::signature::Ed25519KeyPair::from_pkcs8` and `moss_app_update::trust::verify` (the same `trust_crypto.rs` code `module-host` compiles), not by running `moss-module-publisher`'s full `moss release` command end-to-end. Also, `valid_key_id` is maintained locally in `moss-signing-keys.rs` to keep `moss-app-update` free of the Wasmtime dependency.
- **macOS and Windows execution:** All tests ran on Linux x86_64. macOS was not run here, and Windows is intentionally refused because owner-only NTFS ACL hardening is not implemented or tested.
- **Live GitHub Actions workflow logs:** Whether `.github/workflows/rust-modules-registry.yml` and `.github/workflows/rust-phase7-update-feed.yml` execute cleanly without stray key output on a real `workflow_dispatch` from `main` requires Ben's first real secret provisioning and manual dispatch.
- **Password manager backup and file deletion:** Backing up `registry-private.b64` and `app-private.b64`, confirming password-manager retrieval, and deleting the temporary files on Ben's machine are manual operator steps.
