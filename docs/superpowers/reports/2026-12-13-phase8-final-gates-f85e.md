# F85e: final Rust workspace gate receipts

JS-648, 2026-12-13. Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**.

**All 27 format checks passed; 12 strict Clippy commands passed and 15 failed; 27 native commands passed and 0 failed. Native totals: 1067 passed / 0 failed / 228 ignored. The required rehearsal passed 78 tests.** All 81 assigned workspace commands ran to completion on the pinned commit. The full-gates row remains open. No source, test, lint budget, ledger or runbook was changed.

## Boundaries and setup

- The task branch started at a newer commit. Execution used a fresh `git archive` of the required commit inside the assigned scratch folder, with isolated local Git metadata referencing the existing immutable objects. The task branch and source were not changed. The final commit adds only this report.
- `$F85E_SCRATCH` denotes the assigned scratch folder; `$F85E_SOURCE=$F85E_SCRATCH/source` is the tested snapshot. Targets, prerequisites, logs and launchers stayed under the scratch folder. No older target or artifact was reused.
- `pnpm install --frozen-lockfile --offline` exited 0 in the snapshot. Only lockfile-declared dependencies were installed.
- The whole sweep ran through the `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate $F85E_SCRATCH/sweep.sh`, observed by `scripts/run-gate.sh wait --follow --log <receipt>`. The disposable server was owned by this invocation. No production or live development database was used.
- Receipt suffix `x2ahuK` records the exact source commit, `### DIRTY clean`, fingerprint `sha256:05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`, Node v22.22.2, pnpm 10.6.2 and PostgreSQL 17.12.
- Cargo used the full 1.95.0 toolchain with `RUSTUP_HOME="$HOME/.rustup"`. A renamed admission wrapper enforced at most two other exact Cargo processes and at least 12 GiB available before each compile, using the brief’s coordinator exception. All Cargo invocations ran at nice 10; compile commands used four build jobs. Exactly one task-owned Cargo invocation ran at a time.
- Format checks and the required rehearsal ran first, followed by the smaller non-host workspaces and then hosts with freshly built prerequisites. Host, native guest/UI, Wasm component, core guest, UI and bindgen targets were separate; component encoders used their own subfolder.
- The runner continued after failures. Its aggregate exit means queue completion; each Cargo child exit below determines its own result. Native totals are passed / failed / ignored, summed over printed binaries and doctests; ignored cases are unproven.

## Workspace commands

```sh
cargo +1.95.0 fmt --manifest-path <manifest> --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path <manifest> --workspace -j 4 -- --test-threads=1
```

Format and host commands export `CARGO_TARGET_DIR=$F85E_SCRATCH/target-host`; other native and Clippy checks use `CARGO_TARGET_DIR=$F85E_SCRATCH/target-native`. Module UI Clippy and native commands add `--features ssr`. No Backtrack manifest appears in this shard’s explicit 27-workspace list; its owning check is outside this assignment.

| Manifest                                  | Format exit | Strict Clippy exit | Native exit; passed / failed / ignored |
| ----------------------------------------- | ----------- | ------------------ | -------------------------------------- |
| `modules/calendar/src/Cargo.toml`         | 0           | 101                | 0; 99 / 0 / 0                          |
| `modules/calendar/ui/Cargo.toml`          | 0           | 0                  | 0; 26 / 0 / 0                          |
| `modules/commitments/bindings/Cargo.toml` | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/commitments/host/Cargo.toml`     | 0           | 101                | 0; 7 / 0 / 4                           |
| `modules/commitments/src/Cargo.toml`      | 0           | 0                  | 0; 30 / 0 / 0                          |
| `modules/connectors/host/Cargo.toml`      | 0           | 101                | 0; 35 / 0 / 53                         |
| `modules/connectors/src/Cargo.toml`       | 0           | 101                | 0; 187 / 0 / 0                         |
| `modules/connectors/ui/Cargo.toml`        | 0           | 0                  | 0; 8 / 0 / 0                           |
| `modules/email/host/Cargo.toml`           | 0           | 101                | 0; 8 / 0 / 22                          |
| `modules/email/src/Cargo.toml`            | 0           | 101                | 0; 50 / 0 / 0                          |
| `modules/email/ui/Cargo.toml`             | 0           | 101                | 0; 3 / 0 / 0                           |
| `modules/finance/bindings/Cargo.toml`     | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/finance/host/Cargo.toml`         | 0           | 0                  | 0; 8 / 0 / 13                          |
| `modules/finance/src/Cargo.toml`          | 0           | 101                | 0; 208 / 0 / 0                         |
| `modules/goals/bindings/Cargo.toml`       | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/goals/host/Cargo.toml`           | 0           | 101                | 0; 6 / 0 / 4                           |
| `modules/goals/src/Cargo.toml`            | 0           | 101                | 0; 17 / 0 / 0                          |
| `modules/meals/bindings/Cargo.toml`       | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/meals/host/Cargo.toml`           | 0           | 101                | 0; 7 / 0 / 13                          |
| `modules/meals/src/Cargo.toml`            | 0           | 101                | 0; 114 / 0 / 0                         |
| `modules/meetings/bindings/Cargo.toml`    | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/meetings/host/Cargo.toml`        | 0           | 101                | 0; 7 / 0 / 53                          |
| `modules/meetings/src/Cargo.toml`         | 0           | 0                  | 0; 175 / 0 / 0                         |
| `modules/memory/host/Cargo.toml`          | 0           | 101                | 0; 7 / 0 / 53                          |
| `modules/memory/src/Cargo.toml`           | 0           | 101                | 0; 57 / 0 / 0                          |
| `modules/news/bindings/Cargo.toml`        | 0           | 0                  | 0; 0 / 0 / 0                           |
| `modules/news/host/Cargo.toml`            | 0           | 0                  | 0; 8 / 0 / 13                          |

## Artifact prerequisites

These are freshly built artifacts consumed by host native tests, not substitutes for the workspace checks above. The admission wrapper supplies nice 10 and `-j 4` to every Cargo child.

| Receipt        | Command                                                                                                                                    | Exit | Printed totals         |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ---- | ---------------------- |
| `03-component` | `bash modules/commitments/tools/build-component.sh $F85E_SCRATCH/artifacts/commitments.wasm`                                               | 0    | No numeric test totals |
| `05-ui`        | `bash modules/connectors/tools/build-ui.sh`                                                                                                | 0    | No numeric test totals |
| `05-core`      | `cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/connectors/src/Cargo.toml` | 0    | No numeric test totals |
| `08-ui`        | `bash modules/email/tools/build-ui.sh`                                                                                                     | 0    | No numeric test totals |
| `08-core`      | `cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/email/src/Cargo.toml`      | 0    | No numeric test totals |
| `12-component` | `bash modules/finance/tools/build-component.sh $F85E_SCRATCH/artifacts/finance.wasm`                                                       | 0    | No numeric test totals |
| `15-component` | `bash modules/goals/tools/build-component.sh $F85E_SCRATCH/artifacts/goals.wasm`                                                           | 0    | No numeric test totals |
| `18-component` | `bash modules/meals/tools/build-component.sh $F85E_SCRATCH/artifacts/meals.wasm`                                                           | 0    | No numeric test totals |
| `21-component` | `bash modules/meetings/tools/build-component.sh $F85E_SCRATCH/artifacts/meetings.wasm`                                                     | 0    | No numeric test totals |
| `23-core`      | `cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/memory/src/Cargo.toml`     | 0    | No numeric test totals |
| `26-component` | `bash modules/news/tools/build-component.sh $F85E_SCRATCH/artifacts/news.wasm`                                                             | 0    | No numeric test totals |

Component builders use `CARGO_TARGET_DIR=$F85E_SCRATCH/target-guest`; each output is exported as `<MODULE>_COMPONENT_WASM`. Connectors, Email and Memory core builds use `CARGO_TARGET_DIR=$F85E_SCRATCH/target-core` and the owning check’s `RUSTFLAGS="-C link-arg=--import-memory -C link-arg=--initial-memory=2097152 -C link-arg=--max-memory=67108864"`; `<MODULE>_CORE_WASM` points to the resulting `wasm32-unknown-unknown/release/moss_<module>.wasm`. Connectors and Email UI builders use distinct output folders under `artifacts/`, with `target-ui` and `target-bindgen` targets and `<MODULE>_UI_DIR` exported to the native command.

## Failures and isolated reruns

All nonzero strict-Clippy exits below are source diagnostics from the pinned snapshot, not timing failures. Locations are relative to the diagnosed crate unless noted. No lint was loosened or repaired. Failed all-target invocations can stop before later targets are linted. These lists contain the diagnostics emitted in this run; additional findings may surface after they are fixed.

- `modules/calendar/src/Cargo.toml`, `00-clippy`, exit **101**: this block may be rewritten with the `?` operator (`change_approval.rs:165:13`); this `map_or` can be simplified (`preview.rs:115:12`).
- `modules/connectors/src/Cargo.toml`, `06-clippy`, exit **101**: this `map_or` can be simplified (`calendar_context.rs:112:12`); the borrowed expression implements the required traits (`calendar_writes.rs:245:13`); the following explicit lifetimes could be elided: 'a (`email_writes.rs:205:10`); this function has too many arguments (8/7) (`mail_sync.rs:238:1`); this `map_or` can be simplified (`mail_sync.rs:387:31`); this returns a `Result<_, ()>` (`work_mail.rs:251:1`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1054:9`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1076:9`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1091:9`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1120:9`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1177:9`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1190:9`); field assignment outside of initializer for an instance created with Default::default() (`calendar_writes.rs:1229:9`).
- `modules/email/src/Cargo.toml`, `09-clippy`, exit **101**: this `map_or` can be simplified (`providers.rs:180:8`); this `impl` can be derived (`testing.rs:32:1`); this pattern reimplements `Option::unwrap_or` (`understand/extract.rs:268:22`); manual implementation of `Option::map` (`understand/extract.rs:276:16`); writing `&mut Vec` instead of `&mut [_]` involves a new object where a slice will do (`understand/otp.rs:198:25`); called `Iterator::last` on a `DoubleEndedIterator`; this will needlessly iterate the entire iterator (`understand/otp.rs:479:17`).
- `modules/email/ui/Cargo.toml`, `10-clippy`, exit **101**: unnecessary parentheses around function argument (`src/views.rs:39:47`); unnecessary parentheses around block return value (`src/views.rs:76:25`).
- `modules/finance/src/Cargo.toml`, `13-clippy`, exit **101**: field `before` is never read (`cards.rs:371:5`); redundant closure (`budget.rs:762:79`); redundant closure (`csv_import.rs:262:40`); redundant closure (`csv_import.rs:263:41`); redundant closure (`csv_import.rs:270:55`); redundant closure (`csv_import.rs:280:67`); this boolean expression can be simplified (`csv_import.rs:530:52`); manual implementation of `.is_multiple_of()` (`input.rs:123:16`); manual implementation of `.is_multiple_of()` (`input.rs:123:34`); manual implementation of `.is_multiple_of()` (`input.rs:123:53`); the variable `index` is used as a loop counter (`recurrence.rs:113:5`); very complex type used. Consider factoring parts into `type` definitions (`reports.rs:250:6`); this `map_or` can be simplified (`sorting.rs:62:32`); this returns a `Result<_, ()>` (`sorting.rs:125:5`); found call to `str::trim` before `str::split_whitespace` (`transactions.rs:106:10`); the following explicit lifetimes could be elided: 'a (`transactions.rs:513:11`).
- `modules/goals/src/Cargo.toml`, `16-clippy`, exit **101**: the `Err`-variant returned from this function is very large (`util.rs:46:61`).
- `modules/meals/src/Cargo.toml`, `19-clippy`, exit **101**: very complex type used. Consider factoring parts into `type` definitions (`diary.rs:84:37`); this call to `clone` can be replaced with `std::slice::from_ref` (`favourites.rs:45:49`); try not to call a closure in the expression where it is declared (`plans.rs:259:21`); very complex type used. Consider factoring parts into `type` definitions (`draft.rs:271:10`); this function has too many arguments (8/7) (`store.rs:537:1`); this call to `clone` can be replaced with `std::slice::from_ref` (`swap.rs:800:49`).
- `modules/memory/src/Cargo.toml`, `24-clippy`, exit **101**: enclosing `Ok` and `?` operator are unneeded (`account.rs:52:5`); enclosing `Ok` and `?` operator are unneeded (`account.rs:58:5`); clamp-like pattern without using clamp function (`graph.rs:128:10`); you should consider adding a `Default` implementation for `Fake` (`testing.rs:22:5`); field assignment outside of initializer for an instance created with Default::default() (`vault_index.rs:374:9`); field assignment outside of initializer for an instance created with Default::default() (`vault_index.rs:398:9`).
- `modules/commitments/host/Cargo.toml`, `03-clippy`, exit **101**: redundant closure (`tests/installed.rs:120:13`).
- `modules/connectors/host/Cargo.toml`, `05-clippy`, exit **101**: this `map_or` can be simplified (`src/google_sync.rs:248:14`); this expression creates a reference which is immediately dereferenced by the compiler (`src/live.rs:145:23`); this function has too many arguments (8/7) (`src/write.rs:92:1`); the following explicit lifetimes could be elided: 'a (`src/write.rs:178:9`).
- `modules/email/host/Cargo.toml`, `08-clippy`, exit **101**: this `map_or` can be simplified (`tests/db.rs:198:8`); this `map_or` can be simplified (`tests/db.rs:199:12`).
- `modules/goals/host/Cargo.toml`, `15-clippy`, exit **101**: redundant closure (`tests/installed.rs:120:13`).
- `modules/meals/host/Cargo.toml`, `18-clippy`, exit **101**: redundant closure (`tests/installed.rs:137:13`).
- `modules/meetings/host/Cargo.toml`, `21-clippy`, exit **101**: enclosing `Ok` and `?` operator are unneeded (`src/device_store.rs:76:9`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:40:17`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:41:17`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:60:17`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:61:17`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:69:13`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:70:13`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:74:13`); this expression creates a reference which is immediately dereferenced by the compiler (`src/files.rs:80:33`).
- `modules/memory/host/Cargo.toml`, `23-clippy`, exit **101**: field `input_digest` is never read (`src/recording/receipt.rs:121:9`); this call to `clone` can be replaced with `std::slice::from_ref` (`src/recording/apply.rs:208:32`); this call to `clone` can be replaced with `std::slice::from_ref` (`src/recording/apply.rs:228:32`); this call to `clone` can be replaced with `std::slice::from_ref` (`src/recording/apply.rs:251:36`); this `map_or` can be simplified (`src/recording/prepare.rs:50:18`); this call to `clone` can be replaced with `std::slice::from_ref` (`src/recording/prepare.rs:115:43`).

Connectors’ `sync_speed` binary passed its one fuel-budget test in **2103.68 seconds**. It repeatedly constructs real Wasm hosts during a minimum-fuel binary search; elapsed time is reported, while its assertion compares fuel with the manifest budget. This was a pass, not a wall-clock budget failure.

No native test failed. No isolated native rerun or load-only budget failure occurred.

| Isolated receipt            | Command | Exit | Passed / failed / ignored |
| --------------------------- | ------- | ---- | ------------------------- |
| None: no native test failed | —       | —    | —                         |

## Required rehearsal and report validation

- `pnpm test:rust-phase8-rehearsal-unit`: exit 0; 78 tests passed.
- Report formatting (`pnpm exec prettier --check`) and `git diff --check` passed. The report commit requires a recorded read-only Claude review before ready.

## Skipped, Not run and proof limits

- **Skipped assigned commands: none.** All 27 manifests received format, strict all-target Clippy and native checks. No assigned command required real accounts, external live providers, macOS, a VM or a device.
- **Not run assigned commands: none.** Every table cell has a fresh exit code; no earlier shard’s result was substituted.
- The 228 ignored native cases were not enabled by default Cargo invocations. Installed/database-only suites and broader live gates remain outside this shard’s proof even though the sweep ran inside a disposable database gate.
- No real-account/provider, macOS, Windows runtime, VM, physical-device, installed-application or browser proof was attempted. Those require their separate credentials, environment or owning live journey.
- No all-green qualification, release readiness, deployment, ledger completion or runbook change is claimed. Strict Clippy failures remain for the coordinator’s follow-up.

## Cleanup and delivery

- The snapshot stayed at the pinned source commit, with `git status --short` empty before and after the sweep. The disposable gate finished and removed its server. Its aggregate exit was 0 because the queue completed; failed child Clippy commands remain 101 above.
- All task-owned Cargo target folders were removed after the commands completed. No VM, browser or development server was started.
- The named task proof artifact contains real command receipts and compiler/test output, plus a Not proven list. Its files remain outside this report commit. The coordinator folds this shard into the combined inventory.
