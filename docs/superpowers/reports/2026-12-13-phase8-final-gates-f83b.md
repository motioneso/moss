# F83b: final Rust workspace and package gate receipts

JS-642, 2026-12-13. Source pinned to **`484fa1e0e171d55992ec75c94dcf4eff02316b58`**.

**Partial evidence; the full-gates row remains open.** All 84 format commands passed. Strict Clippy completed for 31 manifests (28 passed, 3 failed); 29 native workspace commands and Backtrack’s owning check completed successfully. 11 selected owning gates passed. The required rehearsal passed 78 tests. Remaining commands are **Not done** at the brief’s one-session boundary. No lint or test was weakened or repaired. The coordinator combines this report with F83a; this task does not change the ledger or runbook.

## Inputs and boundaries

- All checks used the pinned source in this task worktree, with no source edits. Only this report is committed after the checks. The source commit and clean-tree state were checked before and after execution.
- `$F83B_SCRATCH` denotes the task-assigned scratch folder. All Cargo targets, logs and launchers were below it. No target from another source snapshot was reused.
- The full Rust 1.95.0 toolchain came from `RUSTUP_HOME="$HOME/.rustup"`. The Cargo launcher set nice 10 and four build jobs, checked at most two other exact Cargo processes and at least 12 GiB available before admission, and serialized builds sharing a target using the launcher and Cargo’s artifact locks. This uses the brief’s coordinator exception. Later coordinator steering required one task-owned Cargo command at a time; the launcher added a global lock while retaining four jobs. Independent target builds before that steering could overlap.
- Every database-touching command, including the native sweep, ran through `scripts/run-gate.sh start --no-sweep --gate <selection>` and `scripts/run-gate.sh wait --follow --log <returned-log>`. Each selection owned a disposable Postgres server. Verdicts below use `### FINAL rc=`, with per-command workspace verdicts recorded independently. The sweep wrapper continues after child failures: its zero exit marks planned queue completion, not a green workspace sweep; every child Cargo exit is reported below.
- No production or live development database was used. No VM, installed application or browser proof was attempted. Network proof uses the real scripted server gate with a claimed development port and the repository shell HTML fixture.

## Setup and required check

| Command                                       | Exit | Result                                                                                |
| --------------------------------------------- | ---- | ------------------------------------------------------------------------------------- |
| Initial `test:rust-module-host-database` gate | 1    | Setup only: `tsx: not found`; no tests ran; disposable server removed.                |
| `pnpm install --frozen-lockfile --offline`    | 0    | Installed lockfile-declared dependencies in the fresh worktree; no new package added. |
| `pnpm test:rust-phase8-rehearsal-unit`        | 0    | 78 tests passed.                                                                      |

## Workspace commands

F79 continues F76’s inventory. The table lists all 84 manifests, including the six whose earlier commands had already completed. Every numeric cell is a fresh verdict here; Not run is missing evidence, not an old result reused.

```sh
cargo +1.95.0 fmt --manifest-path <manifest> --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> \
  --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path <manifest> \
  --workspace -j 4 -- --test-threads=1
```

Module UI adds `--features ssr` to Clippy and native tests. Backtrack host Clippy adds `--all-features` with the real component supplied. Backtrack native coverage is through `modules/backtrack/tools/check.sh`, which builds the component and enables `package-tests`; its receipt is below. Integrations host native tests use the real selftest-enabled guest artifact built from the same commit, with `INTEGRATIONS_CORE_WASM` pointing to the task-owned artifact.

Native totals are **passed / failed / ignored**, summed over printed test binaries and doctests. Ignored cases are not passes. A dash in a totals cell means no numeric summary was printed.

| Manifest                                          | Format exit | Strict Clippy exit | Native exit; passed / failed / ignored |
| ------------------------------------------------- | ----------- | ------------------ | -------------------------------------- |
| `rust-spike/Cargo.toml`                           | 0           | 0                  | 0; 313 / 0 / 3                         |
| `rust-spike/agents/Cargo.toml`                    | 0           | 0                  | 0; 59 / 0 / 0                          |
| `rust-spike/app-update/Cargo.toml`                | 0           | 0                  | 0; 3 / 0 / 0                           |
| `rust-spike/chat-store/Cargo.toml`                | 0           | 0                  | 0; 9 / 0 / 0                           |
| `rust-spike/host-jobs/Cargo.toml`                 | 0           | 0                  | 0; 115 / 0 / 62                        |
| `rust-spike/integrations/Cargo.toml`              | 0           | 0                  | 0; 1 / 0 / 0                           |
| `rust-spike/integrations/host/Cargo.toml`         | 0           | 0                  | 0; 9 / 0 / 6                           |
| `rust-spike/module-host/Cargo.toml`               | 0           | 0                  | 0; 341 / 0 / 91                        |
| `rust-spike/module-host/probes/plaid/Cargo.toml`  | 0           | 0                  | 0; 0 / 0 / 0                           |
| `rust-spike/module-publisher/Cargo.toml`          | 0           | 0                  | 0; 63 / 0 / 0                          |
| `rust-spike/module-sdk/Cargo.toml`                | 0           | 0                  | 0; 5 / 0 / 0                           |
| `rust-spike/module-ui/Cargo.toml`                 | 0           | 0                  | 0; 1 / 0 / 0                           |
| `rust-spike/network/Cargo.toml`                   | 0           | 0                  | 0; 62 / 0 / 0                          |
| `rust-spike/on-device/Cargo.toml`                 | 0           | 0                  | 0; 10 / 0 / 0                          |
| `rust-spike/platform/Cargo.toml`                  | 0           | 0                  | 0; 16 / 0 / 1                          |
| `rust-spike/push/Cargo.toml`                      | 0           | 0                  | 0; 5 / 0 / 0                           |
| `rust-spike/shell/Cargo.toml`                     | 0           | 0                  | 0; 268 / 0 / 10                        |
| `rust-spike/shell/native-check/Cargo.toml`        | 0           | 0                  | 0; 0 / 0 / 0                           |
| `rust-spike/standins/Cargo.toml`                  | 0           | 0                  | 0; 52 / 0 / 0                          |
| `rust-spike/ui/bindgen/Cargo.toml`                | 0           | 0                  | 0; 0 / 0 / 0                           |
| `rust-spike/ui/dioxus/Cargo.toml`                 | 0           | 0                  | 0; 0 / 0 / 0                           |
| `rust-spike/ui/leptos/Cargo.toml`                 | 0           | 0                  | 0; 0 / 0 / 0                           |
| `rust-spike/update-switch/Cargo.toml`             | 0           | 0                  | 0; 0 / 0 / 0                           |
| `rust-spike/zone/Cargo.toml`                      | 0           | 0                  | 0; 3 / 0 / 0                           |
| `modules/backtrack/bindings/Cargo.toml`           | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/backtrack/host/Cargo.toml`               | 0           | 0                  | See Backtrack check receipt            |
| `modules/backtrack/src/Cargo.toml`                | 0           | 0                  | See Backtrack check receipt            |
| `modules/briefings/bindings/Cargo.toml`           | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/briefings/host/Cargo.toml`               | 0           | 101                | 0; 7 / 0 / 13                          |
| `modules/briefings/src/Cargo.toml`                | 0           | 101                | 0; 188 / 0 / 0                         |
| `modules/calendar/host/Cargo.toml`                | 0           | 101                | 0; 6 / 0 / 7                           |
| `modules/calendar/src/Cargo.toml`                 | 0           | Not run            | Not run                                |
| `modules/calendar/ui/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/commitments/bindings/Cargo.toml`         | 0           | Not run            | Not run                                |
| `modules/commitments/host/Cargo.toml`             | 0           | Not run            | Not run                                |
| `modules/commitments/src/Cargo.toml`              | 0           | Not run            | Not run                                |
| `modules/connectors/host/Cargo.toml`              | 0           | Not run            | Not run                                |
| `modules/connectors/src/Cargo.toml`               | 0           | Not run            | Not run                                |
| `modules/connectors/ui/Cargo.toml`                | 0           | Not run            | Not run                                |
| `modules/email/host/Cargo.toml`                   | 0           | Not run            | Not run                                |
| `modules/email/src/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/email/ui/Cargo.toml`                     | 0           | Not run            | Not run                                |
| `modules/finance/bindings/Cargo.toml`             | 0           | Not run            | Not run                                |
| `modules/finance/host/Cargo.toml`                 | 0           | Not run            | Not run                                |
| `modules/finance/src/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/goals/bindings/Cargo.toml`               | 0           | Not run            | Not run                                |
| `modules/goals/host/Cargo.toml`                   | 0           | Not run            | Not run                                |
| `modules/goals/src/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/meals/bindings/Cargo.toml`               | 0           | Not run            | Not run                                |
| `modules/meals/host/Cargo.toml`                   | 0           | Not run            | Not run                                |
| `modules/meals/src/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/meetings/bindings/Cargo.toml`            | 0           | Not run            | Not run                                |
| `modules/meetings/host/Cargo.toml`                | 0           | Not run            | Not run                                |
| `modules/meetings/src/Cargo.toml`                 | 0           | Not run            | Not run                                |
| `modules/memory/host/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/memory/src/Cargo.toml`                   | 0           | Not run            | Not run                                |
| `modules/news/bindings/Cargo.toml`                | 0           | Not run            | Not run                                |
| `modules/news/host/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/news/reader/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/news/reader/tools/wasm-check/Cargo.toml` | 0           | Not run            | Not run                                |
| `modules/news/src/Cargo.toml`                     | 0           | Not run            | Not run                                |
| `modules/notes/src/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/notes/tools/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/people/src/Cargo.toml`                   | 0           | Not run            | Not run                                |
| `modules/people/tools/host-json/Cargo.toml`       | 0           | Not run            | Not run                                |
| `modules/people/ui/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/scratchpad/bindings/Cargo.toml`          | 0           | Not run            | Not run                                |
| `modules/scratchpad/host/Cargo.toml`              | 0           | Not run            | Not run                                |
| `modules/scratchpad/src/Cargo.toml`               | 0           | Not run            | Not run                                |
| `modules/sports/bindings/Cargo.toml`              | 0           | Not run            | Not run                                |
| `modules/sports/host/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/sports/src/Cargo.toml`                   | 0           | Not run            | Not run                                |
| `modules/tasks/bindings/Cargo.toml`               | 0           | Not run            | Not run                                |
| `modules/tasks/src/Cargo.toml`                    | 0           | Not run            | Not run                                |
| `modules/tasks/tools/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/weather/bindings/Cargo.toml`             | 0           | Not run            | Not run                                |
| `modules/weather/host/Cargo.toml`                 | 0           | Not run            | Not run                                |
| `modules/weather/src/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/web-research/bindings/Cargo.toml`        | 0           | Not run            | Not run                                |
| `modules/web-research/host/Cargo.toml`            | 0           | Not run            | Not run                                |
| `modules/web-research/src/Cargo.toml`             | 0           | Not run            | Not run                                |
| `modules/wellness/bindings/Cargo.toml`            | 0           | Not run            | Not run                                |
| `modules/wellness/host/Cargo.toml`                | 0           | Not run            | Not run                                |
| `modules/wellness/src/Cargo.toml`                 | 0           | Not run            | Not run                                |

### Artifact prerequisites

These additional commands built the real artifacts consumed by the native package tests. Each used task-owned targets; guest, encoder, UI and host targets were separate. Component builders used a shared guest target and a separate encoder subfolder. Core guest builds used the owning script’s import-memory flags. UI builders used separate outputs for Calendar and Connectors.

| Native owner                              | Prerequisite command                                                                                                                                            | Exit |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `rust-spike/integrations/host/Cargo.toml` | `cargo +1.95.0 build --locked --offline --release --lib --features selftest --target wasm32-unknown-unknown --manifest-path rust-spike/integrations/Cargo.toml` | 0    |
| `modules/briefings/host/Cargo.toml`       | `bash modules/briefings/tools/build-component.sh $F83B_SCRATCH/artifacts/briefings.wasm`                                                                        | 0    |
| `modules/calendar/host/Cargo.toml`        | `bash modules/calendar/tools/build-ui.sh`                                                                                                                       | 0    |
| `modules/calendar/host/Cargo.toml`        | `cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/calendar/src/Cargo.toml`                        | 0    |

## Owning package and database gates

Each Connectors selector uses `CONNECTORS_SUITE=<selector> CONNECTORS_CONTROLS=all pnpm test:rust-connectors` in a fresh disposable server. Its totals include the package/native prerequisites rerun by the owning script, so rows overlap and must not be summed as unique tests. No real external account is required for these fixture selectors.

| Selection             | Command                               | Exit | Printed passed / failed / ignored       | Receipt suffix |
| --------------------- | ------------------------------------- | ---- | --------------------------------------- | -------------- |
| module-host           | `pnpm test:rust-module-host-database` | 0    | 7 / 0 / 0                               | `eONctc`       |
| platform              | `platform wrapper (below)`            | 0    | 17 / 0 / 1                              | `f2el4P`       |
| network               | `network wrapper (below)`             | 0    | 13 PASS markers; no numeric test totals | `qUZ7Fy`       |
| people                | `people wrapper (below)`              | 0    | 11 / 0 / 0                              | `ScnYSj`       |
| weather               | `pnpm test:rust-weather`              | 0    | 28 / 0 / 0                              | `FHcs1v`       |
| memory-index          | `pnpm test:rust-memory-index`         | 0    | 4 / 0 / 0                               | `baxLK1`       |
| backtrack             | `backtrack wrapper (below)`           | 0    | 61 / 0 / 17                             | `bS8aVT`       |
| connectors-package    | `pnpm test:rust-connectors`           | 0    | 200 / 0 / 0                             | `50fLwh`       |
| connectors-registry   | `pnpm test:rust-connectors`           | 0    | 196 / 0 / 0                             | `EsxARQ`       |
| connectors-mail_probe | `pnpm test:rust-connectors`           | 0    | 200 / 0 / 0                             | `13og09`       |
| connectors-db         | `pnpm test:rust-connectors`           | 0    | 204 / 0 / 9                             | `wdlFbH`       |

Wrapper definitions (all require `JARVIS_GATE_RUN=1`):

```sh
# Platform
bash rust-spike/platform/tools/gate.sh

# Network: build the real server; use the repository shell asset as its web fixture.
cargo +1.95.0 build --locked --offline --manifest-path rust-spike/shell/Cargo.toml --bin moss-server
export JS44_SERVER_BIN="$CARGO_TARGET_DIR/debug/moss-server"
export JS44_WEB="$F83B_SCRATCH/network-web-fixture"
export JS44_PROOF_DIR="$F83B_SCRATCH/network-proof"
mkdir -p "$JS44_WEB"
cp rust-spike/shell/assets/index.html "$JS44_WEB/index.html"
bash rust-spike/network/tools/gate.sh

# People: classic documented component.
export MOSS_HOST_TARGET_DIR="$CARGO_TARGET_DIR"
CARGO_TARGET_DIR="$F83B_SCRATCH/target-people-guest" \
  modules/people/tools/build-component.sh "$F83B_SCRATCH/people.wasm"
export JS50_PEOPLE_COMPONENT="$F83B_SCRATCH/people.wasm"
export JS177_PEOPLE_FUEL=200000000
unset JS50_PEOPLE_SUITE
bash rust-spike/module-host/tools/people-gate.sh

# Backtrack: host target and separate component target are task-owned.
export BACKTRACK_GUEST_TARGET_DIR="$F83B_SCRATCH/target-backtrack-guest"
bash modules/backtrack/tools/check.sh

# Weather: fresh host target, with explicitly separate guest target.
export CARGO_TARGET_DIR="$F83B_SCRATCH/target-weather"
export WEATHER_GUEST_TARGET_DIR="$CARGO_TARGET_DIR/guest"
pnpm test:rust-weather
```

## Failures and isolated reruns

- `28-clippy`, `modules/briefings/host/Cargo.toml`: exit **101**, totals not printed. Command: `cargo +1.95.0 clippy --locked --offline --manifest-path modules/briefings/host/Cargo.toml --workspace --all-targets -- -D warnings`.
- `28-clippy-isolated`, `modules/briefings/host/Cargo.toml`: exit **101**, totals not printed. Command: `cargo +1.95.0 clippy --locked --offline --manifest-path modules/briefings/host/Cargo.toml --test installed -- -D warnings`.
- `29-clippy`, `modules/briefings/src/Cargo.toml`: exit **101**, totals not printed. Command: `cargo +1.95.0 clippy --locked --offline --manifest-path modules/briefings/src/Cargo.toml --workspace --all-targets -- -D warnings`.
- `30-clippy`, `modules/calendar/host/Cargo.toml`: exit **101**, totals not printed. Command: `cargo +1.95.0 clippy --locked --offline --manifest-path modules/calendar/host/Cargo.toml --workspace --all-targets -- -D warnings`.

1. **Briefings host strict lint, exit 101:** `tests/installed.rs:534` has two unused `mut` bindings; `tests/support/clock.rs:56` has an unused `application` helper; `tests/installed.rs:286`, `:413`, `:460` and `:586` have needless borrows. The isolated `--test installed` strict lint also exited 101 with the same seven diagnostics on the same commit. Native tests passed 7, with 13 ignored.
2. **Briefings guest strict lint, exit 101:** unused `chrono_tz::Tz` in `schedule.rs:4`, `unnecessary_map_or` in `morning_order.rs:87`, `useless_asref` in `news.rs:54`, `sports.rs:60` and `weather.rs:82`, and `nonminimal_bool` in `signals.rs:248`. Native tests passed 188. The compiler reported six lib-test diagnostics and three lib diagnostics; these are source lint failures, not time-budget failures.
3. **Calendar host strict lint, exit 101:** `needless_borrow` in `tests/repeat_budget.rs:55` and `:80`, unused `addition_block` in `tests/day_plan_apply.rs:162`, unused `publish` in `tests/support/registry.rs:26`, and `useless_vec` in `tests/support/day_plan_oracle.rs:181`. Five concrete diagnostics across four files. Its native verdict is in the table.

No native test failed, so no isolated native rerun or load-only time-budget failure occurred. Each failed Clippy process completed and its diagnostics were retained; none was repaired in this verification task. The initial Module Host failure was missing local dependencies, not a test failure: installing the existing lockfile allowed the unchanged-source gate to pass.

## Not proven / not done

- **Not done in this half:** every strict/native table cell marked Not run, starting with Calendar guest/UI and continuing through the remaining modules. Owning gate native prerequisites do not replace those workspaces’ strict all-target commands.
- **Not done Connectors selectors:** `google_sync`, `google`, `imap`, `refresh`, `outlook`, `writes`, `sync_speed`. The four completed selector rows above are the only Connectors selection verdicts from this work.
- The remaining broad static, unit and integration gates belong to F83a; this report does not establish their result. Other F79 package gates outside this half are not newly established here.
- Ignored tests in any row are unproven, including Backtrack’s 17 installed cases and the installed/database-only tests excluded by ordinary native test invocations. Running native Cargo inside a disposable gate does not automatically enable ignored tests.
- Real accounts, live external providers, macOS, Windows runtime, VMs, physical devices, installed application journeys, browser interactions and an actual OS firewall prompt were skipped. The network scripted server gate is API/shell-fixture evidence only.
- People’s generated WASI component was not exercised; the documented classic component was used. No production move, deployment, complete all-green qualification, ledger update or runbook update is claimed.

The stop marker prevented later commands from launching. Already queued Calendar host commands and the Connectors `db` selection were allowed to finish. Shared-box compile admission waits and the confirmed source lint failures consumed the session; this follows the brief’s explicit partial-report/ready exception, rather than relaying the unfinished inventory.

## Final validation and cleanup

- All source-affecting runs finished before this report was added. HEAD stayed at the pinned commit and `git status --short` was empty before and after those runs; this commit adds only this report.
- All successful owning-gate receipts recorded the same source commit, `### DIRTY clean` and fingerprint `sha256:1df5e757aa9b3b6cfc5675d56694c9eea3fcfc6a35eca98bc22bf8a4d0f485d6`. Every finished gate, including the failed setup attempt, recorded removal of its disposable server. No task gate remains running.
- The native sweep was resumed at command boundaries in three disposable gate invocations. Their wrapper exits were 0; individual failed child Clippy exits remain 101 in the table. No completed child receipt was rerun as a new green result.
- The generated network proof folder was removed after the network gate stopped its server and released its port. No VM or browser was started. All task-owned Cargo target folders were deleted after the final commands finished.
- `pnpm exec prettier --check docs/superpowers/reports/2026-12-13-phase8-final-gates-f83b.md` and `git diff --check` passed for this report. The rehearsal’s 78-test result above is the required project check; expensive source gates were not rerun for a documentation-only commit.
- The named task proof artifact contains real command receipts and compiler/test output from this run, with a Not proven list. It is kept outside the commit. Independent read-only review is recorded on the report commit before ready.
