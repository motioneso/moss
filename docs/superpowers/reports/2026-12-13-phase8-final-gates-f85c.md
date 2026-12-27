# F85c: final-commit named module gate receipts

JS-646, 2026-12-13. **Partial evidence: 11 named commands passed, 4 returned nonzero, 2 were skipped and 33 remain Not run. The full-gates row remains open.** No ledger or runbook change is made here.

## Source and isolation

- Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. The task worktree was temporarily detached at this commit for execution. Source and tests were not edited. The task branch is restored before committing this report.
- Completed database gates used `.claude/skills/verify-gate/SKILL.md`: `scripts/run-gate.sh start --no-sweep --gate <selection>`, then `scripts/run-gate.sh wait --follow --log <receipt>`. Every selection owned a disposable pgvector server. Verdicts below are the gate sentinel `### FINAL rc=`, never a pipeline exit.
- Completed receipts record Node `v22.22.2`, pnpm `10.6.2`, PostgreSQL `17.12`, a clean tree and input fingerprint `05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`. No earlier shard receipt is reused.
- `$F85C_SCRATCH` means this task's assigned scratch folder. Cargo targets, registry cache, logs and launchers are task-owned there. Rust 1.95.0 uses the full toolchain under `$HOME/.rustup`; Cargo runs locked/offline at nice 10 with four build jobs and `RUST_TEST_THREADS=1`. A renamed admission wrapper checks at most two other exact Cargo processes and at least 12 GiB available, using the brief's coordinator exception. One task-owned Cargo command runs at a time. Guest and component-encoder targets are separated from the host target.
- No production or live development database was used. No VM was started. Named fixture gates do not establish installed-application, real-account/provider, Mac, physical-device or full CI qualification. The click gate ran its default fixture-page path (`CLICK_WEB` unset); its four passing checks qualify native alert routing and single-window/stop behavior, not the real web pages. No time-budget-only failure occurred in the completed selections.

## Setup and required check

| Command                                    | Exit | Result                                                                                                         |
| ------------------------------------------ | ---- | -------------------------------------------------------------------------------------------------------------- |
| `pnpm install --frozen-lockfile --offline` | 0    | Only lockfile-declared dependencies installed                                                                  |
| `pnpm build:app-map`                       | 0    | App map built before database gates                                                                            |
| `pnpm test:rust-phase8-rehearsal-unit`     | 0    | 78 tests passed                                                                                                |
| `$F85C_SCRATCH/web-prereqs.sh`             | 0    | Built the real shell web assets, server, network helper and runner from the pin; build-only, no UI test result |

## Named command inventory

The inventory uses the last completed unmodified named attempt for each command. The saved-chat owner-seeding wrapper is supplemental evidence and does not qualify the original named gate. Earlier attempts and isolated tests are recorded below; an isolated pass alone does not qualify a named gate. Totals are **passed / failed / ignored** for Rust and **passed / failed / skipped** for Node TAP. They sum printed test binaries, including prerequisite runs and doctests; they are not unique-case totals. Ignored or filtered cases are not passes. A successful prerequisite does not qualify a later failed or unrun selection. Receipt suffixes identify the task-owned gate logs retained with local evidence.

| Command                                  | Receipt  | Exit | Printed totals or disposition                                                                     |
| ---------------------------------------- | -------- | ---- | ------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-weather`                 | `J2O1ra` | 0    | Rust 28 / 0 / 0                                                                                   |
| `pnpm test:rust-activity`                | `0RMMHi` | 0    | Rust 1 / 0 / 0                                                                                    |
| `pnpm test:rust-app-runtime-routing`     | `RMHKbd` | 101  | Rust 0 / 1 / 0                                                                                    |
| `pnpm test:rust-approvals`               | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-backtrack`               | `DcEbON` | 101  | Rust 61 / 0 / 17                                                                                  |
| `pnpm test:rust-backtrack-live`          | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-briefings`               | `Cj4SrO` | 0    | Rust 208 / 0 / 0; TAP 17 / 0 / 0                                                                  |
| `pnpm test:rust-briefings-live`          | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-briefings-today-proof`   | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-browser-live`            | `fRSZu7` | 101  | Rust 0 / 1 / 0                                                                                    |
| `pnpm test:rust-calendar`                | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-calendar-apply-security` | `mZVGcW` | 0    | Protection checks 4 passed / 0 failed; Rust test output captured by its driver                    |
| `pnpm test:rust-calendar-check`          | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-calendar-review-live`    | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-calendar-server`         | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-activity-live`      | —        | —    | **Skipped:** Uses the real signed-in Claude CLI and provider; excluded by brief.                  |
| `pnpm test:rust-chat-archive-live`       | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-attachments-live`   | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-bridge`             | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-bridge-live`        | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-followups-live`     | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-host`               | `dUNI3T` | 0    | Rust 335 / 0 / 91                                                                                 |
| `pnpm test:rust-chat-saved`              | `9fwxCq` | 101  | Rust 6 / 1 / 0                                                                                    |
| `pnpm test:rust-chat-saved-live`         | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-store`              | `a29C4q` | 0    | Rust 2 / 0 / 0                                                                                    |
| `pnpm test:rust-chat-summary-live`       | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-chat-voice`              | `bHkIbp` | 0    | Rust 1 / 0 / 0                                                                                    |
| `pnpm test:rust-chat-voice-live`         | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-click-live`              | `fPPKfF` | 0    | Click checks 4 passed; no numeric Rust/TAP summary                                                |
| `pnpm test:rust-commitments`             | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-commitments-live`        | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-commitments-screen`      | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-connectors-live`         | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-digest-live`             | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-digest-live-release`     | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-email`                   | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-email-greenmail-live`    | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-email-live`              | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-export`                  | `5KjWtg` | 0    | Rust 7 / 0 / 0                                                                                    |
| `pnpm test:rust-finance`                 | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-finance-live`            | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-finance-plaid-live`      | —        | —    | **Skipped:** Uses real Plaid sandbox account credentials and provider consent; excluded by brief. |
| `pnpm test:rust-finance-ui`              | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-goals`                   | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-goals-live`              | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-heartbeat-server`        | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-heartbeat-settings`      | `whtU7M` | 0    | Rust 2 / 0 / 0                                                                                    |
| `pnpm test:rust-install-endpoints`       | —        | —    | **Not run:** session boundary; no exit or totals                                                  |
| `pnpm test:rust-integrations-live`       | `RRTP1l` | 0    | Rust 1 / 0 / 0                                                                                    |
| `pnpm test:rust-job-retention-live`      | —        | —    | **Not run:** session boundary; no exit or totals                                                  |

## Earlier attempts and isolated reruns

| Selection                                                                          | Receipt  | Exit | Printed totals |
| ---------------------------------------------------------------------------------- | -------- | ---- | -------------- |
| `test:rust-app-runtime-routing` (initial attempt)                                  | `3rydKL` | 101  | Rust 0 / 1 / 0 |
| `test:rust-chat-saved` (supplemental full named command with scratch-seeded owner) | `eBtxI8` | 0    | Rust 7 / 0 / 0 |
| `test:rust-chat-saved` (live_jobs_post_into_main with disposable owner)            | `LDHny2` | 0    | Rust 1 / 0 / 0 |
| `test:rust-browser-live` (initial attempt)                                         | `SgJtJM` | 101  | Rust 0 / 1 / 0 |

## Nonzero results and limits

1. **Runtime routing, exit 101 twice:** the single named test panicked at `rust-spike/shell/connect/src/runtime_proof.rs:10` with `staged install` because `MOSS_CLEAN_INSTALL` was absent. The full named rerun (the command selects only this test) failed identically on the same source. The owning README also requires a new data folder, a claimed proof port and a staged Linux runtime/Postgres closure. That stage was not prepared here. This is missing setup, not a demonstrated runtime regression or a time-budget failure.
2. **Backtrack, exit 101:** its owning check completed 61 passed / 0 failed / 17 ignored. The next `package` selection in `modules/backtrack/tools/gate.ts` omits `--features package-tests`, required by `modules/backtrack/host/Cargo.toml`. Cargo refused before executing that selection; no assertion failed, so there was no failed test to rerun alone. The 17 installed cases were not qualified. Source was not repaired in this shard.

3. **Saved chat, exit 101:** the unmodified named gate returned 6 passed / 1 failed. It runs the ignored `live_jobs_post_into_main` helper without supplying `CHAT_SAVED_OWNER`, which the helper requires; the real live-chat proof normally supplies that owner. A scratch wrapper inserted a synthetic owner into fresh disposable databases: the failing test passed alone (1 passed), and the full named command passed all 7 tests under that additional fixture. Those are supplemental results; they do not qualify the original named gate or establish the live-chat proof. No source, assertion or timeout was changed. The proof renders the exact owner-seeding wrapper in a code block.

4. **Browser live, exit 101 twice:** the only selected test panicked at `rust-spike/module-host/tests/browser_live.rs:208` because `MOSS_BROWSER_DIR` was absent. The full named rerun (the command selects only this test) failed identically on the pin. The owning gate requires a provisioned pinned browser and bubblewrap. No new browser tool was installed; no rendered-page result is claimed.

## Skipped

- `pnpm test:rust-chat-activity-live`: Uses the real signed-in Claude CLI and provider; excluded by brief.
- `pnpm test:rust-finance-plaid-live`: Uses real Plaid sandbox account credentials and provider consent; excluded by brief.

## Not run / Not done

- `pnpm test:rust-approvals`: not reached within this session; no result is claimed.
- `pnpm test:rust-backtrack-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-briefings-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-briefings-today-proof`: not reached within this session; no result is claimed.
- `pnpm test:rust-calendar`: not reached within this session; no result is claimed.
- `pnpm test:rust-calendar-check`: not reached within this session; no result is claimed.
- `pnpm test:rust-calendar-review-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-calendar-server`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-archive-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-attachments-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-bridge`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-bridge-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-followups-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-saved-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-summary-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-chat-voice-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-commitments`: not reached within this session; no result is claimed.
- `pnpm test:rust-commitments-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-commitments-screen`: not reached within this session; no result is claimed.
- `pnpm test:rust-connectors-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-digest-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-digest-live-release`: not reached within this session; no result is claimed.
- `pnpm test:rust-email`: not reached within this session; no result is claimed.
- `pnpm test:rust-email-greenmail-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-email-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-finance`: not reached within this session; no result is claimed.
- `pnpm test:rust-finance-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-finance-ui`: not reached within this session; no result is claimed.
- `pnpm test:rust-goals`: not reached within this session; no result is claimed.
- `pnpm test:rust-goals-live`: not reached within this session; no result is claimed.
- `pnpm test:rust-heartbeat-server`: not reached within this session; no result is claimed.
- `pnpm test:rust-install-endpoints`: not reached within this session; no result is claimed.
- `pnpm test:rust-job-retention-live`: not reached within this session; no result is claimed.

No all-green full-suite claim, ledger update, runbook update or production move follows from this partial report.
