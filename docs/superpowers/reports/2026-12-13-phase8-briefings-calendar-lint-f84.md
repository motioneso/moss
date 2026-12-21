# F84: Briefings and Calendar strict lint fixes

JS-643, 2026-12-13. Base: `4327ba8d3`. Source fixes: `7a9716904` and `0478c868f`.

The three strict all-target Clippy failures from F83b are fixed without changing application behavior. All 18 reported diagnostics are addressed, together with four further diagnostics exposed as Clippy progressed through the targets. No lint allowance, test assertion, or test selection was weakened. The ledger and runbook are unchanged.

## Findings and fixes

The locations below identify the original findings, before deletions shifted line numbers.

| Manifest                               | Finding                                                                             | Fix                                                                                                                                                                                              |
| -------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Briefings host                         | Two unused `mut` bindings in `tests/installed.rs:534`                               | Keep the input bindings immutable; the projected values remain mutable for masking.                                                                                                              |
| Briefings host                         | Unused `application` helper in `tests/support/clock.rs:56`                          | Remove the unused forwarding wrapper; retain the called `application_with` assembly.                                                                                                             |
| Briefings host                         | Four needless fixture borrows in `tests/installed.rs:286,413,460,586`               | Pass the existing fixture reference directly.                                                                                                                                                    |
| Briefings guest                        | Unused `chrono_tz::Tz` import in `schedule.rs:4`                                    | Delete the import.                                                                                                                                                                               |
| Briefings guest                        | `unnecessary_map_or` in `morning_order.rs:87`                                       | Use `is_none_or`, preserving the true result when there is no single time.                                                                                                                       |
| Briefings guest                        | `useless_asref` in the News, Sports, and Weather test replies                       | Clone the result directly, preserving the fixed error mapping.                                                                                                                                   |
| Briefings guest                        | `nonminimal_bool` in `signals.rs:248`                                               | Factor the high-stakes condition; preserve the prep match, nonzero-day, and 45-minute cases.                                                                                                     |
| Calendar host                          | Two needless filter borrows in `tests/repeat_budget.rs:55,80`                       | Pass the existing filter reference directly.                                                                                                                                                     |
| Calendar host                          | Unused shadowed UUID in `tests/day_plan_apply.rs:162`                               | Remove the discarded UUID; keep the block ID returned by the saved draft.                                                                                                                        |
| Calendar host                          | Unused single-package `publish` helper in `tests/support/registry.rs:26`            | Remove that wrapper and let the two examples call the common package publisher. Move the Tasks-dependent wrapper into `tasks_registry.rs`, imported only by its three integration test binaries. |
| Calendar host                          | `useless_vec` in `tests/support/day_plan_oracle.rs:181`                             | Use an array for the fixed three responses, preserving mutable iteration.                                                                                                                        |
| Briefings guest, additionally exposed  | Two `type_complexity` diagnostics in `tests/common/mod.rs:40,54`                    | Name the existing tuple types `ApiAnswer` and `RatingId`; keep their shape and uses.                                                                                                             |
| Briefings guest, additionally exposed  | `bool_assert_comparison` in `tests/tools.rs:391`                                    | Use `assert!` for the same error-message condition.                                                                                                                                              |
| Calendar host, additionally reproduced | Unused `publish_with_tasks` when the registry is included by `examples/ui_check.rs` | The test-only Tasks registry split above keeps the example target free of that unused function.                                                                                                  |

## Commands and results

`RUSTUP_HOME="$HOME/.rustup"` supplied the full pinned 1.95.0 toolchain. Every Cargo target was below `$F84_SCRATCH`, the task-assigned scratch directory. Guest and host targets were separate. A scratch Cargo launcher admitted at most two other exact Cargo processes and required at least 12 GiB available, serialized this task's Cargo commands, and applied nice 10 and four build jobs. No target from another source snapshot was reused.

Before fixes to each affected crate, the same strict command exited **101**. After fixes, these commands passed for each manifest in the table below:

```sh
cargo +1.95.0 fmt --manifest-path "$MANIFEST" --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path "$MANIFEST" \
  --workspace --all-targets -j 4 -- -D warnings
# Native commands run only inside the disposable gate wrapper described below.
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path "$MANIFEST" \
  --workspace -j 4 -- --test-threads=1
```

| Manifest                            | Format exit | Strict all-target Clippy exit | Native exit; passed / failed / ignored |
| ----------------------------------- | ----------- | ----------------------------- | -------------------------------------- |
| `modules/briefings/host/Cargo.toml` | 0           | 0                             | 0; 7 / 0 / 13                          |
| `modules/briefings/src/Cargo.toml`  | 0           | 0                             | 0; 188 / 0 / 0                         |
| `modules/calendar/host/Cargo.toml`  | 0           | 0                             | 0; 6 / 0 / 7                           |

`pnpm test:rust-phase8-rehearsal-unit` passed **78 tests** on the final source.

## Owning gates and native isolation

All database-touching commands used the `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate <selection>`, followed by `scripts/run-gate.sh wait --follow --log <returned-log>`. Each selection owned a fresh disposable Postgres server; the final verdict is its `### FINAL rc=0`, not the launch status. No live development or production database was selected.

| Selection                                                | Exit | Rust passed / failed / ignored | Other evidence                                                                                          | Receipt suffix |
| -------------------------------------------------------- | ---- | ------------------------------ | ------------------------------------------------------------------------------------------------------- | -------------- |
| `pnpm test:rust-briefings`                               | 0    | 208 / 0 / 0                    | 17 UI tests passed                                                                                      | `qQbPbl`       |
| `pnpm test:rust-calendar`                                | 0    | 139 / 0 / 0                    | 4 grid tests; 159 UI, 121 data, 242 settings, 12 duration and 126 date/toolbar-range comparisons passed | `Wk6AWh`       |
| Scratch native wrapper (three Cargo test commands above) | 0    | See manifest table             | Each child exit was 0                                                                                   | `DAMZwq`       |

The native wrapper set `BRIEFINGS_COMPONENT_WASM` to the freshly built Briefings component, `CALENDAR_CORE_WASM` to the freshly built Calendar core, and `CALENDAR_UI_DIR` to the built Calendar UI. It selected a separate guest target for Briefings. The owning gates built those artifacts from this source, including Calendar’s required Tasks package. Owning-gate totals overlap the native table and are not additional unique tests.

Calendar’s owning check also compiled the changed `signed_ui` example with its required `web` feature. The installed tests exercised the moved registry helper, the fixed response array, and the unchanged authorization negative controls. Briefings’ installed replay matched 26 route steps and both registered schedules.

All three final receipts record source commit `0478c868fc8b7677b487385122a40ae0c65399c4`, a clean tree and input fingerprint `sha256:edb5c0725e515b554ff0bac9aec77c79b8554b3cb1973243e092a464761c5e4e`. This report was added after those source checks. Earlier partial lint attempts exposed the additional diagnostics listed above; an initial gate launch was stopped and is not counted as a passing receipt.

## Cleanup

All final disposable gate servers recorded removal; the earlier stopped launch also removed its server. All task-owned Cargo target folders were deleted after validation. No VM, application server, or browser was started. Proof recipes and raw receipts stay outside the commit.

## Boundaries

Only the three requested manifests and their owning Briefings and Calendar gates were selected. No broad workspace sweep, ledger update, runbook update, production move, VM, or browser journey was attempted. Native tests that remain ignored are listed separately from passes. CI, other operating systems, real external accounts, and user-visible installed journeys are not established by this lint-only change.
