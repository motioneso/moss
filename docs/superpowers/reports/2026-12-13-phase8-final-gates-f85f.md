# F85f: final Rust workspace gate receipts

JS-649, 2026-12-13. Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**.

**In progress: 26/26 format checks passed; 3 strict Clippy commands passed and 2 failed; 5 native commands passed and 0 failed. Native totals: 145 passed / 0 failed / 0 ignored. The required rehearsal passed 78 tests.** Pending commands below are Not run so far. The full-gates row remains open. No source, tests, lint budgets, ledger or runbook was changed.

## Inputs and execution boundaries

- The task branch started at a newer commit. Execution used a fresh `git archive` of the pinned commit in the assigned scratch folder, with isolated Git metadata referencing the existing immutable objects. The task branch and its source were not changed; only this report is committed.
- `$F85F_SCRATCH` denotes the task-assigned scratch folder; `$F85F_SOURCE=$F85F_SCRATCH/source` is the tested snapshot. Targets, logs, artifacts and launchers are task-owned. No artifact or target from another source snapshot was reused.
- `pnpm install --frozen-lockfile --offline` exited **0** in the snapshot. It installed only lockfile-declared dependencies.
- The sweep uses the `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate $F85F_SCRATCH/sweep.sh`, observed with `scripts/run-gate.sh wait --follow --log <receipt>`. Receipt suffix **`RXvDDG`** records the pinned commit, `### DIRTY clean`, fingerprint `sha256:05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`. The invocation owns a disposable Postgres server. No production or live development database was used.
- Cargo uses the full Rust **1.95.0** toolchain with `RUSTUP_HOME="$HOME/.rustup"`. A renamed admission wrapper serializes this task's Cargo commands and checks at most two other exact Cargo processes and at least 12 GiB available before each compile, using the coordinator exception. All Cargo commands run at nice 10; compile commands use four jobs. No second task-owned heavy compile overlaps.
- All format checks and the rehearsal run first, then smaller native workspaces, tool workspaces and hosts with freshly built real components. Host and native guest/UI targets are separate. Wasm guest, Notes guest and component encoder targets are separate from native host targets.
- The sweep continues after child failures. Its aggregate exit means queue completion, not all gates green. Each command's exit below determines its own result. Native totals sum printed Rust test-binary and doctest summaries; ignored cases are not passes. Harnesses without numeric summaries are not invented as extra tests.

## Workspace commands

```sh
cargo +1.95.0 fmt --manifest-path <manifest> --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path <manifest> --workspace -j 4 -- --test-threads=1
```

People UI adds `--features ssr` to Clippy and native tests. Format uses `CARGO_TARGET_DIR=$F85F_SCRATCH/target-host`; native and Clippy use `target-native` except `modules/notes/tools`, `modules/tasks/tools` and host crates, which use `target-host`. All targets are under `$F85F_SCRATCH`. No Backtrack manifest occurs in this shard's explicit 26-workspace list; its owning `check.sh` belongs outside this assignment.

For row NN (zero based), raw receipts are `logs/NN-fmt.log`, `logs/NN-clippy.log`, and `logs/NN-native.log`. Format and Clippy execute no tests, so no test totals apply to those cells.

| Manifest                                          | Format exit | Strict Clippy exit | Native exit; passed / failed / ignored |
| ------------------------------------------------- | ----------- | ------------------ | -------------------------------------- |
| `modules/news/reader/Cargo.toml`                  | 0           | 101                | 0; 9 / 0 / 0                           |
| `modules/news/reader/tools/wasm-check/Cargo.toml` | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/news/src/Cargo.toml`                     | 0           | 101                | 0; 84 / 0 / 0                          |
| `modules/notes/src/Cargo.toml`                    | 0           | 0                  | 0; 17 / 0 / 0                          |
| `modules/notes/tools/Cargo.toml`                  | 0           | Not run            | Not run                                |
| `modules/people/src/Cargo.toml`                   | 0           | 0                  | 0; 35 / 0 / 0                          |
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

## Artifact prerequisites

Fresh artifacts consumed by the native commands above. The Cargo wrapper supplies nice 10 and four jobs to Cargo children of builder scripts.

| Receipt | Command | Exit | Test totals |
| ------- | ------- | ---- | ----------- |

Component builders for Scratchpad, Sports, Tasks, Weather, Web Research and Wellness use `target-guest`, with the owning `<MODULE>_GUEST_TARGET_DIR` set explicitly and encoders under its `component-encoder` subfolder. Each host receives `<MODULE>_COMPONENT_WASM=$F85F_SCRATCH/artifacts/<module>.wasm`; Tasks tools receive `TASKS_COMPONENT=$F85F_SCRATCH/artifacts/tasks.wasm`. Notes builds use `target-notes-guest`, `NOTES_TOOL_CHECKPOINT=0` and `1`, and `MOSS_HOST_TARGET_DIR=$F85F_SCRATCH/target-host`; Notes tools receive `NOTES_COMPONENT` and `NOTES_TOOL_COMPONENT` pointing to the two real components.

## Failures and isolated reruns

Strict Clippy failures are source diagnostics from the pinned snapshot. No lint or assertion was loosened or repaired. A failed all-target command can stop before later targets are linted; these are the diagnostics emitted in this run.

- `00-clippy`, exit **101**: this `if` can be collapsed into the outer `match` (`src/feed.rs:140:17`); this `if` can be collapsed into the outer `match` (`src/feed.rs:304:17`); very complex type used. Consider factoring parts into `type` definitions (`src/reddit.rs:116:27`); stripping a prefix manually (`src/sanitize.rs:95:20`).

- `02-clippy`, exit **101**: this function has too many arguments (8/7) (`compile.rs:103:1`); large size difference between variants (`resolve.rs:27:1`).

No native test failure has occurred; no isolated test rerun was required. Clippy diagnostics are not time-budget test failures.

## Required rehearsal

`pnpm test:rust-phase8-rehearsal-unit` exited **0**: **78 tests passed**, 0 failures. Receipt: `logs/rehearsal.log`.

## Skipped and Not run

- Ignored Rust tests remain ignored by the requested ordinary native commands. Database/live-server, provider/account and device scenarios that require their owning gates are not inferred from native totals. The ignored count is reported per workspace.
- Real accounts/providers, Mac, VMs, devices, installed browser journeys and other shards are outside these 26 workspace commands and were not run. No VM, browser or development server was started.
- Backtrack owning `modules/backtrack/tools/check.sh` is outside the explicit shard list and was not run.
- Assigned commands Not run:
  - `modules/notes/tools/Cargo.toml: clippy, native`
  - `modules/people/tools/host-json/Cargo.toml: clippy, native`
  - `modules/people/ui/Cargo.toml: clippy, native`
  - `modules/scratchpad/bindings/Cargo.toml: clippy, native`
  - `modules/scratchpad/host/Cargo.toml: clippy, native`
  - `modules/scratchpad/src/Cargo.toml: clippy, native`
  - `modules/sports/bindings/Cargo.toml: clippy, native`
  - `modules/sports/host/Cargo.toml: clippy, native`
  - `modules/sports/src/Cargo.toml: clippy, native`
  - `modules/tasks/bindings/Cargo.toml: clippy, native`
  - `modules/tasks/src/Cargo.toml: clippy, native`
  - `modules/tasks/tools/Cargo.toml: clippy, native`
  - `modules/weather/bindings/Cargo.toml: clippy, native`
  - `modules/weather/host/Cargo.toml: clippy, native`
  - `modules/weather/src/Cargo.toml: clippy, native`
  - `modules/web-research/bindings/Cargo.toml: clippy, native`
  - `modules/web-research/host/Cargo.toml: clippy, native`
  - `modules/web-research/src/Cargo.toml: clippy, native`
  - `modules/wellness/bindings/Cargo.toml: clippy, native`
  - `modules/wellness/host/Cargo.toml: clippy, native`
  - `modules/wellness/src/Cargo.toml: clippy, native`
- Full static/live-database inventory outside this shard and all ignored tests remain unproven here. Strict Clippy failures above prevent this shard from being all green.
