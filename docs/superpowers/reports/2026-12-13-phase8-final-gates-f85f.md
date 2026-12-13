# F85f: final Rust workspace gate receipts

JS-649, 2026-12-13. Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**.

**Completed: 26/26 format checks passed; 13 strict Clippy commands passed and 13 failed; 22 native commands passed and 4 failed. Native totals: 527 passed / 3 failed / 48 ignored. The required rehearsal passed 78 tests.** All 78 assigned workspace commands ran to completion. The full-gates row remains open. No source, tests, lint budgets, ledger or runbook was changed.

## Inputs and execution boundaries

- The task branch started at a newer commit. Execution used a fresh `git archive` of the pinned commit in the assigned scratch folder, with isolated Git metadata referencing the existing immutable objects. The task branch and its source were not changed; only this report is committed.
- `$F85F_SCRATCH` denotes the task-assigned scratch folder; `$F85F_SOURCE=$F85F_SCRATCH/source` is the tested snapshot. Targets, logs, artifacts and launchers are task-owned. No artifact or target from another source snapshot was reused.
- `pnpm install --frozen-lockfile --offline` exited **0** in the snapshot. It installed only lockfile-declared dependencies.
- The sweep uses the `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate $F85F_SCRATCH/sweep.sh`, observed with `scripts/run-gate.sh wait --follow --log <receipt>`. Receipt suffix **`RXvDDG`** records the pinned commit, `### DIRTY clean`, fingerprint `sha256:05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`. The invocation owns a disposable Postgres server. No production or live development database was used.
- Cargo uses the full Rust **1.95.0** toolchain with `RUSTUP_HOME="$HOME/.rustup"`. A renamed admission wrapper serializes this task's Cargo commands and checks at most two other exact Cargo processes and at least 12 GiB available before each compile, using the coordinator exception. All Cargo commands run at nice 10; compile commands use four jobs. No second task-owned heavy compile overlaps. The separate build-only Rust home was inspected but also lacks `wasm32-wasip2`; no toolchain target was installed.
- All format checks and the rehearsal run first, then smaller native workspaces, tool workspaces and hosts with freshly built real components. The general host target is separate from the native guest/UI target; the downstream People host JSON probe also used `target-native` (and failed compilation before tests). Wasm guest, Notes guest and component encoder targets are separate from native host targets.
- The sweep continues after child failures. Its aggregate exit means queue completion, not all gates green. Each command's exit below determines its own result. Initial native totals exclude isolated reruns, which are reported separately. Native totals sum printed Rust test-binary and doctest summaries; ignored cases are not passes. Harnesses without numeric summaries are not invented as extra tests.

The aggregate gate finished with `### FINAL rc=0` (queue completion), confirmed removal of its disposable container, and the pinned snapshot was still clean afterwards. All task-owned Cargo target folders were deleted after the sweep. The nonzero child receipts remain failures.

## Workspace commands

```sh
cargo +1.95.0 fmt --manifest-path <manifest> --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path <manifest> --workspace -j 4 -- --test-threads=1
```

People UI adds `--features ssr` to Clippy and native tests. Format uses `CARGO_TARGET_DIR=$F85F_SCRATCH/target-host`; native and Clippy use `target-native` except `modules/notes/tools`, `modules/tasks/tools` and paths containing `/host/`, which use `target-host` (the downstream `people/tools/host-json` probe uses `target-native`). All targets are under `$F85F_SCRATCH`. No Backtrack manifest occurs in this shard's explicit 26-workspace list; its owning `check.sh` belongs outside this assignment.

For row NN (zero based), raw receipts are `logs/NN-fmt.log`, `logs/NN-clippy.log`, and `logs/NN-native.log`. Format and Clippy execute no tests, so no test totals apply to those cells.

| Manifest                                          | Format exit | Strict Clippy exit | Native exit; passed / failed / ignored |
| ------------------------------------------------- | ----------- | ------------------ | -------------------------------------- |
| `modules/news/reader/Cargo.toml`                  | 0           | 101                | 0; 9 / 0 / 0                           |
| `modules/news/reader/tools/wasm-check/Cargo.toml` | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/news/src/Cargo.toml`                     | 0           | 101                | 0; 84 / 0 / 0                          |
| `modules/notes/src/Cargo.toml`                    | 0           | 0                  | 0; 17 / 0 / 0                          |
| `modules/notes/tools/Cargo.toml`                  | 0           | 101                | 101; 2 / 2 / 3                         |
| `modules/people/src/Cargo.toml`                   | 0           | 0                  | 0; 35 / 0 / 0                          |
| `modules/people/tools/host-json/Cargo.toml`       | 0           | 101                | 101; 0 / 0 / 0                         |
| `modules/people/ui/Cargo.toml`                    | 0           | 0                  | 101; 1 / 1 / 0                         |
| `modules/scratchpad/bindings/Cargo.toml`          | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/scratchpad/host/Cargo.toml`              | 0           | 101                | 0; 7 / 0 / 8                           |
| `modules/scratchpad/src/Cargo.toml`               | 0           | 101                | 0; 17 / 0 / 0                          |
| `modules/sports/bindings/Cargo.toml`              | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/sports/host/Cargo.toml`                  | 0           | 101                | 101; 0 / 0 / 0                         |
| `modules/sports/src/Cargo.toml`                   | 0           | 101                | 0; 148 / 0 / 0                         |
| `modules/tasks/bindings/Cargo.toml`               | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/tasks/src/Cargo.toml`                    | 0           | 101                | 0; 51 / 0 / 0                          |
| `modules/tasks/tools/Cargo.toml`                  | 0           | 0                  | 0; 12 / 0 / 28                         |
| `modules/weather/bindings/Cargo.toml`             | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/weather/host/Cargo.toml`                 | 0           | 0                  | 0; 6 / 0 / 0                           |
| `modules/weather/src/Cargo.toml`                  | 0           | 101                | 0; 22 / 0 / 0                          |
| `modules/web-research/bindings/Cargo.toml`        | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/web-research/host/Cargo.toml`            | 0           | 0                  | 0; 15 / 0 / 0                          |
| `modules/web-research/src/Cargo.toml`             | 0           | 101                | 0; 33 / 0 / 0                          |
| `modules/wellness/bindings/Cargo.toml`            | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/wellness/host/Cargo.toml`                | 0           | 101                | 0; 7 / 0 / 9                           |
| `modules/wellness/src/Cargo.toml`                 | 0           | 101                | 0; 61 / 0 / 0                          |

## Artifact prerequisites

Component prerequisite attempts for the native commands above: six succeeded; both Notes attempts failed before producing an artifact. The Cargo wrapper supplies nice 10 and four jobs to Cargo children of builder scripts.

| Receipt                    | Command                                                                                        | Exit | Test totals            |
| -------------------------- | ---------------------------------------------------------------------------------------------- | ---- | ---------------------- |
| `04-component-notes`       | `bash modules/notes/tools/build-component.sh $F85F_SCRATCH/artifacts/notes.wasm`               | 101  | No numeric test totals |
| `04-component-notes-tools` | `bash modules/notes/tools/build-component.sh $F85F_SCRATCH/artifacts/notes-tools.wasm`         | 101  | No numeric test totals |
| `16-component`             | `bash modules/tasks/tools/build-component.sh $F85F_SCRATCH/artifacts/tasks.wasm`               | 0    | No numeric test totals |
| `09-component`             | `bash modules/scratchpad/tools/build-component.sh $F85F_SCRATCH/artifacts/scratchpad.wasm`     | 0    | No numeric test totals |
| `12-component`             | `bash modules/sports/tools/build-component.sh $F85F_SCRATCH/artifacts/sports.wasm`             | 0    | No numeric test totals |
| `18-component`             | `bash modules/weather/tools/build-component.sh $F85F_SCRATCH/artifacts/weather.wasm`           | 0    | No numeric test totals |
| `21-component`             | `bash modules/web-research/tools/build-component.sh $F85F_SCRATCH/artifacts/web-research.wasm` | 0    | No numeric test totals |
| `24-component`             | `bash modules/wellness/tools/build-component.sh $F85F_SCRATCH/artifacts/wellness.wasm`         | 0    | No numeric test totals |

Component builders for Scratchpad, Sports, Tasks, Weather, Web Research and Wellness use `target-guest`, with the owning `<MODULE>_GUEST_TARGET_DIR` set explicitly and encoders under its `component-encoder` subfolder. Each host receives `<MODULE>_COMPONENT_WASM=$F85F_SCRATCH/artifacts/<module>.wasm`; Tasks tools receive `TASKS_COMPONENT=$F85F_SCRATCH/artifacts/tasks.wasm`. Notes builds use `target-notes-guest`, `NOTES_TOOL_CHECKPOINT=0` and `1`, and `MOSS_HOST_TARGET_DIR=$F85F_SCRATCH/target-host`; Notes tools receive `NOTES_COMPONENT` and `NOTES_TOOL_COMPONENT` pointing to the expected output paths; neither Notes artifact exists because both prerequisite builds failed.

## Failures and isolated reruns

Nonzero Clippy exits are source diagnostics from the pinned snapshot, including the People host JSON and Sports host compiler errors. No lint or assertion was loosened or repaired. A failed all-target command can stop before later targets are linted; these are the diagnostics emitted in this run.

- `00-clippy`, exit **101**: this `if` can be collapsed into the outer `match` (`src/feed.rs:140:17`); this `if` can be collapsed into the outer `match` (`src/feed.rs:304:17`); very complex type used. Consider factoring parts into `type` definitions (`src/reddit.rs:116:27`); stripping a prefix manually (`src/sanitize.rs:95:20`).

- `02-clippy`, exit **101**: this function has too many arguments (8/7) (`compile.rs:103:1`); large size difference between variants (`resolve.rs:27:1`).

- `06-clippy`, exit **101**: unresolved import `sha2` (`../../../../rust-spike/module-host/tests/common/fake_embedding_model.rs:7:5`); unresolved import `sha2` (`../../../../rust-spike/module-host/tests/common/fake_speech_server.rs:7:5`).

- `06-native`, exit **101**: unresolved import `sha2` (`../../../../rust-spike/module-host/tests/common/fake_embedding_model.rs:7:5`); unresolved import `sha2` (`../../../../rust-spike/module-host/tests/common/fake_speech_server.rs:7:5`).

- `07-native`, exit **101**: `first_render_exposes_accessible_loading_and_disabled_note_writes` panics in `reactive_graph-0.2.16/src/effect/effect.rs:177`: tried to spawn a Future with `Executor::spawn_local()` before a global executor was initialized. This also reproduces alone on the pinned commit; test failed, to rerun pass `--test settings`.

- `07-isolated-first_render_exposes_accessible_loading_and_disabled_note_writes`, exit **101**: `first_render_exposes_accessible_loading_and_disabled_note_writes` panics in `reactive_graph-0.2.16/src/effect/effect.rs:177`: tried to spawn a Future with `Executor::spawn_local()` before a global executor was initialized. This also reproduces alone on the pinned commit; test failed, to rerun pass `--test settings`.

- `10-clippy`, exit **101**: the borrowed expression implements the required traits (`../tests/privacy.rs:15:24`).

- `13-clippy`, exit **101**: unused import: `crate::sources` (`source_tools.rs:8:5`); unused import: `follow_tools` (`tools.rs:5:23`); consider using `sort_by_key` (`espn_schedule.rs:195:5`); the following explicit lifetimes could be elided: 'a (`followed.rs:401:18`); the following explicit lifetimes could be elided: 'a (`recipe.rs:64:9`); very complex type used. Consider factoring parts into `type` definitions (`results.rs:35:6`); this call to `clone` can be replaced with `std::slice::from_ref` (`source_discovery.rs:280:65`); this call to `clone` can be replaced with `std::slice::from_ref` (`source_discovery.rs:305:60`); type parameter `H` goes unused in function definition (`source_routes.rs:52:21`).

- `15-clippy`, exit **101**: very complex type used. Consider factoring parts into `type` definitions (`approval.rs:545:15`); this pattern reimplements `Option::unwrap_or` (`search_interpret.rs:197:22`).

- `19-clippy`, exit **101**: redundant closure (`hourly.rs:217:36`).

- `22-clippy`, exit **101**: this returns a `Result<_, ()>` (`brave.rs:39:1`).

- `25-clippy`, exit **101**: redundant closure (`export.rs:343:42`); very complex type used. Consider factoring parts into `type` definitions (`insights.rs:145:39`); this `map_or` can be simplified (`medication_input.rs:208:53`); field assignment outside of initializer for an instance created with Default::default() (`medication_input.rs:235:5`); this `if` statement can be collapsed (`medication_input.rs:373:5`); this `map_or` can be simplified (`medication_input.rs:374:12`); this `map_or` can be simplified (`schedule.rs:137:5`); this `map_or` can be simplified (`schedule.rs:137:50`); this `map_or` can be simplified (`taxonomy.rs:57:5`).

- `04-component-notes`, exit **101**: can't find crate for `core`.

- `04-component-notes-tools`, exit **101**: can't find crate for `core`.

- `04-clippy`, exit **101**: field `artifact` is never read (`tests/support/mod.rs:18:9`); associated function `create` is never used (`tests/support/mod.rs:21:12`); called `unwrap` on `text` after checking its variant with `is_some` (`tests/ingest/tool_routing.rs:553:56`); you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let` (`tests/ingest/tool_routing.rs:339:13`); using `contains()` instead of `iter().any()` is more efficient (`tests/server/installed.rs:601:13`); returning the result of a `let` binding from a block (`tests/ingest.rs:282:9`).

- `04-native`, exit **101**: Notes tests `actual_guest_runs_without_wasi_and_archive_is_reproducible` and `guest_excludes_machine_build_paths` cannot read the required Notes component (`tests/component.rs:29` and `:203`): `NotFound`, after both component builders failed E0463 because `wasm32-wasip2` is unavailable. Each failed test also fails alone for the same missing artifact; remaining native binaries were not reached; test failed, to rerun pass `--test component`.

- `04-isolated-actual_guest_runs_without_wasi_and_archive_is_reproducible`, exit **101**: Notes tests `actual_guest_runs_without_wasi_and_archive_is_reproducible` and `guest_excludes_machine_build_paths` cannot read the required Notes component (`tests/component.rs:29` and `:203`): `NotFound`, after both component builders failed E0463 because `wasm32-wasip2` is unavailable. Each failed test also fails alone for the same missing artifact; remaining native binaries were not reached; test failed, to rerun pass `--test component`.

- `04-isolated-guest_excludes_machine_build_paths`, exit **101**: Notes tests `actual_guest_runs_without_wasi_and_archive_is_reproducible` and `guest_excludes_machine_build_paths` cannot read the required Notes component (`tests/component.rs:29` and `:203`): `NotFound`, after both component builders failed E0463 because `wasm32-wasip2` is unavailable. Each failed test also fails alone for the same missing artifact; remaining native binaries were not reached; test failed, to rerun pass `--test component`.

- `09-clippy`, exit **101**: this `if` can be collapsed into the outer `match` (`tests/support/replay.rs:12:13`).

- `12-clippy`, exit **101**: too many leading `super` keywords (`tests/chat.rs:2:5`); cannot find macro `json` in this scope (`tests/chat.rs:13:65`); cannot find macro `json` in this scope (`tests/chat.rs:23:22`); cannot find macro `json` in this scope (`tests/chat.rs:29:9`); cannot find macro `json` in this scope (`tests/chat.rs:65:22`); cannot find type `World` in this scope (`tests/chat.rs:7:13`); cannot find type `World` in this scope (`tests/chat.rs:62:13`).

- `12-native`, exit **101**: too many leading `super` keywords (`tests/chat.rs:2:5`); cannot find macro `json` in this scope (`tests/chat.rs:13:65`); cannot find macro `json` in this scope (`tests/chat.rs:23:22`); cannot find macro `json` in this scope (`tests/chat.rs:29:9`); cannot find macro `json` in this scope (`tests/chat.rs:65:22`); cannot find type `World` in this scope (`tests/chat.rs:7:13`); cannot find type `World` in this scope (`tests/chat.rs:62:13`).

- `24-clippy`, exit **101**: this call to `clone` can be replaced with `std::slice::from_ref` (`tests/installed.rs:369:48`); this call to `clone` can be replaced with `std::slice::from_ref` (`tests/support/insights_tools.rs:57:29`).

People host JSON parity and Sports host native compilation failed before tests; neither has an individual failed test to rerun. People UI failed with the same executor panic both in the workspace run and alone; it is not a time-budget failure. No test or lint was changed.

- Isolated rerun `07-isolated-first_render_exposes_accessible_loading_and_disabled_note_writes`: `cargo +1.95.0 test --locked --offline --manifest-path modules/people/ui/Cargo.toml --workspace --features ssr -j 4 --test settings -- first_render_exposes_accessible_loading_and_disabled_note_writes --exact --test-threads=1`, exit 101; totals [0, 1, 0].

- Isolated rerun `04-isolated-actual_guest_runs_without_wasi_and_archive_is_reproducible`: `cargo +1.95.0 test --locked --offline --manifest-path modules/notes/tools/Cargo.toml --workspace -j 4 --test component -- actual_guest_runs_without_wasi_and_archive_is_reproducible --exact --test-threads=1`, exit 101; totals [0, 1, 0].

- Isolated rerun `04-isolated-guest_excludes_machine_build_paths`: `cargo +1.95.0 test --locked --offline --manifest-path modules/notes/tools/Cargo.toml --workspace -j 4 --test component -- guest_excludes_machine_build_paths --exact --test-threads=1`, exit 101; totals [0, 1, 0].

## Required rehearsal

`pnpm test:rust-phase8-rehearsal-unit` exited **0**: **78 tests passed**, 0 failures. Receipt: `logs/rehearsal.log`.

## Skipped and Not run

- Ignored Rust tests remain ignored by the requested ordinary native commands. Database/live-server, provider/account and device scenarios that require their owning gates are not inferred from native totals. The ignored count is reported per workspace.
- Real accounts/providers, Mac, VMs, devices, installed browser journeys and other shards are outside these 26 workspace commands and were not run. No VM, browser or development server was started.
- Backtrack owning `modules/backtrack/tools/check.sh` is outside the explicit shard list and was not run.
- Assigned commands Not run: none.
- Later binaries and doctests in any failed native Cargo command are Not run after its first failing binary. Isolated reruns cover only the named failed tests. People host JSON parity and Sports host never reached test execution because compilation failed.
- Full static/live-database inventory outside this shard and all ignored tests remain unproven here. Strict Clippy failures above prevent this shard from being all green.
