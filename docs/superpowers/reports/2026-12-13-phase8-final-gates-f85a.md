# F85a: final-commit foundation, integration, Memory and Connectors receipts

JS-644, 2026-12-13. **All 15 assigned commands completed with exit 0 on the pinned commit.**
The coordinator combines F85a–f before updating the full-gates ledger row. This report changes no ledger, runbook, source, fixtures or test budgets.

## Source and isolation

- Tested commit: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. Every gate receipt records a clean launch tree and fingerprint `sha256:05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`. Source stayed unchanged throughout; this report was written after the commands finished.
- Node `v22.22.2`, pnpm `10.6.2`, PostgreSQL `17.12`, full Rust `1.95.0` via `RUSTUP_HOME="$HOME/.rustup"`. Locked project dependencies were installed offline, and the app map was built before integration commands.
- Every database command used the repository's `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate <pnpm-script>`, then `scripts/run-gate.sh wait --follow --log <returned-log>`. Each invocation owned a fresh disposable pgvector server and bootstrap migration. Both database environment aliases were supplied by that runner. No production or live development database was used.
- `$F85A_SCRATCH` means this task's assigned scratch folder. All Cargo targets lived under `$F85A_SCRATCH/target`; Memory guest, Connectors guest, UI and bindgen used separate subfolders. No target was shared with another source snapshot.
- Cargo ran at nice 10 with four jobs and locked/offline dependencies. Renamed scratch launchers checked at most two other exact `cargo` processes and at least 12 GiB available before admission, using the brief's coordinator exception. The initial launcher serialized whole Cargo commands. The later launcher held the same compile lock until Cargo's first `Running` line, then allowed tests to overlap another compile. At most two selector gates ran concurrently. Foundation and standalone integration owned separate servers. Native Rust tests inherited `RUST_TEST_THREADS=1`; selected database invocations retained their explicit single-thread argument. Scheduling changed; selections, controls, source and deadlines did not.
- Gate exits below are `### FINAL rc=`, confirmed by the runner's wait result. All 15 receipts include container-removal cleanup markers. No VM or browser was started. Task-owned targets were deleted after verification.

## Setup and required rehearsal

| Command                                    | Exit | Result                                    |
| ------------------------------------------ | ---- | ----------------------------------------- |
| `pnpm install --frozen-lockfile --offline` | 0    | Locked project dependencies installed     |
| `pnpm build:app-map`                       | 0    | Generated map before integration commands |
| `pnpm test:rust-phase8-rehearsal-unit`     | 0    | 78 tests passed                           |

## Completed command inventory

Rust totals sum every printed test binary and doctest, including repeated prerequisites. They are not unique-case counts. An ignored prerequisite case can subsequently run in the selected ignored-test invocation; filtered cases are not passes. `MEMORY_CONTROLS=all` and `CONNECTORS_CONTROLS=all` were used for every corresponding selector. Registry, mail-probe and sync-speed execute their ordinary tests in the prerequisite phase; their later ignored-only phase may select zero tests.

| Command                                                                          | Receipt suffix | Exit | Printed totals                                                                                                                                                                                    |
| -------------------------------------------------------------------------------- | -------------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pnpm verify:foundation`                                                         | `3uxtx8`       | 0    | Static and migration passed; unit: 1,749 files, 21,525 passed / 3 skipped; UAT: 14 files / 35 passed; integration: Test Files 476 passed / 2 skipped (478); Tests 4811 passed / 27 skipped (4838) |
| `pnpm test:integration`                                                          | `xVuZjl`       | 0    | Test Files 476 passed / 2 skipped (478); Tests 4811 passed / 27 skipped (4838)                                                                                                                    |
| `MEMORY_SUITE=dashboard MEMORY_CONTROLS=all pnpm test:rust-memory`               | `gOeXnq`       | 0    | 73 passed / 0 failed / 0 ignored / 0 filtered (sum of printed stages)                                                                                                                             |
| `MEMORY_SUITE=reembed MEMORY_CONTROLS=all pnpm test:rust-memory`                 | `OPYAcs`       | 0    | 75 passed / 0 failed / 0 ignored / 0 filtered (sum of printed stages)                                                                                                                             |
| `MEMORY_SUITE=account MEMORY_CONTROLS=all pnpm test:rust-memory`                 | `1LMc9O`       | 0    | 69 passed / 0 failed / 0 ignored / 0 filtered (sum of printed stages)                                                                                                                             |
| `CONNECTORS_SUITE=registry CONNECTORS_CONTROLS=all pnpm test:rust-connectors`    | `sTokj2`       | 0    | 196 passed / 0 failed / 0 ignored / 1 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=mail_probe CONNECTORS_CONTROLS=all pnpm test:rust-connectors`  | `0ugg5N`       | 0    | 200 passed / 0 failed / 0 ignored / 5 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=db CONNECTORS_CONTROLS=all pnpm test:rust-connectors`          | `CNWrFB`       | 0    | 204 passed / 0 failed / 9 ignored / 0 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=google_sync CONNECTORS_CONTROLS=all pnpm test:rust-connectors` | `bBrlt9`       | 0    | 201 passed / 0 failed / 6 ignored / 0 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=google CONNECTORS_CONTROLS=all pnpm test:rust-connectors`      | `tUWN4L`       | 0    | 205 passed / 0 failed / 8 ignored / 2 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=imap CONNECTORS_CONTROLS=all pnpm test:rust-connectors`        | `p2Vrza`       | 0    | 202 passed / 0 failed / 6 ignored / 1 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=refresh CONNECTORS_CONTROLS=all pnpm test:rust-connectors`     | `tjaBHn`       | 0    | 204 passed / 0 failed / 9 ignored / 0 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=outlook CONNECTORS_CONTROLS=all pnpm test:rust-connectors`     | `FRZwpU`       | 0    | 199 passed / 0 failed / 4 ignored / 0 filtered (sum of printed stages)                                                                                                                            |
| `CONNECTORS_SUITE=writes CONNECTORS_CONTROLS=all pnpm test:rust-connectors`      | `4oHC0Y`       | 0    | 205 passed / 0 failed / 10 ignored / 0 filtered (sum of printed stages)                                                                                                                           |
| `CONNECTORS_SUITE=sync_speed CONNECTORS_CONTROLS=all pnpm test:rust-connectors`  | `tZgxTZ`       | 0    | 196 passed / 0 failed / 0 ignored / 1 filtered (sum of printed stages)                                                                                                                            |

## Full foundation chain

The unmodified `pnpm verify:foundation` command reached every stage and returned 0:

1. `pnpm verify:static`: exit 0. Its successful `&&` chain completed `lint`, `format:check`, `check:file-size`, `check:design-tokens`, `check:ui-classes`, `check:migrated-sections`, `check:ui-catalogue`, `check:no-ambient-dates`, `check:no-dev-password`, `check:package-deps`, `check:migration-numbers`, `typecheck` (including `check:external-modules`) and `build:app-map`.
2. `pnpm test:unit`: exit 0; 1,749 files passed; 21,525 tests passed and 3 skipped (21,528 total).
3. `pnpm db:migrate`: exit 0; migrations and pg-boss schema, queues and runtime grants confirmed current.
4. `pnpm test:uat-seed`: exit 0; 14 files and 35 tests passed.
5. `pnpm test:integration`: exit 0; Test Files 476 passed / 2 skipped (478); Tests 4811 passed / 27 skipped (4838).

The standalone integration command has its own fresh database and receipt; it is recorded separately above.

## Isolated reruns and failures

No assigned command or test failed. No isolated failure rerun was needed, and no time or fuel budget was loosened. The six sync-speed measurements and their declared manifest fuel budget are retained in the task proof.

## Skipped commands

None of the 15 assigned commands was skipped. These selectors used repository fixtures and needed no real account, provider, Mac, VM or device. Framework-level skips and ignored/filtered counts remain visible above.

## Not run and proof limits

- No assigned command remains Not run or Not done.
- Other F85 shards, GitHub CI, browser/e2e qualification, installed desktop behavior, actual provider accounts, macOS, VMs and physical devices are outside this shard's evidence.
- Passing default gates does not qualify their skipped or filtered cases.

The task's recipe proof contains real receipt excerpts, totals and the fuel measurements. Local checkout and scratch paths are normalized in those excerpts; the private scratch folder retains original logs and launcher bodies. Public receipt suffixes identify the corresponding logs without publishing machine-specific addresses.
