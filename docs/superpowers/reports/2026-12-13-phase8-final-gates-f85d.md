# F85d: pinned named module gate receipts

JS-647, 2026-12-13. Verification evidence only. **Checkpoint: the gate queue is still running.** **The full static/live-database qualification is not established.** No ledger or runbook is changed.

Latest full-command outcomes: **12 passed, 1 failed, 3 skipped, 33 not run**, using complete setup-correction reruns where present. Initial command exits are retained in the main table; isolated single-test reruns remain separate evidence and do not replace a whole-command failure.

## Source and isolation

- Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. Every named invocation begins from a clean `git archive` snapshot with its own Git index under the task-assigned scratch folder. The report is committed separately in the owning task worktree, whose starting commit is `29d171bd1dc01a579a38c61df1b981ca1b92229a`. No retained product-source changes. Owning negative-control scripts deliberately weaken guards, check the expected failures, and restore the source before the next command.
- Every database command uses the repository `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate <selection>`, followed by `scripts/run-gate.sh wait --follow --log <receipt>`. Each invocation has a fresh disposable pgvector server and migration bootstrap. No production or live development database was used.
- `$F85D_SCRATCH` denotes the task-assigned scratch folder. Cargo home contains a copy of the existing registry cache. Host, guest and component-encoder targets are task-owned and separated. Rust 1.95.0, locked offline dependencies, nice 10, four build jobs, one test thread, disabled incremental compilation and no debug information were used. A renamed admission wrapper serializes this shard's Cargo invocations, admitting a compile only with at most two other exact Cargo processes and at least 12 GiB available. No two heavy compiles from this shard were started together.
- The full Rust home supplies normal builds. An existing build-only Rust home supplies `wasm32-wasip2` for generated guest builds; both report `rustc 1.95.0 (59807616e 2026-04-14)`. No toolchain or third-party tool was installed. Bash startup keeps the admission wrapper first on PATH when repository scripts prepend the Rust proxy directory. Test selections and deadlines are unchanged.
- Standalone root-workspace `usefulness-rules` builds and their metadata lookup use `$F85D_SCRATCH/target-usefulness`. This was introduced after the documented unhashed library collision. Before a host build changes workspace, test/build mode, package selection or features, the wrapper removes only the rules-package artifacts if its unhashed rlib is present. This prevents a later workspace from reusing an overwritten file; the remaining host target stays cached. People uses F79's explicit `JS177_PEOPLE_FUEL=200000000` setting.
- The companion database fixture receives a task-owned copy of an existing staged PostgreSQL 17.11 bundle. It is separate from the disposable gate server's PostgreSQL version. Optional hold-open and real-model environment variables are unset. Commands that automatically read a real model credential are skipped rather than executed.
- No VM was started. Scripted server assertions are fixture evidence; no full installed application journey or GitHub CI result is inferred.

## Setup and required check

| Command                                    | Exit | Result                                 |
| ------------------------------------------ | ---- | -------------------------------------- |
| `pnpm install --frozen-lockfile --offline` | 0    | Existing lockfile dependencies only    |
| `pnpm build:app-map`                       | 0    | Built before disposable database gates |
| `pnpm test:rust-phase8-rehearsal-unit`     | 0    | 78 tests passed                        |

## Assigned commands

Exit codes come from each receipt's `### FINAL rc=`, not a pipeline or the waiter. Rust totals sum printed test binaries and include repeated prerequisites; they are not unique-case counts. Ignored and filtered tests are not passes. Expected failures hidden inside successful negative-control drivers are not primary command failures. Receipt suffixes identify retained private scratch logs.

| Command                                    | Receipt  | Exit | Printed totals or outcome                                                                                           |
| ------------------------------------------ | -------- | ---- | ------------------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-linux-creation`            | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-linux-desktop`             | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-linux-runtime`             | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-native-bundle`             | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-meals`                     | `J1WqxA` | 0    | Rust: 139 / 0 / 0 passed / failed / ignored; 26 PASS/ok markers                                                     |
| `pnpm test:rust-meals-live`                | —        | —    | Skipped; reason below                                                                                               |
| `pnpm test:rust-meetings`                  | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-meetings-companion`        | `akhfEf` | 101  | No aggregate test total printed                                                                                     |
| `pnpm test:rust-meetings-companion-server` | `It0Q6E` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-meetings-live`             | —        | —    | Skipped; reason below                                                                                               |
| `pnpm test:rust-memory-live`               | `rRiGxN` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-module-ai`                 | `sk7VZn` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                        |
| `pnpm test:rust-module-assembly`           | `JvMFpF` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                        |
| `pnpm test:rust-module-bootstrap`          | `rtjyGu` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                        |
| `pnpm test:rust-module-host`               | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-module-publisher`          | `FuQNpQ` | 0    | Rust: 38 / 0 / 0 passed / failed / ignored                                                                          |
| `pnpm test:rust-news-live`                 | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-news-reader`               | `Doobat` | 0    | Rust: 9 / 0 / 0 passed / failed / ignored; parity: 522 cases checked, 0 differ; parity: 522 cases checked, 0 differ |
| `pnpm test:rust-notes`                     | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-notes-ingest`              | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-notes-server`              | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-notifications-server`      | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-people-large`              | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-people-server`             | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-plaid-live`                | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-proactive-feedback`        | `LHCM2D` | 101  | Rust: 7 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-proactive-server`          | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-proactive-settings`        | `tNCugI` | 101  | No aggregate test total printed                                                                                     |
| `pnpm test:rust-proactive-settings-server` | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-public-web`                | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-scratchpad`                | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-scratchpad-live`           | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-sports`                    | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-sports-live`               | —        | —    | Skipped; reason below                                                                                               |
| `pnpm test:rust-standins`                  | `eKL52q` | 0    | Rust: 52 / 0 / 0 passed / failed / ignored                                                                          |
| `pnpm test:rust-suite-live`                | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-tasks`                     | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-tasks-jobs`                | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-tasks-privacy`             | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-tasks-server`              | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-tasks-ui`                  | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-today-hero-live`           | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-weather-live`              | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-weather-preferences`       | `JhICT0` | 0    | Rust: 10 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                       |
| `pnpm test:rust-web-research`              | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-web-research-live`         | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-wellness`                  | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-wellness-live`             | —        | —    | **Not run**                                                                                                         |
| `pnpm test:rust-wellness-ui`               | —        | —    | **Not run**                                                                                                         |

## Full-command reruns after setup correction

The cache collision was investigated after two matching compiler failures; the already-running companion command completed with the same diagnostics before the queue paused. Cargo metadata resolved one serde_json version (1.0.154), while two rules-crate fingerprints recorded different dependency identities and the shared target contained one unhashed rlib. A package-scoped `cargo +1.95.0 clean --manifest-path rust-spike/module-host/Cargo.toml -p usefulness-rules` removed only the collided package artifacts. The standalone rules target was separated before these fresh disposable-gate reruns. No source or test deadline changed.

| Command                             | Receipt  | Exit | Printed totals                                                |
| ----------------------------------- | -------- | ---- | ------------------------------------------------------------- |
| `pnpm test:rust-proactive-feedback` | `2pdE6u` | 0    | Rust: 10 / 0 / 0 passed / failed / ignored; 8 PASS/ok markers |
| `pnpm test:rust-proactive-settings` | `yAIxcf` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                     |
| `pnpm test:rust-meetings-companion` | `5gC3g0` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                     |

## Exact environment and recipes

Named commands are passed directly to `--gate`. Isolated rerun wrappers source the same task environment, then run the same named command with a Cargo admission filter selecting the failed test by its full name with `--exact`. All prerequisite builds retain their original commands; only the matching manifest/test target is filtered. Each isolated invocation gets a new disposable database. No failing gate exit is replaced by a later pass.

```sh
export CARGO_HOME="$F85D_SCRATCH/cargo-home"
export CARGO_TARGET_DIR="$F85D_SCRATCH/target-host"
export RUSTUP_HOME="$HOME/.rustup" RUSTUP_TOOLCHAIN=1.95.0
export MOSS_GUEST_RUSTUP_HOME="<existing Rust 1.95 home with wasm32-wasip2>"
export MOSS_HOST_TARGET_DIR="$CARGO_TARGET_DIR"
export TMPDIR="$F85D_SCRATCH/tmp" RUNNER_TEMP="$F85D_SCRATCH/tmp"
export JARVIS_GATE_DIR="$F85D_SCRATCH/logs"
export CARGO_BUILD_JOBS=4 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=1
export PYTHONDONTWRITEBYTECODE=1
export PLAYWRIGHT_BROWSERS_PATH="$HOME/.cache/ms-playwright"
export MOSS_COMPANION_PG="$F85D_SCRATCH/postgres"
export JS177_PEOPLE_FUEL=200000000
export TASKS_UI_OUT="$F85D_SCRATCH/tasks-ui"
export WELLNESS_UI_OUT="$F85D_SCRATCH/wellness-ui"
# TASKS, MEALS, MEETINGS, WEATHER, SPORTS, NEWS, SCRATCHPAD, WELLNESS,
# WEB_RESEARCH and BRIEFINGS each use <MODULE>_GUEST_TARGET_DIR=$F85D_SCRATCH/target-guest.
# Cargo on PATH is the admission/nice/-j-4 wrapper; BASH_ENV preserves its precedence.
unset INVOCATION_ID NEWS_LIVE_HOLD NEWS_LIVE_MODEL MOSS_MEETINGS_HOLD
unset MOSS_MEALS_HOLD WELLNESS_LIVE_HOLD SPORTS_LIVE_HOLD WEATHER_LIVE_HOLD
unset BRIEFINGS_REAL_MODEL_URL BRIEFINGS_REAL_MODEL_KEY_FILE BRIEFINGS_REAL_MODEL_NAME
```

## Failures and isolated reruns

| Command / exact failed test                                                                                  | Receipt  | Exit | Printed totals                            |
| ------------------------------------------------------------------------------------------------------------ | -------- | ---- | ----------------------------------------- |
| `pnpm test:rust-meetings-companion-server` / `installed_meetings_package_serves_routes_from_the_real_server` | `WEt9Uc` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored |

- **`pnpm test:rust-proactive-feedback`:** Initial invocation failed before its selected tests ran: 28 E0308/E0277/E0631 diagnostics in proactive_cards.rs, proactive_settings.rs and quiet_hours.rs. Both serde_json types were version 1.0.154. Two usefulness-rules fingerprints had different serde_json dependency identities but shared an unhashed libusefulness_rules.rlib in the host target. The standalone rules build and host build are now isolated; a package-scoped cargo clean removed the collided rules artifacts. Corrected full-command reruns are recorded separately.

- **`pnpm test:rust-proactive-settings`:** Initial invocation failed before its selected tests ran: 28 E0308/E0277/E0631 diagnostics in proactive_cards.rs, proactive_settings.rs and quiet_hours.rs. Both serde_json types were version 1.0.154. Two usefulness-rules fingerprints had different serde_json dependency identities but shared an unhashed libusefulness_rules.rlib in the host target. The standalone rules build and host build are now isolated; a package-scoped cargo clean removed the collided rules artifacts. Corrected full-command reruns are recorded separately.

- **`pnpm test:rust-meetings-companion`:** Initial invocation failed before its selected tests ran: 28 E0308/E0277/E0631 diagnostics in proactive_cards.rs, proactive_settings.rs and quiet_hours.rs. Both serde_json types were version 1.0.154. Two usefulness-rules fingerprints had different serde_json dependency identities but shared an unhashed libusefulness_rules.rlib in the host target. The standalone rules build and host build are now isolated; a package-scoped cargo clean removed the collided rules artifacts. Corrected full-command reruns are recorded separately.

- **`pnpm test:rust-meetings-companion-server`:** The selected installed_meetings_package_serves_routes_from_the_real_server test panicked at rust-spike/module-host/tests/meetings_server.rs:263 while installing a package: "The module sets an unsupported finished-job retention". The exact selected test was rerun in a fresh disposable gate on the same source; both results are retained. No source or budget was changed.

## Skipped

- `pnpm test:rust-meals-live`: The server fixture automatically reads a local model-proxy credential and can invoke a real model provider; the brief excludes real-provider gates.
- `pnpm test:rust-meetings-live`: The server fixture automatically reads a local model-proxy credential and can invoke a real model provider; use the separate startup-only companion server gate for account-free coverage.
- `pnpm test:rust-sports-live`: The fixture automatically reads a local model-proxy credential and invokes a real model provider; the brief excludes real-provider gates.

## Not run / not proven

- `pnpm test:rust-linux-creation`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-linux-desktop`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-linux-runtime`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-native-bundle`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-meetings`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-module-host`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-news-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-notes`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-notes-ingest`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-notes-server`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-notifications-server`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-people-large`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-people-server`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-plaid-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-proactive-server`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-proactive-settings-server`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-public-web`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-scratchpad`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-scratchpad-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-sports`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-suite-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-tasks`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-tasks-jobs`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-tasks-privacy`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-tasks-server`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-tasks-ui`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-today-hero-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-weather-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-web-research`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-web-research-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-wellness`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-wellness-live`: Not yet reached at this checkpoint; no exit or test total is claimed.
- `pnpm test:rust-wellness-ui`: Not yet reached at this checkpoint; no exit or test total is claimed.
- Full static/live-database qualification, commands outside this shard, real providers/accounts, macOS, Windows runtime, VMs, physical devices and GitHub CI remain unproven. Ignored and filtered cases are not newly proven by native test totals.
