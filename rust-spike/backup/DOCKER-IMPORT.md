# Docker import backend

Part 16b exposes `moss_backup::import`; part 16c owns the authenticated local-owner screen
and its native configuration/startup adapter. There is no import route or screen in this part.

1. Call `preflight` with a new absolute destination, measured free capacity, the native schema
   ceiling, qualified module IDs, and explicit placements for captured mounts. Show its private
   report: source versions, accounts, sizes, inactive modules, credentials needing sign-in,
   filename collisions and the shared-computer-account notice. Names in any script
   are accepted. A name this computer cannot hold (too long, or Windows-reserved on Windows) is
   listed in `unportableFilenames` as `{name, reason}` and needs a deliberate rename. Collisions
   compare names after Unicode NFC and case folding, so `é` composed or decomposed, and `A`/`a`,
   collide. Collisions and unholdable names block staging.
2. After authorization, call `stage` with the same inspection. It reopens the archive, restores
   an isolated bundled database, compares source row/file digests, authenticates discovered
   credential envelopes, validates migration history, migrates offline and remaps only the
   explicitly classified path columns. The destination uses its native ICU database template;
   the source owner and database grants are reapplied, and the locale change is in the report.
   Role memberships retain their options but name the native admin as grantor; source roles
   remain without their former login and elevated flags.
   Source object collations must restore successfully. The `prepare` adapter writes native installation
   identity/settings and adapts the mutable credential payload without starting processes. It
   must keep unavailable modules, imported schedules and watchers disabled. Files enter only private `vault/` or `preserved/` roots.
   The report records preserved module rows; runtime disablement remains the adapter's contract,
   rather than a verified rewrite of those rows. Explicit renames of inactive mount files must
   also stay under `preserved/`.

## Screen inputs (part 5b)

- Placements. The screen shows one name field per captured mount that moves. A root the owner
  does not name takes its default: `vault/private` for root `vault`, `vault/<root>` for other
  transferred roots and `preserved/<root>` for inactive ones (`Plan::default_missing`). Names
  are validated in the shell (`Flow::set_destinations`); two roots may not share a name.
- Path columns. The classified list ships in `shell/connect/path-columns.json`. The module
  manifests cannot carry it, so a test fails when a folder setting key in
  `shell/app/src/modules.rs` has no entry. Entries with `jsonString` rewrite a jsonb string
  value, and `onlyWhere` restricts the rewrite to one key.
- Shared account. The notice shows on the check screen before approval. Staging also inserts a
  `moss.shared-install` notification for every imported account. `account-mode.json` in the
  install folder may set `sharedOsUser` to false; with no file the notice is on, because the
  shipped installs share one computer account.
- Proof. `tools/phase8_import_screen_inputs.py` drives the real screen against a throwaway
  Docker stack with a second captured folder and two accounts, then reads the imported database
  with `docker-import-fixture settings`.

3. Show `reconciliation` and the inactive-item dispositions. Merely leaving this flow does not
   remove the existing consumer fence. Original Docker data and the encrypted archive remain
   available; the importer never deletes them.
4. Pass the displayed report digest and explicit acknowledgement to `activate`. Its source
   verifier must check **live** source-host Docker identities/stopped/no-restart state using
   `docker::check_fence`, which includes the live one-writer checks (project membership, volume and
   folder mounts, host processes, systemd units and cron). A saved receipt is insufficient.
   Its start adapter must invoke the existing single-instance supervisor and await readiness.
   A synced start intent precedes the callback; concurrent approvals and retries cannot call it
   twice. An uncertain start stays recorded and requires reconciliation rather than a retry.

Only an absent destination is accepted, including when an existing directory is empty. An
import failure attempts to remove unpublished staging after the database stops. Cleanup is best
effort and retains the original error; a failed cleanup can leave a fenced folder or keystore
entry for manual cleanup. An uncertain database
stop retains the fenced staging generation instead of deleting storage beneath that process.
A directory-sync failure after publication may leave a fenced destination to inspect. Activation
failure never authorizes starting the old source automatically.

The exporter now includes encrypted account inventory, source database size and canonical
per-table row digests in its v1 catalog. Earlier v1 exports without that inventory are refused
as unsupported: re-export with this exporter rather than skipping reconciliation. Original
source keyrings remain in the native custody payload. The payload also carries each of the AI and connector keys' ids and every retired key
(`module_ai_key_id`, `module_ai_keys_retired`, `module_connector_key_id`,
`module_connector_keys_retired`), so rows sealed before a key rotation keep opening. An
unreadable retired-key list stops the import. The runtime reads the AI set for stored AI
provider credentials and push, and the connector set for every connector credential the shell app opens (mail,
calendar and other connected accounts), the module bootstrap and embedding settings. The
separate bundle bootstrap and tasks spike binaries read their key variables from their own
environment, not from the import. The import to cipher step is proven by
`rust-spike/backup/tools/phase8-connector-proof.ts`, and a unit test checks that each shell
call site builds its cipher from the keyring. Two other old
key families, news credentials and module credentials, are not opened by the Rust app today, so
their retired keys are not carried; the integrations key is read from the server's own
environment, not from the import. Module-specific environment belongs to the native
configuration adapter; successful envelope authentication alone does not
claim provider acceptance or module parity.

## Verification

`pnpm test:rust-phase7-docker-import -- --source <generated-fixture> --postgres <bundle>
--scratch <new-folder>` runs the native backend fixture. Set explicit `RUSTUP_HOME` and a
task-owned `CARGO_TARGET_DIR` first. Never supply user archives: these runners are for generated
test data only. `--make-source` creates a throwaway published Docker stack on Linux;
`--live-source` also checks the real Docker fence during approval.

The Docker-import workflow exports generated data on Linux and restores it on Linux, macOS and
Windows with each platform's key store. Linux checks the live Docker source; macOS and Windows
exercise the source-verification callback with a generated receipt. The worker fixture is a
real process with a database side-effect canary, not the full installed Moss server. A separate
database counter records every startup callback invocation, so the worker's own single-instance
lock cannot hide a duplicate callback. The screen,
owner sign-in, real provider refreshes, routing cutover and first-sign-in notices are not proven
by this backend fixture. Negative controls remove row/file reconciliation, credential audit,
collision reporting, owner acknowledgement, the consumer fence and role-password cleanup, and
plant a plaintext master; each must fail its own runner assertion before the restored
production implementation passes again. Additional controls remove report-digest validation,
source-fence verification, active/uncertain-state handling and inactive-mount placement checks.

The import report also stores `reconciliation.verified.importedTables`, row digests taken after the
path remap and shared notice. Rollback uses them to prove Rust wrote nothing (see DOCKER-EXPORT.md).

## Keeping the address (phase 8 part 5)

Activation on the same computer takes over the old Docker port after the live fence check
(`shell/connect/src/docker_import.rs`: `take_over`). The export records only port numbers,
the address variables the old app was started with, and whether any port was open beyond this
computer. It never records hosts, keys or credentials.

- Rust binds the old port and serves https there. A plain http request to that port gets only a
  308 redirect to the https address (detected from the first byte), or 421 for a foreign host.
  No page or sign-in is served over plain http.
- Sharing stays off. If the old port was open to other devices the finished screen says so and
  asks the owner to turn Sharing on.
- The certificate is regenerated for the old addresses. A failure puts the earlier certificate
  and settings back.
- The page worker is replaced by `/service-worker.js`. It stays registered (a push subscription
  belongs to its registration), has no cache or fetch handler, deletes the old caches, keeps the
  push handlers, and reloads open pages.

### Client inventory

| Client                                                             | After the move                                                                                                                                                                    |
| ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Phone or desktop browser behind an https front on the same address | Works. Same address, new page worker, signs in again (sessions are not carried).                                                                                                  |
| Installed web app behind an https front                            | Works, signs in again.                                                                                                                                                            |
| Browser pushes made before the move                                | Work, including a device subscribed before an AI key rotation: the import carries the retired AI keys and the key's id. Proven by `rust-spike/backup/tools/phase8-push-proof.ts`. |
| Plain http address (browser, installed app, saved drafts)          | Redirected to the https address. Drafts and any installed app tied to the http origin stay behind; the https address starts fresh and the owner signs in again.                   |
| Trail Marker                                                       | Signs in again at the https address (read from code; not driven).                                                                                                                 |
| Android delivery app, Meetings companions                          | Re-pair or sign in again after the session ends (read from code; not driven).                                                                                                     |

Chat drafts from the old page (storage key `moss.chatDrafts`, per account) carry over when the
origin is unchanged, including the old per-thread slot.
