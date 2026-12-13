# F85b: pinned phase 6, 7 and 8 package and screen gates

JS-645, 2026-12-13. Verification evidence only. The full static/live-database qualification is **not established** by this report. No ledger or runbook was changed.

Latest completed assigned-command outcomes (using isolated reruns where present): **22 passed**, **8 failed**, **9 skipped**, **1 not run**. Setup retries and isolated reruns below are additional invocations.

## Source and isolation

- Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. Every invocation began at that commit with a clean worktree. Named negative controls deliberately weakened guards and restored them; the final worktree diff was checked before adding this report.
- Every database command ran through the `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate <selection>`, then `scripts/run-gate.sh wait --follow --log <receipt>`. Each invocation received a fresh disposable pgvector server. No production or live development database was used.
- Receipts recorded Node `v22.22.2`, pnpm `10.6.2`, PostgreSQL `17.12`, and clean-source fingerprint `sha256:05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`.
- `$F85B_SCRATCH` denotes the task-assigned scratch directory. Full Rust `1.95.0`, task-owned `CARGO_HOME` with copied registry cache, explicit `RUSTUP_HOME`, and task-owned `CARGO_TARGET_DIR` were used. Cargo ran through a renamed admission wrapper as `nice -n 10 cargo ... -j 4`; admission required at most two other exact Cargo processes and at least 12 GiB available. A task-local lock initially serialized whole Cargo invocations; it was later narrowed to compile phases, releasing only after Cargo printed its Finished profile line so tests could overlap a later compile. No two heavy compiles from this shard were started together. Offline-bundle used the task’s explicit coordinator compile exception in its private source copy and target; no other gate from this shard ran during its guard removals. Test threads were one; debug information and incremental compilation were disabled.
- Worker-swap, pending-job controls and offline-bundle ran from a disposable `git archive` copy of the pinned source, including `modules/`, with a separate Cargo target and Git index. The local-isolation runner deliberately weakened and restored guards in its owning worktree, sequentially, before testing the restored source. No product-source changes are retained.
- No VM was started. Scripted browser receipts below are fixture proof only; no full installed desktop, external account or device qualification is inferred. GitHub CI is not claimed green.

## Setup and required check

| Command                                    | Exit | Result                                 |
| ------------------------------------------ | ---- | -------------------------------------- |
| `pnpm install --frozen-lockfile --offline` | 0    | Existing lockfile dependencies only    |
| `pnpm build:app-map`                       | 0    | Built before disposable database gates |
| `pnpm test:rust-phase8-rehearsal-unit`     | 0    | 78 tests passed                        |

## Assigned commands

Exit codes are the gate receipt’s `### FINAL rc=`, not the waiter or a pipeline. Rust totals sum printed binaries and include repeated prerequisites; they are not unique-case counts. Ignored and filtered cases are not passes. Fixed success markers are separate from test-case totals and can include cleanup assertions. Receipt suffixes identify retained private scratch logs; the proof artifact contains selected sanitized receipt lines. Setup attempts and isolated reruns are listed separately below. The main table preserves the primary invocation after setup retries; the summary uses the latest completed isolated rerun where one exists.

| Command                                       | Primary receipt | Primary exit | Primary printed totals or outcome                                                                                                                                                |
| --------------------------------------------- | --------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-phase6-catalog-and-review`    | `nttuax`        | 0            | Rust: 1 passed / 0 failed / 0 ignored                                                                                                                                            |
| `pnpm test:rust-phase6-catalog-screens`       | `a7bwYP`        | 0            | Rust: 4 passed / 0 failed / 0 ignored; 11 PASS/ok markers                                                                                                                        |
| `pnpm test:rust-phase6-exit-journey`          | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase6-install-requests`      | `yGsSmK`        | 0            | Rust: 1 passed / 0 failed / 0 ignored                                                                                                                                            |
| `pnpm test:rust-phase6-install-screens`       | `n3Xzvz`        | 0            | Rust: 2 passed / 0 failed / 0 ignored; 11 PASS/ok markers                                                                                                                        |
| `pnpm test:rust-phase6-lifecycle-api`         | `lbvoka`        | 101          | Rust: 0 passed / 1 failed / 0 ignored; see failure notes                                                                                                                         |
| `pnpm test:rust-phase6-lifecycle-screens`     | `fDwSOa`        | 0            | Rust: 1 passed / 0 failed / 0 ignored; 9 PASS/ok markers                                                                                                                         |
| `pnpm test:rust-phase6-local-isolation`       | `dnlcxF`        | 0            | Rust: 32 passed / 0 failed / 1 ignored; 22 expected guard-removal failures caught                                                                                                |
| `pnpm test:rust-phase6-local-trust`           | `iMsGPe`        | 0            | Rust: 14 passed / 0 failed / 0 ignored                                                                                                                                           |
| `pnpm test:rust-phase6-module-policy`         | `suXeTi`        | 0            | Rust: 1 passed / 0 failed / 0 ignored; 2 PASS/ok markers                                                                                                                         |
| `pnpm test:rust-phase6-offline-bundle`        | `ob9kih`        | 1            | Rust: 20 passed / 0 failed / 0 ignored; Python unittest: 10 + 2 tests (see receipt for status); 1 expected release refusal controls caught; 1 PASS/ok markers; see failure notes |
| `pnpm test:rust-phase6-registry-api`          | `F4rjwa`        | 0            | Rust: 22 passed / 0 failed / 0 ignored                                                                                                                                           |
| `pnpm test:rust-phase6-registry-artifacts`    | `snlds5`        | 0            | Rust: 21 passed / 0 failed / 0 ignored                                                                                                                                           |
| `pnpm test:rust-phase6-revocation-runtime`    | `i416eo`        | 0            | Rust: 10 passed / 0 failed / 0 ignored                                                                                                                                           |
| `pnpm test:rust-phase6-trust-screens`         | `8jRP3t`        | 0            | Rust: 1 passed / 0 failed / 0 ignored; 14 PASS/ok markers                                                                                                                        |
| `pnpm test:rust-phase6-update-api`            | `cGxknm`        | 0            | Rust: 2 passed / 0 failed / 0 ignored                                                                                                                                            |
| `pnpm test:rust-phase7-app-screens`           | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase7-backup`                | `ZJ1X85`        | 0            | No Rust aggregate printed; 30 PASS/ok markers                                                                                                                                    |
| `pnpm test:rust-phase7-backup-screens`        | `I8VNLM`        | 1            | No Rust aggregate printed; 4 PASS/ok markers; see failure notes                                                                                                                  |
| `pnpm test:rust-phase7-docker-export`         | `8eu1LH`        | 1            | No Rust aggregate printed; 10 PASS/ok markers; see failure notes                                                                                                                 |
| `pnpm test:rust-phase7-docker-import`         | `HdulhN`        | 1            | No Rust aggregate printed; 6 PASS/ok markers; see failure notes                                                                                                                  |
| `pnpm test:rust-phase7-import-screen`         | `txGLdO`        | 1            | No Rust aggregate printed; 6 PASS/ok markers; see failure notes                                                                                                                  |
| `pnpm test:rust-phase7-instance-service`      | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase7-key-custody`           | `AkdV4Y`        | 0            | No Rust aggregate printed; 14 trailing : ok markers                                                                                                                              |
| `pnpm test:rust-phase7-linux-packages`        | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase7-mac-package`           | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase7-os-trust`              | `t5xy8m`        | 0            | Rust: 2 passed / 0 failed / 0 ignored; 4 PASS/ok markers                                                                                                                         |
| `pnpm test:rust-phase7-pg-bundle`             | `E97E3z`        | 0            | No Rust aggregate printed                                                                                                                                                        |
| `pnpm test:rust-phase7-restore`               | `29WzaP`        | 0            | No Rust aggregate printed; 15 PASS/ok markers                                                                                                                                    |
| `pnpm test:rust-phase7-update-feed`           | `oTMIaU`        | 0            | Rust: 1 passed / 0 failed / 0 ignored                                                                                                                                            |
| `pnpm test:rust-phase7-update-rollback`       | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase7-update-switch`         | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase7-windows-package`       | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase8-address-takeover`      | —               | —            | Skipped; reason below                                                                                                                                                            |
| `pnpm test:rust-phase8-export-notes`          | —               | —            | **Not run**; no exit or totals                                                                                                                                                   |
| `pnpm test:rust-phase8-export-screen`         | `bGrvKM`        | 0            | Rust: 1 passed / 0 failed / 0 ignored; 1 PASS/ok markers                                                                                                                         |
| `pnpm test:rust-phase8-inventory`             | `PzloH0`        | 0            | No Rust aggregate printed; 34 PASS/ok markers                                                                                                                                    |
| `pnpm test:rust-phase8-pending-jobs`          | `IWl3TZ`        | 1            | No Rust aggregate printed; 31 PASS/ok markers; see failure notes                                                                                                                 |
| `pnpm test:rust-phase8-pending-jobs-controls` | `WCQsht`        | 1            | No Rust aggregate printed; 3 PASS/ok markers; see failure notes                                                                                                                  |
| `pnpm test:rust-phase8-worker-swap`           | `jyYPzY`        | 5            | No Rust aggregate printed; see failure notes                                                                                                                                     |

## Exact wrapper recipes

Named selections without arguments were passed directly to `--gate`. The following scratch-only executable wrappers supplied each runner’s required fixture paths. The backup-screen wrapper shown is the isolated-rerun version; its primary invocation lacked the explicit browser cache and service-marker correction. All inherited the common environment above, `TMPDIR` and `RUNNER_TEMP` under scratch, and `PHASE7_BACKUP_POSTGRES=$F85B_SCRATCH/postgres`. The bundle was copied from the existing staged bundle and validated by the named PostgreSQL bundle gate; it was not rebuilt or installed. Docker export/import used the runner’s default published `ghcr.io/motioneso/moss:edge` image, not a newly built image from this source snapshot; that mutable external prerequisite is not proof of the pinned source’s image artifact.

```sh
# Common final environment; setup corrections are explained below.
export CARGO_HOME="$F85B_SCRATCH/cargo-home"
export CARGO_TARGET_DIR="$F85B_SCRATCH/target-host"
export RUSTUP_HOME="$HOME/.rustup" RUSTUP_TOOLCHAIN=1.95.0
export TMPDIR="$F85B_SCRATCH/tmp" RUNNER_TEMP="$F85B_SCRATCH/tmp"
export CARGO_BUILD_JOBS=4 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_INCREMENTAL=0 RUST_TEST_THREADS=1 PYTHONDONTWRITEBYTECODE=1
export PHASE7_BACKUP_POSTGRES="$F85B_SCRATCH/postgres"
export PLATFORM_CARGO_TARGET_DIR="$F85B_SCRATCH/target-platform-host"
export PLAYWRIGHT_BROWSERS_PATH="$HOME/.cache/ms-playwright"
unset CARGO_NET_OFFLINE INVOCATION_ID
# Cargo on PATH is the admission/nice/-j-4 wrapper described above.

# pg-bundle.sh
pnpm test:rust-phase7-pg-bundle --postgres "$PHASE7_BACKUP_POSTGRES" --scratch "$F85B_SCRATCH/pg-bundle-proof"

# backup.sh
pnpm test:rust-phase7-backup --scratch "$F85B_SCRATCH/backup-proof"

# backup-screens.sh
unset INVOCATION_ID
pnpm test:rust-phase7-backup-screens --scratch "$F85B_SCRATCH/backup-screens-proof" --proof "$F85B_SCRATCH/screens/backup"

# docker-import.sh
pnpm test:rust-phase7-docker-import --live-source --scratch "$F85B_SCRATCH/docker-import-proof"

# import-screen.sh
pnpm test:rust-phase7-import-screen --scratch "$F85B_SCRATCH/import-screen-proof" --proof "$F85B_SCRATCH/screens/import"

# key-custody.sh
cargo +1.95.0 build --locked --offline --manifest-path rust-spike/Cargo.toml -p keystore --bins
pnpm test:rust-phase7-key-custody --scratch "$F85B_SCRATCH/key-custody-proof"

# restore.sh
pnpm test:rust-phase7-restore --scratch "$F85B_SCRATCH/restore-proof" --proof "$F85B_SCRATCH/screens/restore"

# worker-swap.sh
cd "$F85B_SCRATCH/control-source"
export CARGO_TARGET_DIR="$F85B_SCRATCH/target-controls"
export RELEASE_PROOF_DIR="$F85B_SCRATCH/logs/release-controls"
pnpm test:rust-phase8-worker-swap
git diff --exit-code

# pending-controls.sh
cd "$F85B_SCRATCH/control-source"
export CARGO_TARGET_DIR="$F85B_SCRATCH/target-controls"
export RELEASE_PROOF_DIR="$F85B_SCRATCH/logs/release-controls"
pnpm test:rust-phase8-pending-jobs-controls "$F85B_SCRATCH/tmp"
git diff --exit-code

# offline-bundle.sh
cd "$F85B_SCRATCH/control-source"
export CARGO_TARGET_DIR="$F85B_SCRATCH/target-controls"
export RELEASE_PROOF_DIR="$F85B_SCRATCH/logs/release-controls"
pnpm test:rust-phase6-offline-bundle
git diff --exit-code

```

For screen gates, `CATALOG_OUT`, `INSTALL_OUT`, `LIFECYCLE_OUT`, `TRUST_OUT`, `EXIT_OUT` and `EXPORT_OUT` selected separate subfolders under `$F85B_SCRATCH/screens`. The owning scripts reserved their development ports through `devports`. After the initial backup-screen attempt, `PLAYWRIGHT_BROWSERS_PATH` was explicitly preserved at the existing browser cache so disposable fixture homes could find Chromium; no browser was installed. The pending-jobs runner also needs `PLATFORM_CARGO_TARGET_DIR`; the original-worktree run used `$F85B_SCRATCH/target-platform-host`, while the control copy’s default platform target was already under that scratch copy.

## Failures, setup retries and isolated reruns

Initial `catalog-and-review` and `catalog-screens` setup attempts each exited **101** while linking `moss-server`, before any test ran. An extra global `CARGO_NET_OFFLINE=true` in the scratch launcher caused `ort-sys` to skip its already-cached runtime distribution. Its exact CPU distribution was present and matched the locked crate’s distribution table. Removing that extra global variable let normal `--offline` Cargo invocations use the cache. Both named gates were rerun on the unchanged commit; their final results are in the table. No source or test deadline was changed.

Each isolated rerun used a fresh gate database on the same pinned commit, with no other gate from this shard active. Other box work could continue under the compile exception. No assertion or time budget was loosened; no result is classified as a load-only time-budget retry.

- **Lifecycle API:** primary `lbvoka` and isolated `ggpnPz` both exited **101**, each with 0 passed / 1 failed / 0 ignored. At `rust-spike/module-host/tests/phase6_lifecycle_api.rs:398`, after a typed-name mismatch was refused, `assert_eq!(revision(), before)` observed **5 instead of 3**. This repeated value assertion remains unresolved.
- **Worker swap:** `jyYPzY`, exit **5**, stopped before build, mutation or tests. The exact `.route("/service-worker.js", get(service_worker))` anchor was absent from `rust-spike/shell/app/src/main.rs`. This preflight failure has no isolated test to select.
- **Pending-job controls:** `WCQsht`, exit **1**. Three expected refusal assertions were caught. Control four, `a job silently vanishes`, refused because its mutation no longer matched the source. That control and the remaining five were not executed: `a job silently vanishes`, `payload kept on every row`, `receipt matches on key alone`, `release ignores disposition`, `second import duplicates`, and `release uses a fresh key each time`. The private copy’s `git diff --exit-code` passed afterward. This is a mutation-precondition failure, not an unexpected failing test to rerun.
- **Offline bundle:** `ob9kih`, exit **1**. Positive stages printed **20 Rust passes / 0 failures / 0 ignored**, and Python unittest **10 + 2 cases, both OK**. The compiled bootstrap installed tasks and cached finance/meals with socket creation denied (`ENETDOWN`). Refusal control one was caught. Control two stopped before mutation/testing because `trust::verify(first_party_key, entry.digest.as_bytes(), entry.signature)?;` was not present exactly once in `rust-spike/module-host/src/bundle.rs`. **Controls 2–15 were not executed.** The private copy’s diff check passed afterward. No unexpected failing test exists to select for an isolated rerun.
- **Backup screens, corrected setup:** primary `I8VNLM` exited **1**, before any browser checkpoint or screenshot directory. The disposable fixture changes `HOME`, hiding the existing Playwright cache. A standalone launch with an empty fixture-style home failed with “Executable doesn't exist”; the same launch with the existing `PLAYWRIGHT_BROWSERS_PATH` passed. No browser was installed. The isolated gate also cleared inherited `INVOCATION_ID`: the fixture starts its server directly in a private D-Bus/keyring session, whereas `backup_restore.rs:73` selects `systemd-run --user` when that parent-service marker exists. With both environment corrections, isolated `oSwGx8` exited **0**, with 10 fixed success markers, the full desktop/phone journey, and restored database-record/attachment bytes checked. This is environment-corrected fixture proof, not managed-service proof or a load-only retry.
- **Docker export:** primary `8eu1LH` and isolated `0qk0Az` both exited **1** with the same source-fencing refusal: a container was running or restartable with a source volume/folder mounted. `one_writer.rs` checks all host containers for read/write source-mount overlap, excluding read-only mounts and stopped/non-restartable containers. The blocking object was not identified or changed. Both throwaway stacks were cleaned. This is a shared-host gate refusal; a source defect is not established.
- **Docker import:** primary `HdulhN` and isolated `Z7q4OQ` both exited **1** at `phase7_docker_import.py:52`: successful source export with recovery input through its private pipe was not established. Native import was not reached. Private pipe contents were not opened, so the child’s underlying cause is not established. Both throwaway stacks were cleaned.
- **Import screen:** primary `txGLdO` and isolated `JsLz7t` both exited **1** at `throwaway Docker source exports for the screen proof`, before the browser journey. Both throwaway stacks were cleaned.
- **Pending jobs:** primary `IWl3TZ` and isolated `Sy5PtI` both exited **1**, each after **31 `ok:` markers**, including job/schedule classifications, payload minimization, report privacy, duplicate-import refusal and pre-activation non-claimability. At `phase8_pending_jobs.py:163`, `pending_jobs_fixture release` exited **101**. The runner withheld its private output; it was not opened and the underlying Rust error is not established. Release, repeat-release idempotency and claiming after activation remain unproven. Both throwaway stacks were cleaned.

| Additional invocation                                      | Receipt  | Exit | Printed Rust totals                           |
| ---------------------------------------------------------- | -------- | ---- | --------------------------------------------- |
| `pnpm test:rust-phase6-catalog-screens (initial setup)`    | `MABywJ` | 101  | No Rust aggregate printed                     |
| `pnpm test:rust-phase6-catalog-and-review (initial setup)` | `2VlC5G` | 101  | No Rust aggregate printed                     |
| `pnpm test:rust-phase6-lifecycle-api (isolated rerun)`     | `ggpnPz` | 101  | 0 passed / 1 failed / 0 ignored               |
| `pnpm test:rust-phase7-backup-screens (isolated rerun)`    | `oSwGx8` | 0    | No Rust aggregate printed; 10 PASS/ok markers |
| `pnpm test:rust-phase7-docker-export (isolated rerun)`     | `0qk0Az` | 1    | No Rust aggregate printed; 10 PASS/ok markers |
| `pnpm test:rust-phase7-docker-import (isolated rerun)`     | `Z7q4OQ` | 1    | No Rust aggregate printed; 6 PASS/ok markers  |
| `pnpm test:rust-phase7-import-screen (isolated rerun)`     | `JsLz7t` | 1    | No Rust aggregate printed; 6 PASS/ok markers  |
| `pnpm test:rust-phase8-pending-jobs (isolated rerun)`      | `Sy5PtI` | 1    | No Rust aggregate printed; 31 PASS/ok markers |

## Skipped commands

- `pnpm test:rust-phase6-exit-journey`: Requires real OS firewall authorization through pkexec on this host; scripted approval is enabled only on disposable CI. A full native firewall journey needs an isolated VM or owner interaction, which this shard excludes.
- `pnpm test:rust-phase7-app-screens`: Runner asserts GITHUB_ACTIONS=true (Disposable CI only); not runnable on the shared host without bypassing its safety guard.
- `pnpm test:rust-phase7-instance-service`: Full gate restarts the user service manager and is guarded for disposable CI. The --local-lifecycle-only variant is explicitly not the full login gate.
- `pnpm test:rust-phase7-linux-packages`: Requires --fresh-vm and installs a package into that fresh VM; VMs are excluded by this brief.
- `pnpm test:rust-phase7-mac-package`: Requires Darwin and a real .app/.dmg installation; no Mac in this shard.
- `pnpm test:rust-phase7-update-rollback`: Runner asserts GITHUB_ACTIONS=true (Disposable CI only during the quiet-box hold). No VM/disposable CI in this shard.
- `pnpm test:rust-phase7-update-switch`: Runner asserts GITHUB_ACTIONS=true and says the full journey must never run on the shared box.
- `pnpm test:rust-phase7-windows-package`: Requires native Windows and a disposable GitHub Windows runner; installs an installer and drives native buttons.
- `pnpm test:rust-phase8-address-takeover`: Requires --vm and a task-owned VM; VMs are excluded by this brief.

## Not run / not proven

- `pnpm test:rust-phase8-export-notes`: **Not run**. Requires a fresh complete native release distribution, including every first-party guest/UI package and release binaries. That prerequisite was not built in this bounded shard session; no debug or older distribution was substituted.
- Skipped native-platform and disposable-CI journeys, real providers/accounts, devices, and cases without a passing owning-gate receipt remain unproven. An ignored case is not a pass for that invocation; where its owning gate ran, use that separate receipt. No ledger closure, full all-green qualification or production move is claimed.

## Final validation and cleanup

- `pnpm test:rust-phase8-rehearsal-unit`: exit 0, 78 tests passed.
- All 38 gate receipts reconciled: the same pinned commit and fingerprint, 38 clean starts, 38 final exit codes, and 38 removed gate database containers.
- The original worktree and private control copy both passed `git diff --exit-code` before this report was added.
- Report formatting (`pnpm exec prettier --check`) and `git diff --check` passed.
- No VM was started. Task runtime and private-session audits found no remaining owned processes. All task Cargo targets and private fixture/source copies were removed. Raw receipts and the proof recipe remain outside Git.
