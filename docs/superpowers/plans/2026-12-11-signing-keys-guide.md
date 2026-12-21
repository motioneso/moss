# Signing keys guide (phase 7, D4)

For Ben, on the MacBook. Makes two keys, stores them as GitHub secrets, keeps an offline backup.
One sitting, about ten minutes. The code facts were checked on 2026-12-11. The commands were run on Linux with OpenSSL 3 only, not on a Mac.

## What you are making

| Key                 | Signs                                                            | Secret names                                                                  |
| ------------------- | ---------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Module registry key | First-party module packages and the registry index               | `MOSS_RUST_REGISTRY_SIGNING_KEY_ID`, `MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY` |
| App update key      | The update feed that tells an install a new version is available | `MOSS_APP_UPDATE_SIGNING_KEY_ID`, `MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY`       |

The two must be different keys. The app update code says its trust is separate from the registry's,
and the old TypeScript registry key (`MOSS_MODULE_CATALOG_SIGNING_*`) is never read by the Rust
publisher. Do not reuse it.

## Format both programs demand

- Ed25519 private key, PKCS#8 version 2 (the public half is stored inside), DER bytes, base64 on one line.
- Both programs load it with `Ed25519KeyPair::from_pkcs8` (ring). That call rejects the plain
  `openssl genpkey` output, which is version 1. The commands below convert it.
- The key ID is a label you choose. For the registry it must be lowercase letters, digits and
  hyphens (and dots between parts), starting with a letter, so `moss-registry-2026` works.
  For the app feed any non-empty text works; use `moss-app-2026`.
- The ID travels inside every signed feed, so it is public. Pick it once and keep it.

## Before you start

The commands need `openssl` that can make Ed25519 keys (OpenSSL 3, or LibreSSL 3.7 or newer) and
`xxd`. Macs ship an older LibreSSL that may not support Ed25519, so test first. This must print
`ok`:

```
openssl genpkey -algorithm ed25519 >/dev/null 2>&1 && echo ok || echo NOT-SUPPORTED
```

If it prints `NOT-SUPPORTED`, stop. Do not install anything on your own. Tell the coordinator, who
will either run Steps 1 and 2 on the Linux box (then you only do Steps 3 to 6 with the files it
hands over) or ask you to approve Homebrew's `openssl@3`.

Pick a private working folder that is not inside a synced or backed-up location (not iCloud
Drive, Dropbox or the repo). This makes a locked-down temp folder:

```
cd "$(mktemp -d)" && chmod 700 . && pwd
```

Stay in that terminal for all steps.

## Step 1: make the module registry key

```
umask 077
openssl genpkey -algorithm ed25519 -out raw.pem
openssl pkey -in raw.pem -outform DER | tail -c 32 > seed.bin
openssl pkey -in raw.pem -pubout -outform DER | tail -c 32 > pub.bin
{ printf '%s' 3053020101300506032b657004220420 | xxd -r -p; cat seed.bin; printf '%s' a123032100 | xxd -r -p; cat pub.bin; } > key.p8
base64 < key.p8 | tr -d '\n' > registry-private.b64
base64 < pub.bin | tr -d '\n' > registry-public.b64
rm raw.pem seed.bin pub.bin key.p8
```

Check it without showing the private key. The first command must print `116`, the second `44`.

```
wc -c < registry-private.b64
```

```
wc -c < registry-public.b64
```

## Step 2: make the app update key

Same commands, different file names.

```
openssl genpkey -algorithm ed25519 -out raw.pem
openssl pkey -in raw.pem -outform DER | tail -c 32 > seed.bin
openssl pkey -in raw.pem -pubout -outform DER | tail -c 32 > pub.bin
{ printf '%s' 3053020101300506032b657004220420 | xxd -r -p; cat seed.bin; printf '%s' a123032100 | xxd -r -p; cat pub.bin; } > key.p8
base64 < key.p8 | tr -d '\n' > app-private.b64
base64 < pub.bin | tr -d '\n' > app-public.b64
rm raw.pem seed.bin pub.bin key.p8
```

Same checks: `116` and `44`.

```
wc -c < app-private.b64
```

```
wc -c < app-public.b64
```

Confirm the two keys differ. This prints `different`:

```
cmp -s registry-public.b64 app-public.b64 && echo SAME-STOP || echo different
```

## Step 3: add the four GitHub secrets

Needs the GitHub command line, signed in as someone who can manage this repo's secrets. If you
have it (`gh auth status`), run these. Each reads the key from the file, so it never appears on
screen or in your shell history. Replace `OWNER/REPO` with the repository.

```
gh secret set MOSS_RUST_REGISTRY_SIGNING_PRIVATE_KEY --repo OWNER/REPO < registry-private.b64
```

```
gh secret set MOSS_APP_UPDATE_SIGNING_PRIVATE_KEY --repo OWNER/REPO < app-private.b64
```

```
gh secret set MOSS_RUST_REGISTRY_SIGNING_KEY_ID --repo OWNER/REPO --body moss-registry-2026
```

```
gh secret set MOSS_APP_UPDATE_SIGNING_KEY_ID --repo OWNER/REPO --body moss-app-2026
```

No command line? In the browser: the repository, then Settings, then Secrets and variables, then
Actions, then New repository secret. Paste the name, then open the `.b64` file in a text editor
and paste its single line as the value. Close the editor without saving afterwards.

Plain repository secrets are enough. Both workflows read them as `secrets.NAME` with no
environment, so do not put them under an environment or they will arrive empty.

Check they exist (names only, GitHub never shows values):

```
gh secret list --repo OWNER/REPO
```

You should see all four names.

## Step 4: save to your password manager

Create two entries, "Moss registry signing key" and "Moss app update signing key". In each, store:

- the key ID
- the contents of the matching `-private.b64` file (one line)
- the matching `-public.b64` line, labelled public
- the date, and a note that this is Ed25519 PKCS#8 base64

To copy a private line without printing it:

```
pbcopy < registry-private.b64
```

Paste into the entry, then do the same for the app key. Clear the clipboard after (copy any
other text). Also keep one offline copy (printed, or on a USB stick kept somewhere safe). The
password manager alone is a single point of loss.

## Step 5: give the coordinator the public halves

The public lines are safe to share. Paste both into chat, labelled:

```
echo registry public: $(cat registry-public.b64); echo app public: $(cat app-public.b64)
```

Do not paste or share any `-private.b64` content.

## Step 6: delete the working files

After the password manager entries are saved and you have reopened one to confirm the line is
there, delete the working folder's files:

```
rm -P registry-private.b64 app-private.b64
```

(`rm -P` overwrites before deleting. On an SSD the overwrite is not a guarantee, which is why
the folder was never inside a synced location.) Once the coordinator confirms receipt of the public lines, remove the whole folder
and close this terminal (it set a stricter file mask for the session):

```
cd ~ && rm -rf -- "$OLDPWD"
```

## Does the private key ever leak? Followed through the code

Read on 2026-12-11. These are what the code does, not hopes.

- **The repo:** the guide writes the key only under the temp folder on your machine. Nothing in
  the repo stores a key. Never commit the folder.
- **GitHub logs:** the secrets enter only as environment variables. The registry publisher
  reads them in `rust-spike/module-publisher/src/release.rs` (`credentials`) and keeps the bytes
  in memory. The app feed tool reads them in `rust-spike/app-update/src/main.rs` (`release`),
  also in memory. Neither prints the value. Errors name the secret, never its content.
  GitHub additionally masks exact secret values in logs.
- **Artifacts and releases:** the registry release writes the signed registry, signatures and the
  public key. The app feed tool writes only `index.json`, `index.json.sig` and `public-key.txt`.
  A test in the app update crate (`negative-controls.py`, "private-output") proves that adding a
  private-key write makes the checks fail.
- **Build steps:** both workflows build the tool first, then supply the secrets in a later
  step, so build scripts never see them.
- **Forks and pull requests:** neither workflow gives secrets to a pull request. The registry
  publish needs a manual run from `main`. The app feed signs with the real key only on a manual
  run from `main` with the "configured_key" box ticked; every other run signs with a throwaway key.
- **What GitHub itself can do:** anyone with write access to `main` can change a workflow to
  print or send a secret. That is true of every GitHub secret. Keep branch protection on and
  limit who can merge.
- **Not verified:** that Actions logs are clean on a real run. That needs the first real run
  with these secrets, and the coordinator should read that log for stray key text.

## What the coordinator wires afterwards

1. **Registry key:** nothing to paste into source. The first manual publish from `main` (the
   "Rust module release and bundle" workflow, `rust-modules-registry.yml`) derives the public key
   from the secret and writes it into the registry (`rootKey`, `firstPartyKey`) and the compiled
   first-party bundle (`compiled_bundle.rs`). Installs trust the registry through that bundle.
   Run it once without `approved_report` to see the review, then again with the digest, as
   `RELEASE.md` says. Record the public line (from Step 5) somewhere so a later run can be
   compared to it.
2. **App update key:** no file in the repo pins it yet. The updater reads trust from files
   beside the program: `update.json` (`feed`, `keyId`, `publicKey`, `feedCa`) and the named
   public-key file (`rust-spike/shell/connect/src/updates.rs`, `Config` and `config()`, about
   lines 87 and 168). The installers from phase 7 parts 13 to 17b must write the public line
   into that file and set `keyId` to `moss-app-2026`. The coordinator should add that to the
   installer packaging work, with the public line as an input, not a secret.
3. **Update workflow:** `.github/workflows/rust-phase7-update-feed.yml` already has the
   secret names and signs with them on a manual run from `main` with "configured_key" ticked.
   Today it only publishes a test pre-release and keeps the throwaway key as default. A
   production feed publish step does not exist yet and must be added in phase 7 part 17b, using
   the same secret names. Its check step must keep trusting the public key kept by the job, not
   the one downloaded with the feed.
4. **First proof run:** dispatch the update feed workflow on `main` with `configured_key`
   ticked. It checks the signed feed with the pinned key id from the secret. Then run the
   registry publish. Read both logs for any stray key text.

## If a key is lost or leaked

- **Lost:** installs already out keep verifying what was signed before, but no one can sign a new feed or registry. A new key means every install must be reinstalled to trust it. The app update code says key rotation is not implemented, and installs pin the key, so there is no gentle hand-over.
- **Leaked:** treat the same way. Delete the GitHub secret, make a new key by these steps, and
  tell the coordinator, since every install must be reinstalled to trust the new one.
- **Prevention:** the offline copy in Step 4 is the only protection. Check once that you can
  open it.
