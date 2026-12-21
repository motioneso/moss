# F85d: pinned named module gate receipts

JS-647, 2026-12-13. Verification evidence only. **The full static/live-database qualification is not established.** No ledger or runbook is changed.

Latest full-command outcomes: **25 passed, 2 failed, 3 skipped, 19 not run**, using complete setup-correction reruns where present. Initial command exits are retained in the main table; isolated single-test reruns remain separate evidence and do not replace a whole-command failure.

## Source and isolation

- Tested source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. Every named invocation begins from a clean `git archive` snapshot with its own Git index under the task-assigned scratch folder. The report is committed separately in the owning task worktree, whose starting commit is `29d171bd1dc01a579a38c61df1b981ca1b92229a`. No retained product-source changes. Owning negative-control scripts deliberately weaken guards, check the expected failures, and restore the source before the next command.
- Every database command uses the repository `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate <selection>`, followed by `scripts/run-gate.sh wait --follow --log <receipt>`. Each invocation has a fresh disposable pgvector server and migration bootstrap. No production or live development database was used.
- `$F85D_SCRATCH` denotes the task-assigned scratch folder. Cargo home contains a copy of the existing registry cache. Host, guest and component-encoder targets are task-owned and separated. Rust 1.95.0, locked offline dependencies, nice 10, four build jobs, one test thread, disabled incremental compilation and no debug information were used. A renamed admission wrapper serializes this shard's Cargo invocations, admitting a compile only with at most two other exact Cargo processes and at least 12 GiB available. No two heavy compiles from this shard were started together.
- The full Rust home supplies normal builds. An existing build-only Rust home supplies `wasm32-wasip2` for generated guest builds; both report `rustc 1.95.0 (59807616e 2026-04-14)`. No toolchain or third-party tool was installed. Bash startup keeps the admission wrapper first on PATH when repository scripts prepend the Rust proxy directory. Test selections and deadlines are unchanged.
- Standalone root-workspace `usefulness-rules` builds and their metadata lookup use `$F85D_SCRATCH/target-usefulness`. This was introduced after the documented unhashed library collision. Scoped rules-package cleans were used when changing host workspaces, test/build mode, package selection or features. Debug and release artifacts need separate cleans; the remaining target stays cached. People uses F79's explicit `JS177_PEOPLE_FUEL=200000000` setting.
- The companion database fixture receives a task-owned copy of an existing staged PostgreSQL 17.11 bundle. It is separate from the disposable gate server's PostgreSQL version. Optional hold-open and real-model environment variables are unset. Commands that automatically read a real model credential are skipped rather than executed.
- No VM was started. Scripted server assertions are fixture evidence; no full installed application journey or GitHub CI result is inferred.

## Setup and required check

| Command                                                          | Exit | Result                                 |
| ---------------------------------------------------------------- | ---- | -------------------------------------- |
| `pnpm install --frozen-lockfile --offline`                       | 0    | Existing lockfile dependencies only    |
| `pnpm build:app-map`                                             | 0    | Built before disposable database gates |
| `bash modules/tasks/tools/build-component.sh "$TASKS_COMPONENT"` | 0    | Real pinned Tasks guest prerequisite   |
| `pnpm test:rust-phase8-rehearsal-unit`                           | 0    | 78 tests passed                        |

## Assigned commands

Gate exit codes come from each receipt's `### FINAL rc=`, not a pipeline or the waiter. An aborted launch is labeled with its separate launcher exit, because no gate process ran. Rust totals sum printed test binaries and include repeated prerequisites; they are not unique-case counts. Ignored and filtered tests are not passes. Expected failures hidden inside successful negative-control drivers are not primary command failures. Receipt suffixes identify retained private scratch logs.

| Command                                    | Receipt  | Exit                   | Printed totals or outcome                                                                                           |
| ------------------------------------------ | -------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-linux-creation`            | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-linux-desktop`             | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-linux-runtime`             | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-native-bundle`             | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-meals`                     | `J1WqxA` | 0                      | Rust: 139 / 0 / 0 passed / failed / ignored; 26 PASS/ok markers                                                     |
| `pnpm test:rust-meals-live`                | —        | —                      | Skipped; reason below                                                                                               |
| `pnpm test:rust-meetings`                  | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-meetings-companion`        | `akhfEf` | 101                    | No aggregate test total printed                                                                                     |
| `pnpm test:rust-meetings-companion-server` | `It0Q6E` | 101                    | Rust: 0 / 1 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-meetings-live`             | —        | —                      | Skipped; reason below                                                                                               |
| `pnpm test:rust-memory-live`               | `rRiGxN` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-module-ai`                 | `sk7VZn` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                        |
| `pnpm test:rust-module-assembly`           | `JvMFpF` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                        |
| `pnpm test:rust-module-bootstrap`          | `rtjyGu` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                        |
| `pnpm test:rust-module-host`               | `URNJO0` | 0                      | Rust: 334 / 0 / 91 passed / failed / ignored; 7 PASS/ok markers                                                     |
| `pnpm test:rust-module-publisher`          | `FuQNpQ` | 0                      | Rust: 38 / 0 / 0 passed / failed / ignored                                                                          |
| `pnpm test:rust-news-live`                 | `fUQD7Z` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-news-reader`               | `Doobat` | 0                      | Rust: 9 / 0 / 0 passed / failed / ignored; parity: 522 cases checked, 0 differ; parity: 522 cases checked, 0 differ |
| `pnpm test:rust-notes`                     | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-notes-ingest`              | `O4K1Ch` | 0                      | Rust: 7 / 0 / 0 passed / failed / ignored; 7 PASS/ok markers                                                        |
| `pnpm test:rust-notes-server`              | `KRHXp5` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored; 7 PASS/ok markers                                                        |
| `pnpm test:rust-notifications-server`      | `jReAxN` | 1                      | No aggregate test total printed                                                                                     |
| `pnpm test:rust-people-large`              | `5C89QQ` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored; 30 PASS/ok markers                                                       |
| `pnpm test:rust-people-server`             | `XUVjWt` | Launch 4; no gate exit | No tests ran; launch aborted                                                                                        |
| `pnpm test:rust-plaid-live`                | `fUR1EQ` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-proactive-feedback`        | `LHCM2D` | 101                    | Rust: 7 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-proactive-server`          | `hJkUs0` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored; 3 PASS/ok markers                                                        |
| `pnpm test:rust-proactive-settings`        | `tNCugI` | 101                    | No aggregate test total printed                                                                                     |
| `pnpm test:rust-proactive-settings-server` | `Ygjvz1` | 101                    | Rust: 0 / 1 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-public-web`                | `HGnTFH` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-scratchpad`                | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-scratchpad-live`           | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-sports`                    | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-sports-live`               | —        | —                      | Skipped; reason below                                                                                               |
| `pnpm test:rust-standins`                  | `eKL52q` | 0                      | Rust: 52 / 0 / 0 passed / failed / ignored                                                                          |
| `pnpm test:rust-suite-live`                | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-tasks`                     | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-tasks-jobs`                | `kW2stf` | 0                      | Rust: 3 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                        |
| `pnpm test:rust-tasks-privacy`             | `lY0SVz` | 101                    | Rust: 2 / 26 / 0 passed / failed / ignored; 1 PASS/ok markers                                                       |
| `pnpm test:rust-tasks-server`              | `etpk5Z` | 0                      | Rust: 1 / 0 / 0 passed / failed / ignored                                                                           |
| `pnpm test:rust-tasks-ui`                  | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-today-hero-live`           | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-weather-live`              | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-weather-preferences`       | `JhICT0` | 0                      | Rust: 10 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                       |
| `pnpm test:rust-web-research`              | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-web-research-live`         | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-wellness`                  | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-wellness-live`             | —        | —                      | **Not run**                                                                                                         |
| `pnpm test:rust-wellness-ui`               | —        | —                      | **Not run**                                                                                                         |

## Full-command reruns after setup correction

The cache collision was investigated after two matching compiler failures; the already-running companion command completed with the same diagnostics before the queue paused. Cargo metadata resolved one serde_json version (1.0.154), while two rules-crate fingerprints recorded different dependency identities and the shared target contained one unhashed rlib. A package-scoped `cargo +1.95.0 clean --manifest-path rust-spike/module-host/Cargo.toml -p usefulness-rules` removed only the collided package artifacts. The standalone rules target was separated before the three affected fresh disposable-gate reruns. The notifications setup rerun supplies its required task-owned NOTIFICATIONS_OUT folder after its initial setup refusal; no notification assertion ran in that first invocation. The People server retry follows a disposable PostgreSQL launch refusal before any test ran. Tasks privacy initially lacked TASKS_COMPONENT; the pinned build-component.sh supplies a real guest component before individual and full-command reruns. No source or test deadline changed.

| Command                               | Receipt  | Exit | Printed totals                                                                                                 |
| ------------------------------------- | -------- | ---- | -------------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-proactive-feedback`   | `2pdE6u` | 0    | Rust: 10 / 0 / 0 passed / failed / ignored; 8 PASS/ok markers                                                  |
| `pnpm test:rust-proactive-settings`   | `yAIxcf` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                      |
| `pnpm test:rust-meetings-companion`   | `5gC3g0` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                      |
| `pnpm test:rust-notifications-server` | `hSRPBE` | 0    | 3 PASS/ok markers                                                                                              |
| `pnpm test:rust-people-server`        | `47Ktz0` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 3 PASS/ok markers                                                   |
| `pnpm test:rust-tasks-privacy`        | `nFWjAj` | 0    | Rust: 28 / 0 / 0 passed / failed / ignored; Test Files 1 passed (1); Tests 29 passed (29); 106 PASS/ok markers |

## Exact environment and recipes

Named commands are passed directly to `--gate`. Isolated rerun wrappers source the same task environment, then run the same named command with a Cargo admission filter selecting the failed test by its full name with `--exact`. All prerequisite builds retain their original commands; only the matching manifest/test target is filtered. The first successful Tasks privacy isolate (receipt iaYyCO) still ran the full parity/integration chain after its one selected Rust case. Subsequent Tasks isolates set the existing TASKS_PRIVACY_FILTER to that exact case, so the owning gate skips the unrelated chain. The full corrected Tasks privacy command leaves that filter unset and runs the complete chain. Each isolated invocation gets a new disposable database. No failing gate exit is replaced by a later pass.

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
export NOTIFICATIONS_OUT="$F85D_SCRATCH/notifications"
export TASKS_COMPONENT="$CARGO_TARGET_DIR/f85d-tasks-component.wasm"
# TASKS, MEALS, MEETINGS, WEATHER, SPORTS, NEWS, SCRATCHPAD, WELLNESS,
# WEB_RESEARCH and BRIEFINGS each use <MODULE>_GUEST_TARGET_DIR=$F85D_SCRATCH/target-guest.
# Cargo on PATH is the admission/nice/-j-4 wrapper; BASH_ENV preserves its precedence.
unset INVOCATION_ID NEWS_LIVE_HOLD NEWS_LIVE_MODEL MOSS_MEETINGS_HOLD
unset MOSS_MEALS_HOLD WELLNESS_LIVE_HOLD SPORTS_LIVE_HOLD WEATHER_LIVE_HOLD
unset BRIEFINGS_REAL_MODEL_URL BRIEFINGS_REAL_MODEL_KEY_FILE BRIEFINGS_REAL_MODEL_NAME
unset NOTIFICATIONS_HOLD NOTIFICATIONS_WELLNESS_REGISTRY
unset TASKS_PRIVACY_FILTER F85D_LOADED_FILTER
```

## Failures and isolated reruns

| Command / exact failed test                                                                                               | Receipt  | Exit | Printed totals                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------- | -------- | ---- | ------------------------------------------------------------------------------------------------------------ |
| `pnpm test:rust-meetings-companion-server` / `installed_meetings_package_serves_routes_from_the_real_server`              | `WEt9Uc` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-proactive-settings-server` / `settings_save_builds_the_schedule_and_stays_private_on_the_real_server`     | `cGiONo` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `account::compiled_policy_routes_preserve_legacy_keys_and_account_choices`               | `O58Hey` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `actions::compiled_action_privacy_assertions_fail_without_rls_then_pass_with_it`         | `2bRdH0` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `actions::compiled_actions_match_legacy_shapes_and_preserve_text`                        | `uM38bw` | 101  | Rust: 0 / 1 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `actions::compiled_breakdown_route_normalizes_steps_and_rejects_invalid_hierarchy`       | `iaYyCO` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; Test Files 1 passed (1); Tests 29 passed (29); 65 PASS/ok markers |
| `pnpm test:rust-tasks-privacy` / `approval::compiled_approval_cards_use_real_rows_and_hide_other_accounts_rows`           | `x5nkQB` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `approval::compiled_route_cards_use_real_rows_and_hide_other_accounts_rows`              | `MuzrIB` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `briefing::briefing_task_read_excludes_other_owners_even_when_shared`                    | `3fMJbR` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `briefing::briefing_task_writes_change_only_the_callers_tasks`                           | `DJVtZy` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `briefing::compiled_task_list_privacy_fails_without_row_security`                        | `GZ1CWA` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `compiled_quadrant_queries_match_the_priority_four_boundary`                             | `dUhm04` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `compiled_read_tools_keep_actor_scope_and_legacy_result_shapes`                          | `vS9M4T` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `compiled_routes_preserve_tags_moves_nullable_fields_and_completion_cascades`            | `Ow2vR7` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `compiled_tasks_routes_enforce_privacy_and_complete_recurring_tasks`                     | `Sm5bGz` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `heartbeat::compiled_heartbeat_is_bounded_read_only_and_owner_only_with_removal_control` | `2eidkx` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `jobs::compiled_deferred_status_uses_real_queue_and_captured_actor`                      | `XUu67s` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 2 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `jobs::compiled_recurrence_schedule_is_one_per_account_and_job_rolls_only_that_account`  | `MQaxMs` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `jobs::compiled_recurring_completion_retry_preserves_history_and_list_order`             | `4UkKgB` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `lists::compiled_list_deletion_moves_a_thousand_tagged_tasks`                            | `CNQHRW` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `lists::compiled_list_deletion_preserves_tasks_and_requires_rls`                         | `5F26Xc` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `lists::compiled_list_move_failure_rolls_back_assignment_removal`                        | `NG3nrJ` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `lists::compiled_parallel_deletes_keep_the_last_list_with_lock_removal_control`          | `NDEiXv` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `owner_lookup::view_shared_completion_retry_requires_owner_before_successor_insert`      | `EKvhFv` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 17 PASS/ok markers                                                |
| `pnpm test:rust-tasks-privacy` / `owner_lookup::view_shared_parent_is_refused_before_any_breakdown_insert`                | `ugem4a` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 5 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `search::compiled_search_hides_private_vocabulary_and_rejects_foreign_filters`           | `UrFu5Z` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `search::compiled_search_uses_saved_account_day_in_prompt`                               | `orrt2k` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |
| `pnpm test:rust-tasks-privacy` / `tags::compiled_tag_manager_routes_require_rls_and_keep_tasks_on_delete`                 | `x8SeVl` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `account::compiled_policy_routes_preserve_legacy_keys_and_account_choices`               | `1vG9qw` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 1 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `actions::compiled_action_privacy_assertions_fail_without_rls_then_pass_with_it`         | `dseJGv` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored; 3 PASS/ok markers                                                 |
| `pnpm test:rust-tasks-privacy` / `actions::compiled_actions_match_legacy_shapes_and_preserve_text`                        | `9pfkkk` | 0    | Rust: 1 / 0 / 0 passed / failed / ignored                                                                    |

Isolated case summary: 28 unique failed cases rerun; 26 latest passes and 2 latest non-passes. Earlier setup refusals remain in the table.

- **`pnpm test:rust-proactive-feedback`:** The selected host tests never started; any preceding native checks are included in the table. The initial compiler failure reported: 28 E0308/E0277/E0631 diagnostics in proactive_cards.rs, proactive_settings.rs and quiet_hours.rs. Both serde_json types were version 1.0.154. Two usefulness-rules fingerprints had different serde_json dependency identities but shared an unhashed libusefulness_rules.rlib in the host target. The standalone rules build and host build are now isolated; a package-scoped cargo clean removed the collided rules artifacts. Corrected full-command reruns are recorded separately.

- **`pnpm test:rust-proactive-settings`:** The selected host tests never started; any preceding native checks are included in the table. The initial compiler failure reported: 28 E0308/E0277/E0631 diagnostics in proactive_cards.rs, proactive_settings.rs and quiet_hours.rs. Both serde_json types were version 1.0.154. Two usefulness-rules fingerprints had different serde_json dependency identities but shared an unhashed libusefulness_rules.rlib in the host target. The standalone rules build and host build are now isolated; a package-scoped cargo clean removed the collided rules artifacts. Corrected full-command reruns are recorded separately.

- **`pnpm test:rust-meetings-companion`:** The selected host tests never started; any preceding native checks are included in the table. The initial compiler failure reported: 28 E0308/E0277/E0631 diagnostics in proactive_cards.rs, proactive_settings.rs and quiet_hours.rs. Both serde_json types were version 1.0.154. Two usefulness-rules fingerprints had different serde_json dependency identities but shared an unhashed libusefulness_rules.rlib in the host target. The standalone rules build and host build are now isolated; a package-scoped cargo clean removed the collided rules artifacts. Corrected full-command reruns are recorded separately.

- **`pnpm test:rust-meetings-companion-server`:** The selected installed_meetings_package_serves_routes_from_the_real_server test panicked at rust-spike/module-host/tests/meetings_server.rs:263 while installing a package: "The module sets an unsupported finished-job retention". The exact selected test was rerun in a fresh disposable gate on the same source; both results are retained. No source or budget was changed. The retained generated Calendar stand-in is first in the package-install loop: its jobs map is empty, but jobRetentions still names four Meetings jobs at 3600 seconds. The retained inspection excerpt below covers Calendar, the first package rejected by this fixture. Manifest validation requires each retention key to name a declared job (manifest.rs:362-366); this is not a time-budget failure.

- **`pnpm test:rust-notifications-server`:** Initial setup refusal at notifications-live.ts:17: NOTIFICATIONS_OUT was unset. No selected checks ran. A task-owned scratch output folder is supplied for the complete fresh-gate rerun; both exits are retained. The optional NOTIFICATIONS_WELLNESS_REGISTRY producer extension is not selected.

- **`pnpm test:rust-people-server`:** The initial launcher returned 4 before any test ran. During disposable database provisioning, PostgreSQL rejected the DROP DATABASE connection with "the database system is starting up" (run-gate.sh:565-567). The aborted launch receipt records cleanup. A fresh-gate full-command retry is recorded separately; no source or readiness deadline was changed.

- **`pnpm test:rust-proactive-settings-server`:** settings_save_builds_the_schedule_and_stays_private_on_the_real_server failed at tests/proactive_settings_server.rs:241. After the initial authenticated GET of proactive-monitoring-settings, COUNT of proactive.scan-source schedules was 1, while the fixture expects 0 before any source is enabled. Primary test duration was 3.48 seconds, not a timeout. The exact test is rerun against a fresh disposable database on the same source; its independent result is retained. No source or test budget was changed. The isolated rerun failed identically in 2.51 seconds (0 passed, 1 failed).

- **`pnpm test:rust-tasks-privacy`:** Initial setup failure: 26 compiled-component cases refused at tests/privacy.rs:214 because TASKS_COMPONENT was unset; 2 native/control cases passed. The driver was paused after identifying the common prerequisite. The pinned Tasks build-component.sh built the real component into a task-owned target, TASKS_COMPONENT was supplied, and the remaining failed cases are rerun individually in fresh disposable gates. Any earlier missing-component isolated refusal is retained and retried with the component. A full corrected command follows; all exits and totals remain separate. No product source or deadline was changed. All 26 compiled-component cases subsequently passed in exact isolated runs. The full corrected, unfiltered command also passed: 28 Rust cases, all parity checks and the legacy integration chain; its receipt is retained in the full-command rerun table.

Retained generated Calendar stand-in inspection (same pinned source, no source edits):

```text
Calendar stand-in: extracted moss.module.json via tar --zstd -xOf
sha256 5a84b316bbdf00c4c7a4b0d274e700e720a348d058daf08b5c7616fb3f400e65
{
  "id": "calendar",
  "jobs": {},
  "jobRetentions": {
    "meetings.capture-maintenance": 3600,
    "meetings.recording-import": 3600,
    "meetings.recording-notice": 3600,
    "meetings.stop-summary": 3600
  }
}
Validation requires every jobRetentions key to exist in jobs (manifest.rs:362-366).
```

## Skipped

- `pnpm test:rust-meals-live`: The server fixture automatically reads a local model-proxy credential and can invoke a real model provider; the brief excludes real-provider gates.
- `pnpm test:rust-meetings-live`: The server fixture automatically reads a local model-proxy credential and can invoke a real model provider; use the separate startup-only companion server gate for account-free coverage.
- `pnpm test:rust-sports-live`: The fixture automatically reads a local model-proxy credential and invokes a real model provider; the brief excludes real-provider gates.

## Not run / not proven

- `pnpm test:rust-linux-creation`: Not run: requires a fresh native install staged from the pinned source. That prerequisite was not built before the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-linux-desktop`: Not run: requires a fresh native install staged from the pinned source. That prerequisite was not built before the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-linux-runtime`: Not run: requires a fresh native install staged from the pinned source. That prerequisite was not built before the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-native-bundle`: Not run: requires a native distribution built from the pinned source. That prerequisite was not built before the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-meetings`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-notes`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-scratchpad`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-scratchpad-live`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-sports`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-suite-live`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-tasks`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-tasks-ui`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-today-hero-live`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-weather-live`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-web-research`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-web-research-live`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-wellness`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-wellness-live`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- `pnpm test:rust-wellness-ui`: Not reached at the one-session coverage boundary; no exit or test total is claimed.
- The optional notifications hold-open browser/Wellness producer extension was not selected. Full static/live-database qualification, commands outside this shard, real providers/accounts, macOS, Windows runtime, VMs, physical devices and GitHub CI remain unproven. Ignored and filtered cases are not newly proven by native test totals.

## Final validation and cleanup

The required rehearsal check passed 78 tests (exit 0). A receipt audit matched every recorded exit to its terminal sentinel, checked the clean pinned source, confirmed all 26 compiled Tasks failures passed individually after supplying their missing prerequisite, and verified the full Tasks privacy rerun had 28 passes with zero filters. The other two isolated cases failed again; neither was a time-budget failure.

```json
{
  "recorded_attempts": 64,
  "receipt_files": 64,
  "completed_named_commands": 27,
  "latest_full_passes": 25,
  "latest_full_nonpasses": 2,
  "unique_isolated_cases": 28,
  "latest_isolated_passes": 26,
  "own_live_containers": 0,
  "source_pin_clean": true,
  "full_tasks_privacy_28_unfiltered": true
}
```

All three task-owned Cargo targets and the generated notifications fixture were removed. No task-owned native server process or gate database container remained. No VM or task browser was started.

```json
{
  "deleted_target_folders": ["target-host", "target-guest", "target-usefulness"],
  "notifications_fixture_removed": true
}
```

The 19 named commands above remain not run at the one-session coverage boundary; this report does not close full qualification.
