# F89a: strict Clippy fixes from F85e and F85f

JS-655, 2026-12-13. Base: `fecc4fbc6`; source fixes: `d48476cb1` and `aeb89812f`.

**28/28 format checks and 28/28 strict Clippy commands pass. All 28 reported failures were reproduced with exit 101 before correction. Final native commands: 28/28 passed (Connectors uses a filtered retry plus its earlier fuel pass); totals 1276 passed / 0 failed / 250 ignored. The rehearsal passed 78 tests.** The initial Notes prerequisite failure was resolved using the project-declared WASI target in an isolated task-owned toolchain. Notes’ full native command now passes.

## Scope and execution

- Scope: the 15 F85e failures and 13 F85f failures named in the brief. Their reports tested `1cf8ea244`; these fixes use the task branch based on main at `fecc4fbc6`. The coordinator confirmed F85g merged with no additions; the 28-workspace list is final.
- Every before exit is this task's own first strict command before fixing that workspace. The sweep advanced through the working tree, so earlier dependency fixes could already be present. After columns are fresh strict commands after final edits; compiler-assisted `--fix` exit codes are not proof.
- `$F89A_SCRATCH` denotes the assigned scratch folder. Host and tools commands use `target-host`; other native checks use `target-native`. Wasm components, core guests, UI, bindgen and Notes builds have separate task-owned targets beneath that folder. The People probe uses `target-host` here rather than F85f's `target-native`; command flags are unchanged.
- The full Rust 1.95.0 toolchain uses `RUSTUP_HOME="$HOME/.rustup"`. Each compile checks at most two other exact Cargo processes and at least 12 GiB available, using the coordinator exception. Cargo runs at nice 10 with four build jobs. The admission wrapper renames itself before counting Cargo processes.
- Host native checks run through `scripts/run-gate.sh start --no-sweep --gate <task runner>`, observed with `wait --follow`. Receipt suffix `g7mtOQ` records the throwaway gate, Node v22.22.2, pnpm 10.6.2 and PostgreSQL 17.12. The gate migrated its own fresh database. No production or live development database was touched. Ordinary Cargo commands retain ignored cases; a disposable database does not make ignored tests executed.
- The gate receipt fingerprints its startup commit and dirty tree. Checks ran as fixes were finalized and committed, rather than against an immutable archive. Per-workspace final command receipts determine the results below.
- No product behavior, migrations, lint budgets or assertions were loosened. No app-map declarations needed changing. No real-account credentials, VM, browser or application server were used.

## Exact workspace commands

```sh
export RUSTUP_HOME="$HOME/.rustup"
export CARGO_TARGET_DIR="$F89A_SCRATCH/target-host" # target-native for guest/UI checks
cargo +1.95.0 fmt --manifest-path <manifest> --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path <manifest> --workspace -j 4 -- --test-threads=1
```

Email UI Clippy and native commands add `--features ssr` before `-j 4`, as in F85e. Native totals sum printed binaries and doctests; a failed binary stops later binaries. Ignored cases remain unproven.

| Manifest                                    | Clippy before | Format after | Clippy after | Native exit; passed / failed / ignored  |
| ------------------------------------------- | ------------- | ------------ | ------------ | --------------------------------------- |
| `modules/calendar/src/Cargo.toml`           | 101           | 0            | 0            | 0; 99 / 0 / 0                           |
| `modules/commitments/host/Cargo.toml`       | 101           | 0            | 0            | 0; 7 / 0 / 4                            |
| `modules/connectors/host/Cargo.toml`        | 101           | 0            | 0            | 0 (retry; fuel separately); 35 / 0 / 53 |
| `modules/connectors/src/Cargo.toml`         | 101           | 0            | 0            | 0; 187 / 0 / 0                          |
| `modules/email/host/Cargo.toml`             | 101           | 0            | 0            | 0; 8 / 0 / 22                           |
| `modules/email/src/Cargo.toml`              | 101           | 0            | 0            | 0; 51 / 0 / 0                           |
| `modules/email/ui/Cargo.toml`               | 101           | 0            | 0            | 0; 3 / 0 / 0                            |
| `modules/finance/src/Cargo.toml`            | 101           | 0            | 0            | 0; 208 / 0 / 0                          |
| `modules/goals/host/Cargo.toml`             | 101           | 0            | 0            | 0; 6 / 0 / 4                            |
| `modules/goals/src/Cargo.toml`              | 101           | 0            | 0            | 0; 17 / 0 / 0                           |
| `modules/meals/host/Cargo.toml`             | 101           | 0            | 0            | 0; 7 / 0 / 13                           |
| `modules/meals/src/Cargo.toml`              | 101           | 0            | 0            | 0; 114 / 0 / 0                          |
| `modules/meetings/host/Cargo.toml`          | 101           | 0            | 0            | 0; 7 / 0 / 53                           |
| `modules/memory/host/Cargo.toml`            | 101           | 0            | 0            | 0; 7 / 0 / 53                           |
| `modules/memory/src/Cargo.toml`             | 101           | 0            | 0            | 0; 57 / 0 / 0                           |
| `modules/news/reader/Cargo.toml`            | 101           | 0            | 0            | 0; 9 / 0 / 0                            |
| `modules/news/src/Cargo.toml`               | 101           | 0            | 0            | 0; 84 / 0 / 0                           |
| `modules/notes/tools/Cargo.toml`            | 101           | 0            | 0            | 0; 11 / 0 / 14                          |
| `modules/people/tools/host-json/Cargo.toml` | 101           | 0            | 0            | 0; 0 / 0 / 0                            |
| `modules/scratchpad/host/Cargo.toml`        | 101           | 0            | 0            | 0; 7 / 0 / 8                            |
| `modules/scratchpad/src/Cargo.toml`         | 101           | 0            | 0            | 0; 17 / 0 / 0                           |
| `modules/sports/host/Cargo.toml`            | 101           | 0            | 0            | 0; 13 / 0 / 17                          |
| `modules/sports/src/Cargo.toml`             | 101           | 0            | 0            | 0; 148 / 0 / 0                          |
| `modules/tasks/src/Cargo.toml`              | 101           | 0            | 0            | 0; 51 / 0 / 0                           |
| `modules/weather/src/Cargo.toml`            | 101           | 0            | 0            | 0; 22 / 0 / 0                           |
| `modules/web-research/src/Cargo.toml`       | 101           | 0            | 0            | 0; 33 / 0 / 0                           |
| `modules/wellness/host/Cargo.toml`          | 101           | 0            | 0            | 0; 7 / 0 / 9                            |
| `modules/wellness/src/Cargo.toml`           | 101           | 0            | 0            | 0; 61 / 0 / 0                           |

Connectors exception: its first unfiltered native command passed all 35 executable tests, including the fuel search in 2282.98 seconds, then exited 1 when rustdoc could not resolve a cached `moss_module_host` crate after overlapping host builds. A serial retry added `--skip one_sync_step_fits_the_manifest_budget_at_every_mailbox_size` after `--test-threads=1`, rebuilt the dependency graph, and passed every remaining test and the doctest check. Its table total combines the filtered retry with the earlier single passing fuel test, without counting other first-run tests twice. The first gate's exit 1 is retained; no fresh unfiltered workspace exit 0 is claimed. The serial retry ran in a fresh disposable gate (receipt suffix `vNvUgj`, clean source commit `aeb89812f`) and exited 0.

## Changes by workspace

| Workspace          | Changes                                                                                                                                            |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Calendar guest     | Keep block checks, simplify optional gaps, name test hooks, remove needless returns.                                                               |
| Commitments host   | Use the existing port adapter directly.                                                                                                            |
| Connectors host    | Group Google write request fields; simplify borrows and optional tokens; remove unused fixture method.                                             |
| Connectors guest   | Group sync counts, name invalid judgements, initialize test hosts directly, simplify optional size comparisons.                                    |
| Email host         | Simplify optional database values.                                                                                                                 |
| Email guest        | Preserve importance whitelist explicitly, derive test default, use slice and reverse search.                                                       |
| Email UI           | Remove redundant parentheses.                                                                                                                      |
| Finance guest      | Remove unused stored context while retaining validation, name result/error types, express bounded recurrence indices directly.                     |
| Goals host         | Use the existing port adapter directly.                                                                                                            |
| Goals guest        | Box the large refusal variant; callers return its unchanged response.                                                                              |
| Meals host         | Use the existing port adapter directly.                                                                                                            |
| Meals guest        | Group ready-meal fields; name captured prompts, split diary maps, avoid needless clones and closure.                                               |
| Meetings host      | Simplify result and borrows, remove an unused registry wrapper, pass literal SQL directly, clean fixture warnings.                                 |
| Memory host        | Remove unused proposal field without shifting SQL column indices; borrow singleton slices.                                                         |
| Memory guest       | Preserve finite-number checks before clamp, add test default, initialize fixtures directly.                                                        |
| News reader        | Name the publisher-domain callback, strip the checked prefix, use equivalent match guards.                                                         |
| News guest         | Group feed source metadata and box large candidate variants, with corresponding caller dereferences.                                               |
| Notes tools        | Simplify return/assertion helpers; two documented local dead-code allowances cover fixtures used by other test binaries.                           |
| People host JSON   | Declare the already-used sha2 dependency and update only the root package dependency list in the lockfile.                                         |
| Scratchpad host    | Use equivalent replay match guard.                                                                                                                 |
| Scratchpad guest   | Remove needless fixture borrow.                                                                                                                    |
| Sports host        | Move the chat helper under tests/support so Cargo no longer compiles it as an incomplete standalone test binary; installed tests still include it. |
| Sports guest       | Remove unused generic/imports, retain reverse timestamp ordering, name query type, simplify borrows and Boolean expression.                        |
| Tasks guest        | Name route metadata type and preserve confidence whitelist explicitly.                                                                             |
| Weather guest      | Pass Ok directly.                                                                                                                                  |
| Web Research guest | Name the search failure type and retain the existing user-facing refusal mapping.                                                                  |
| Wellness host      | Borrow singleton fixture slices.                                                                                                                   |
| Wellness guest     | Separate typed counters and initialize validated schedule fields in their original order; equivalent optional/match expressions.                   |

## Behavior preservation and additional checks

- Email importance still permits only `low` and `high`, falling back to `normal`. A focused test also checks `normal`, unsupported text, a number and null. The guest now has 51 passing tests.
- Tasks confidence still permits only `high`, `medium` and `low`, falling back to `medium`. The existing invalid-input test now includes an unsupported confidence string. All 51 guest tests pass.
- Automatic plain `unwrap_or` suggestions for these restricted matches remove the string whitelist. Explicit filters preserve the original behavior.
- Sports' chat helper remains included by the installed test binary. Moving it under `tests/support` stops Cargo treating its `use super::*` as a standalone integration target; no test was deleted.
- Two new Notes `allow(dead_code)` attributes attach only to shared fixture members used by other test binaries, each with a one-line reason. No production lint suppression was added.
- `pnpm install --frozen-lockfile --offline` passed using existing declared dependencies. Notes uses the project-declared `wasm32-wasip2` target in a task-owned Rust home, as declared by `.github/workflows/rust-phase7-linux-packages.yml` and the macOS packaging workflow. The shared toolchain was not repaired in place.
- `pnpm test:rust-phase8-rehearsal-unit`: exit 0, 78 tests passed.
- Additional People downstream probe (`cargo +1.95.0 run --locked --offline --manifest-path modules/people/tools/host-json/Cargo.toml`, admitted at nice 10 with four jobs): exit 0; 283 JavaScript numeric vectors and three invalid bodies passed through installed host dispatch. This is separate from its native test-harness totals.

## Native artifact prerequisites

Commitments, Goals, Meals, Meetings, Scratchpad, Sports and Wellness components were built from this checkout. Connectors, Email and Memory core guests and the Connectors/Email UI bundles were built from this checkout. Component encoders use their own target subfolder. Sports' first component attempt stopped on an unused generic callsite; the corrected build passed before its host tests. Email core was rebuilt after the importance preservation edit.

The first Notes component build, using `modules/notes/tools/build-component.sh`, failed with exit 101:

```text
error[E0463]: can't find crate for `core`
  = note: the `wasm32-wasip2` target may not be installed
```

The shared toolchain had stale installation metadata for this target but lacked its files and removal manifest. The same target is already declared in the Linux and macOS packaging workflows. A fresh minimal Rust 1.95.0 installation with that target under the task scratch folder succeeded. Both Notes component variants then built successfully. Notes native tests were rerun with the exact command in a second fresh disposable gate (receipt suffix `ou7j3Z`, clean source commit `aeb89812f`) and passed. The initial host gate aggregate exit remains 1 because the first Notes native command failed and the first Connectors command hit a doctest cache error; the isolated Notes rerun exits 0. Neither a substitute artifact nor a weakened test was used.

## Not done and proof limits

- No named Clippy fix or native test case remains unresolved. A second unfiltered Connectors workspace run after the cache repair is Not run; the serial filtered retry and earlier fuel pass provide separate receipts for all native cases. The initial Notes run stopped at its failed component binary; the full successful retry covers the later nonignored binaries as well.
- Existing ignored native cases were not enabled. No real-provider, browser, installed-product journey, macOS, Windows or device proof was attempted.
- The coordinator confirmed F85g adds no failing crates. This report covers the final list of 28 named F85e/F85f failures.
- Full release qualification, deployment, ledger completion and the original full-gates row remain outside this change.

## Review and delivery

Claude Sonnet 5.5 reviewed source commit `aeb89812f` read-only and reported no findings. The final report commit receives the second recorded review round. The task proof artifact contains actual before/after strict command receipts, native results, the Notes build/test failure and rehearsal output. All task-owned Cargo targets and the isolated Notes Rust home were removed after validation; each disposable gate stopped its database. Raw logs and proof files stay outside commits.
