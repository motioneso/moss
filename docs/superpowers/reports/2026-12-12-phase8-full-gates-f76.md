# F76: full-gates rerun on current main

**Partial rerun; the full-gates ledger row stays open.** JS-634, 2026-12-12.

Launch main: `f67e8bc27d3f523b2755e3ed7dfe8021da0fe30a` (**A**). Test input: `45a64df71f66765bafc6e23cc64b5585a99e7a10` (**B**), A plus only the requested Weather fixture address cleanup. C (`e106597538bc5e06b15e928c0750f5fb203276ae`) only applies rustfmt to that shortened call. D (`ca2c6ad48ffda690c3971987c1848208bfa8db3b`) expresses Chat Store’s existing automatic-confirmation age limits as an equivalent inclusive range to satisfy strict Clippy. E (`f82c01b31590dbef46becaa323724029aac62120`) is the first documentation checkpoint with runtime sources identical to D. Documentation commits do not qualify a later installer. The later main check and targeted JS-631 rerun use source snapshot S, defined below. These mixed-commit receipts are not a frozen final-tree qualification. No product behavior or app-map declarations changed.

## Execution and provenance

Commands run in the task worktree (`~/Jarv1s`). `F76_SCRATCH` denotes the task scratch folder. Cargo, check and gate commands default to `CARGO_TARGET_DIR=$F76_SCRATCH/target`, `JARVIS_GATE_DIR=$F76_SCRATCH/gates`, `RUSTUP_HOME=$HOME/.rustup` and toolchain 1.95.0. Native guest manifests use separate target subfolders. Weather isolation overrides the host target to `$F76_SCRATCH/weather-host-isolated-target`, with its guest builds in that target’s `guest` subfolder. The focused Weather run uses `$F76_SCRATCH/target/native-guests/weather`. A temporary `rust-spike/platform/target` symlink maps that older harness’s hardcoded binary path to the scratch target; the platform gate was already running when this setup link was added, so its launch fingerprint predates that change; later receipts record the untracked setup path. It is removed during cleanup. Debug information and incremental builds are disabled; tests run serially. A task-local Cargo launcher renames itself before counting Cargo processes, serializes this task’s builds, waits for at most two other Cargo processes and at least 12 GiB available, and runs `nice -n 10 cargo ... -j 4`.

The initial focused Weather format check and the inventory format check both exited 1 on B; the shorter example address made the call fit on one line. Only that changed file was formatted with rustfmt 1.95.0 on C, and the focused manifest check exited 0. The 83 other inventory format checks exited 0 on B. Small fixture files use a private mode-0700 folder directly under root-owned sticky `/tmp`; the group-writable scratch ancestry is not used for IPC fixtures. The ancestor safety check is unchanged. Build output remains on the scratch disk. Only declared dependencies were installed with `pnpm install --frozen-lockfile` (exit 0).

Gate commit columns identify HEAD at launch, not an assertion of a clean tree. Several gates launched with one to four untracked/uncommitted setup or documentation files; the fingerprint column identifies those launch inputs. Scratch wrapper contents are shown separately, and source snapshot S has its own archive identity. Every database command uses the repository `verify-gate` procedure: `scripts/run-gate.sh start --no-sweep --gate <argument>`, then `scripts/run-gate.sh wait --follow --log <printed-log>`. Each owns a fresh disposable pgvector server. Launch, gate and wait exits are separate. No production or live dev database was used. No VM was started.

## Static and browser commands

| Command                                     | Exit | Commit |
| ------------------------------------------- | ---- | ------ |
| `pnpm lint`                                 | 0    | B      |
| `pnpm test:rust-phase8-first-start-ui`      | 0    | B      |
| `pnpm format:check`                         | 0    | B      |
| `pnpm check:file-size`                      | 0    | B      |
| `pnpm check:design-tokens`                  | 0    | B      |
| `pnpm check:ui-classes`                     | 0    | B      |
| `pnpm check:migrated-sections`              | 0    | B      |
| `pnpm check:ui-catalogue`                   | 0    | B      |
| `pnpm check:no-ambient-dates`               | 0    | B      |
| `pnpm check:no-dev-password`                | 0    | B      |
| `pnpm check:package-deps`                   | 0    | B      |
| `pnpm check:migration-numbers`              | 0    | B      |
| `pnpm typecheck`                            | 0    | B      |
| `pnpm build:app-map`                        | 0    | B      |
| `pnpm check:external-modules`               | 0    | B      |
| `pnpm test:rust-phase8-parity`              | 0    | B      |
| `pnpm test:rust-phase8-fixtures`            | 0    | B      |
| `pnpm test:rust-phase8-rehearsal-copy-unit` | 0    | B      |
| `pnpm test:rust-phase8-rehearsal-unit`      | 0    | B      |
| `pnpm test:rust-phase8-job-dispositions`    | 0    | B      |
| `pnpm test:rust-phase8-job-schedules`       | 0    | B      |
| `pnpm test:rust-finance-ui-unit`            | 0    | B      |

## Rust workspace inventory

Each row substitutes its manifest into these exact commands. F/C/T mean formatting, Clippy and ordinary tests; a native test pass does not run ignored database tests or replace an owning Wasm/installed gate. **Not done** means no completed execution, never a pass. Each completed cell names its launch commit (B, C or D). The source transitions are the Weather test call formatting and equivalent Chat Store range expression; executions that span it are not a frozen-tree qualification.

```sh
cargo +1.95.0 fmt --manifest-path "$manifest" --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path "$manifest" --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path "$manifest" --workspace -j 4 -- --test-threads=1
```

| Manifest                                          | F                      | C        | T        |
| ------------------------------------------------- | ---------------------- | -------- | -------- |
| `rust-spike/Cargo.toml`                           | 0 (B)                  | 0 (B)    | 0 (B)    |
| `rust-spike/agents/Cargo.toml`                    | 0 (B)                  | 101 (B)  | 0 (C)    |
| `rust-spike/app-update/Cargo.toml`                | 0 (B)                  | 0 (C)    | 0 (C)    |
| `rust-spike/chat-store/Cargo.toml`                | 0 (B)                  | 101 (C)  | 0 (C)    |
| `rust-spike/host-jobs/Cargo.toml`                 | 0 (B)                  | 101 (C)  | 0 (C)    |
| `rust-spike/integrations/Cargo.toml`              | 0 (B)                  | 101 (C)  | 0 (C)    |
| `rust-spike/integrations/host/Cargo.toml`         | 0 (B)                  | 101 (C)  | Not done |
| `rust-spike/module-host/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `rust-spike/module-host/probes/plaid/Cargo.toml`  | 0 (B)                  | Not done | Not done |
| `rust-spike/module-publisher/Cargo.toml`          | 0 (B)                  | Not done | Not done |
| `rust-spike/module-sdk/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `rust-spike/module-ui/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `rust-spike/network/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `rust-spike/on-device/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `rust-spike/platform/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `rust-spike/push/Cargo.toml`                      | 0 (B)                  | Not done | Not done |
| `rust-spike/shell/Cargo.toml`                     | 0 (B)                  | Not done | Not done |
| `rust-spike/shell/native-check/Cargo.toml`        | 0 (B)                  | Not done | Not done |
| `rust-spike/standins/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `rust-spike/ui/bindgen/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `rust-spike/ui/dioxus/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `rust-spike/ui/leptos/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `rust-spike/update-switch/Cargo.toml`             | 0 (B)                  | Not done | Not done |
| `rust-spike/zone/Cargo.toml`                      | 0 (B)                  | Not done | Not done |
| `modules/backtrack/bindings/Cargo.toml`           | 0 (B)                  | Not done | Not done |
| `modules/backtrack/host/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/backtrack/src/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/briefings/bindings/Cargo.toml`           | 0 (B)                  | Not done | Not done |
| `modules/briefings/host/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/briefings/src/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/calendar/host/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/calendar/src/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `modules/calendar/ui/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/commitments/bindings/Cargo.toml`         | 0 (B)                  | Not done | Not done |
| `modules/commitments/host/Cargo.toml`             | 0 (B)                  | Not done | Not done |
| `modules/commitments/src/Cargo.toml`              | 0 (B)                  | Not done | Not done |
| `modules/connectors/host/Cargo.toml`              | 0 (B)                  | Not done | Not done |
| `modules/connectors/src/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/connectors/ui/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/email/host/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `modules/email/src/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/email/ui/Cargo.toml`                     | 0 (B)                  | Not done | Not done |
| `modules/finance/bindings/Cargo.toml`             | 0 (B)                  | Not done | Not done |
| `modules/finance/host/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `modules/finance/src/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/goals/bindings/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/goals/host/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `modules/goals/src/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/meals/bindings/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/meals/host/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `modules/meals/src/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/meetings/bindings/Cargo.toml`            | 0 (B)                  | Not done | Not done |
| `modules/meetings/host/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/meetings/src/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `modules/memory/host/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/memory/src/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `modules/news/bindings/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/news/host/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/news/reader/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/news/reader/tools/wasm-check/Cargo.toml` | 0 (B)                  | Not done | Not done |
| `modules/news/src/Cargo.toml`                     | 0 (B)                  | Not done | Not done |
| `modules/notes/src/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/notes/tools/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/people/src/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `modules/people/tools/host-json/Cargo.toml`       | 0 (B)                  | Not done | Not done |
| `modules/people/ui/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/scratchpad/bindings/Cargo.toml`          | 0 (B)                  | Not done | Not done |
| `modules/scratchpad/host/Cargo.toml`              | 0 (B)                  | Not done | Not done |
| `modules/scratchpad/src/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/sports/bindings/Cargo.toml`              | 0 (B)                  | Not done | Not done |
| `modules/sports/host/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/sports/src/Cargo.toml`                   | 0 (B)                  | Not done | Not done |
| `modules/tasks/bindings/Cargo.toml`               | 0 (B)                  | Not done | Not done |
| `modules/tasks/src/Cargo.toml`                    | 0 (B)                  | Not done | Not done |
| `modules/tasks/tools/Cargo.toml`                  | 0 (B)                  | Not done | Not done |
| `modules/weather/bindings/Cargo.toml`             | 0 (B)                  | Not done | Not done |
| `modules/weather/host/Cargo.toml`                 | 0 (B)                  | Not done | Not done |
| `modules/weather/src/Cargo.toml`                  | 1 (B); corrected 0 (C) | Not done | Not done |
| `modules/web-research/bindings/Cargo.toml`        | 0 (B)                  | Not done | Not done |
| `modules/web-research/host/Cargo.toml`            | 0 (B)                  | Not done | Not done |
| `modules/web-research/src/Cargo.toml`             | 0 (B)                  | Not done | Not done |
| `modules/wellness/bindings/Cargo.toml`            | 0 (B)                  | Not done | Not done |
| `modules/wellness/host/Cargo.toml`                | 0 (B)                  | Not done | Not done |
| `modules/wellness/src/Cargo.toml`                 | 0 (B)                  | Not done | Not done |

## Other direct commands

| Command                                                                                                                               | Exit | Commit |
| ------------------------------------------------------------------------------------------------------------------------------------- | ---- | ------ |
| `cargo +1.95.0 test --locked --offline --manifest-path modules/weather/src/Cargo.toml --workspace -- --test-threads=1`                | 0    | B      |
| `cargo +1.95.0 build --locked --offline --manifest-path rust-spike/shell/Cargo.toml -p moss-shell-ui --target wasm32-unknown-unknown` | 0    | B      |
| `cargo +1.95.0 build --locked --offline --manifest-path rust-spike/ui/bindgen/Cargo.toml`                                             | 0    | B      |
| `$F76_SCRATCH/target/debug/ui-bindgen $F76_SCRATCH/target/wasm32-unknown-unknown/debug/moss-shell-ui.wasm $F76_SCRATCH/web app`       | 0    | B      |
| `python3 rust-spike/shell/assets/build-assets.py $F76_SCRATCH/web`                                                                    | 0    | B      |
| `python3 rust-spike/module-ui/build-assets.py $F76_SCRATCH/web/module-shared`                                                         | 0    | B      |
| `devports release 5211`                                                                                                               | 0    | B      |
| `cargo +1.95.0 fmt --manifest-path modules/weather/src/Cargo.toml --all --check`                                                      | 0    | C      |
| `bash rust-spike/module-host/tools/host-suite.sh`                                                                                     | 0    | B      |
| `cargo +1.95.0 fmt --manifest-path rust-spike/chat-store/Cargo.toml --all --check`                                                    | 0    | D      |
| `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/chat-store/Cargo.toml --workspace --all-targets -- -D warnings`   | 0    | D      |
| `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/chat-store/Cargo.toml --workspace -- --test-threads=1`              | 0    | D      |

## Disposable database receipts

| Gate argument                                            | Launch | Gate | Wait | Commit / fingerprint                                                                                                   |
| -------------------------------------------------------- | ------ | ---- | ---- | ---------------------------------------------------------------------------------------------------------------------- |
| `test:unit`                                              | 0      | 143  | 1    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:fb9e90807d02021c43fcc00044f15a9c7bda57bd3dc90aa8c35629be09c7756f` |
| `$F76_SCRATCH/focused-units.sh`                          | 0      | 1    | 1    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:fb9e90807d02021c43fcc00044f15a9c7bda57bd3dc90aa8c35629be09c7756f` |
| `$F76_SCRATCH/session-invalidation.sh`                   | 0      | 0    | 0    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:fb9e90807d02021c43fcc00044f15a9c7bda57bd3dc90aa8c35629be09c7756f` |
| `rust-spike/network/tools/gate.sh`                       | 0      | 1    | 1    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:fb9e90807d02021c43fcc00044f15a9c7bda57bd3dc90aa8c35629be09c7756f` |
| `rust-spike/platform/tools/gate.sh`                      | 0      | 1    | 1    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:fb9e90807d02021c43fcc00044f15a9c7bda57bd3dc90aa8c35629be09c7756f` |
| `$F76_SCRATCH/digest-control.sh`                         | 0      | 0    | 0    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:fb9e90807d02021c43fcc00044f15a9c7bda57bd3dc90aa8c35629be09c7756f` |
| `$F76_SCRATCH/network-gate.sh`                           | 0      | 1    | 1    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:bae3c26658041849d1b30c9c50992dd42c9726c92beeb95cd92466656af1311c` |
| `$F76_SCRATCH/isolate-lifestyle.sh`                      | 0      | 0    | 0    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:bae3c26658041849d1b30c9c50992dd42c9726c92beeb95cd92466656af1311c` |
| `$F76_SCRATCH/isolate-connectors.sh`                     | 0      | 0    | 0    | `45a64df71f66765bafc6e23cc64b5585a99e7a10` / `sha256:bae3c26658041849d1b30c9c50992dd42c9726c92beeb95cd92466656af1311c` |
| `rust-spike/module-host/tools/account-contracts-gate.sh` | 0      | 0    | 0    | `e106597538bc5e06b15e928c0750f5fb203276ae` / `sha256:773dc625e1b8497d3fb64d2925b70cb3182855cd4c4b0a140b41c2927ec07b7a` |
| `rust-spike/module-host/tools/transaction-gate.sh`       | 0      | 0    | 0    | `e106597538bc5e06b15e928c0750f5fb203276ae` / `sha256:773dc625e1b8497d3fb64d2925b70cb3182855cd4c4b0a140b41c2927ec07b7a` |
| `$F76_SCRATCH/isolate-publication.sh`                    | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:115ed178475e77206e204e011448dec59ad360cbb519e4409cb1d9655990f193` |
| `test:integration`                                       | 0      | 143  | 1    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:115ed178475e77206e204e011448dec59ad360cbb519e4409cb1d9655990f193` |
| `$F76_SCRATCH/isolate-gateway.sh`                        | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:115ed178475e77206e204e011448dec59ad360cbb519e4409cb1d9655990f193` |
| `test:uat-seed`                                          | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:cb16cd67af28f2a402a99d30b762be419bfcef7626094f1eadbb40962d1b82c5` |
| `test:news-personalization-repository`                   | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:cb16cd67af28f2a402a99d30b762be419bfcef7626094f1eadbb40962d1b82c5` |
| `$F76_SCRATCH/main-session-invalidation.sh`              | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:cb16cd67af28f2a402a99d30b762be419bfcef7626094f1eadbb40962d1b82c5` |
| `test:module-enqueue-options`                            | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:cb16cd67af28f2a402a99d30b762be419bfcef7626094f1eadbb40962d1b82c5` |
| `$F76_SCRATCH/main-host-jobs.sh`                         | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:cb16cd67af28f2a402a99d30b762be419bfcef7626094f1eadbb40962d1b82c5` |
| `test:rust-weather`                                      | 0      | 101  | 1    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:185cedb2f6d0136d5e371fd2adde0487e5e22bd36917f4303d6452309de1fd58` |
| `$F76_SCRATCH/main-digest-startup.sh`                    | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:185cedb2f6d0136d5e371fd2adde0487e5e22bd36917f4303d6452309de1fd58` |
| `$F76_SCRATCH/main-digest-rls.sh`                        | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:1c1ede8f4af11c85c5f11b631a46907a4516a4b2ca2759708e454af6125b4463` |
| `$F76_SCRATCH/weather-host-isolated.sh`                  | 0      | 0    | 0    | `ca2c6ad48ffda690c3971987c1848208bfa8db3b` / `sha256:1c1ede8f4af11c85c5f11b631a46907a4516a4b2ca2759708e454af6125b4463` |
| `$F76_SCRATCH/weather-full-isolated.sh`                  | 0      | 0    | 0    | `f82c01b31590dbef46becaa323724029aac62120` / `sha256:3118d9c82addd473ee24904c70d98bf4cb5d1c618b68a8852e108f0ad97b4592` |

The session-invalidation wrapper requires the gate marker, maps `JS541_PG_URL` to the gate-owned bootstrap URL and runs the exact ignored backup test `import::tests::carried_sessions_end_and_no_lookup_finds_them`. The digest wrapper requires the same marker, maps `JS48_BOOTSTRAP_URL`, `JS48_APP_URL` and `JS48_WORKER_URL` to the corresponding disposable server URLs, selects `DIGEST_CONTROL=rls` and runs exactly `control_without_row_rules_the_second_account_leaks` with `--ignored --exact --nocapture --test-threads=1`. Their full Cargo commands match F71/F74 and the workspace command above, including `--locked --offline`.

## Complete package-script disposition

All 165 registered `test:rust-*` scripts are listed. F71’s three fixture writers and three retired rollback-only commands retain their exclusions; no writer is executed as a check. An ordinary workspace pass supplies no implied script or matrix coverage.

| Command                                       | Exit / disposition                                       | Commit or reason                                                                                           |
| --------------------------------------------- | -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-activity`                     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-app-runtime-routing`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-approvals`                    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-backtrack`                    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-backtrack-live`               | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-briefings`                    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-briefings-live`               | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-briefings-today-proof`        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-browser-live`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-calendar`                     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-calendar-apply-security`      | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-calendar-check`               | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-calendar-review-live`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-calendar-server`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-activity-live`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-archive-live`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-attachments-live`        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-bridge`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-bridge-live`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-followups-live`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-host`                    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-saved`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-saved-live`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-store`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-summary-live`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-voice`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-chat-voice-live`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-click-live`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-commitments`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-commitments-live`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-commitments-screen`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-connectors`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-connectors-live`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-digest-live`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-digest-live-release`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-email`                        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-email-greenmail-live`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-email-live`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-export`                       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-finance`                      | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-finance-live`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-finance-plaid-live`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-finance-ui`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-finance-ui-unit`              | 0                                                        | B                                                                                                          |
| `pnpm test:rust-goals`                        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-goals-live`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-heartbeat-server`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-heartbeat-settings`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-host-jobs`                    | 0 (snapshot S gate wait)                                 | S source; exact underlying command, separate gate receipt above                                            |
| `pnpm test:rust-install-endpoints`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-integrations`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-integrations-live`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-job-retention-live`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-linux-creation`               | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-linux-desktop`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-linux-runtime`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meals`                        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meals-live`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meetings`                     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meetings-companion`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meetings-companion-server`    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meetings-live`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meetings-oracle`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-meetings-oracle-write`        | Excluded                                                 | Writes oracle fixtures; not a check (F64).                                                                 |
| `pnpm test:rust-memory`                       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-memory-index`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-memory-live`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-memory-oracle`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-memory-oracle-write`          | Excluded                                                 | Writes oracle fixtures; not a check (F64).                                                                 |
| `pnpm test:rust-memory-recording`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-module-ai`                    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-module-assembly`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-module-bootstrap`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-module-host`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-module-host-database`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-module-publisher`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-native-bundle`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-news`                         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-news-live`                    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-news-reader`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-notes`                        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-notes-ingest`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-notes-server`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-notifications-server`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-people-large`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-people-server`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-catalog-and-review`    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-catalog-screens`       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-exit-journey`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-install-requests`      | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-install-screens`       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-lifecycle-api`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-lifecycle-screens`     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-local-isolation`       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-local-trust`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-module-policy`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-offline-bundle`        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-registry-api`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-registry-artifacts`    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-revocation-runtime`    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-trust-screens`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase6-update-api`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-app-screens`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-backup`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-backup-screens`        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-docker-export`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-docker-import`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-import-screen`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-instance-service`      | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-key-custody`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-linux-packages`        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-mac-package`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-os-trust`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-pg-bundle`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-restore`               | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-update-feed`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-update-rollback`       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-update-switch`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase7-windows-package`       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-address-takeover`      | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-export-notes`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-export-screen`         | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-first-start-ui`        | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-fixtures`              | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-inventory`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-job-dispositions`      | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-job-schedules`         | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-parity`                | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-pending-jobs`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-pending-jobs-controls` | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-phase8-rehearsal-copy-unit`   | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-rehearsal-unit`        | 0                                                        | B                                                                                                          |
| `pnpm test:rust-phase8-rollback`              | Excluded                                                 | Historical rollback-only workflow retired by the F50 owner ruling; fresh-attempt fencing remains required. |
| `pnpm test:rust-phase8-rollback-after-writes` | Excluded                                                 | Historical rollback-only workflow retired by the F50 owner ruling; fresh-attempt fencing remains required. |
| `pnpm test:rust-phase8-rollback-reconcile`    | Excluded                                                 | Historical rollback-only workflow retired by the F50 owner ruling; fresh-attempt fencing remains required. |
| `pnpm test:rust-phase8-worker-swap`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-plaid-live`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-proactive-feedback`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-proactive-server`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-proactive-settings`           | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-proactive-settings-server`    | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-public-web`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-recording-oracle`             | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-recording-oracle-write`       | Excluded                                                 | Writes oracle fixtures; not a check (F64).                                                                 |
| `pnpm test:rust-scratchpad`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-scratchpad-live`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-sports`                       | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-sports-live`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-standins`                     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-suite-live`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-tasks`                        | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-tasks-jobs`                   | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-tasks-privacy`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-tasks-server`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-tasks-ui`                     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-today-hero-live`              | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-weather`                      | 0 (isolated full-gate wait; original 101 retained above) | E                                                                                                          |
| `pnpm test:rust-weather-live`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-weather-preferences`          | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-web-research`                 | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-web-research-live`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-wellness`                     | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-wellness-fixtures`            | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-wellness-live`                | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |
| `pnpm test:rust-wellness-ui`                  | Not done                                                 | Session boundary; prerequisites or execution not completed.                                                |

### Additional non-package gates

| `--gate` argument                                        | Launch   | Wait     | Commit / disposition                                   |
| -------------------------------------------------------- | -------- | -------- | ------------------------------------------------------ |
| `rust-spike/network/tools/gate.sh`                       | 0        | 1        | B; actual gate exit and fingerprint above              |
| `rust-spike/platform/tools/gate.sh`                      | 0        | 1        | B; actual gate exit and fingerprint above              |
| `rust-spike/module-host/tools/account-contracts-gate.sh` | 0        | 0        | C; actual gate exit and fingerprint above              |
| `rust-spike/module-host/tools/transaction-gate.sh`       | 0        | 0        | C; actual gate exit and fingerprint above              |
| `rust-spike/module-host/tools/people-gate.sh`            | Not done | Not done | Not done; owning prerequisites/execution not completed |
| `test:module-enqueue-options`                            | 0        | 0        | D; actual gate exit and fingerprint above              |

F71’s explicit selector matrices remain **Not done**: separate `CONNECTORS_SUITE=package,registry,mail_probe,db,google_sync,google,imap,refresh,outlook,writes,sync_speed` launches with `CONNECTORS_CONTROLS=all`; separate `MEMORY_SUITE=db,dashboard,recording,reembed,account` launches with `MEMORY_CONTROLS=all`; and `NEWS_SUITE=installed`. The unregistered People gate additionally requires its built component, `JS177_PEOPLE_FUEL=200000000` and unset `JS50_PEOPLE_SUITE`. Linux/macOS/Windows package matrices and ignored owning-gate cases remain Not done unless a specific receipt above names them. F71’s ignored-test disposition audit is historical inventory, not fresh passing evidence.

## Findings, isolated reruns and remaining work

- **Static/fixture prerequisites:** the 21-command static driver exits 0 throughout. The compiled first-start UI regression exits 0 (1 test, two navigation reads); it uses the test’s controlled HTTP fixture, not an installed-system qualification. It sets `CLIENT_TEST_PORT` from `devports claim` and `CLIENT_TEST_WEB=$F76_SCRATCH/web`; the claimed port was released. All 84 Rust format checks completed: 83 pass on B, Weather fails on B and its changed-file formatting correction passes on C. No ancestor safety check was weakened.
- **Native coverage:** root tests pass (312 passed, 3 ignored); Agents 59/0 ignored; App Update 3/0; Chat Store 9/0; Host Jobs 115/61; Integrations 1/0. The separate host suite passes (327 passed, 91 ignored; excludes the Plaid probe). Weather’s separate native module passes all 22 tests with the example address. Ignored tests do not become passes through these totals.
- **Strict Clippy remains red:** Agents exits 101 with `codex.rs:169` collapsible match, `ipc.rs:195` needless return and `runner.rs:528` 9-argument API. Host Jobs on the original input exits 101 with 14 diagnostics across scheduled reads, voice requests, the dispatch API and heartbeat fixtures. Integrations exits 101 with `sort.rs:410` integer comparison and `names.rs:105` boolean simplification; Integrations Host exits 101 with a redundant closure, two large enum variants and an 8-argument API. Agents and both Integrations manifests remain findings, not environment-only passes. The later S snapshot passes Host Jobs strict Clippy (0), superseding its old lint finding without suppressions in F76. Further API/enum/lint cleanup is deferred rather than broadening this gate-report task or adding warning allowances.
- **Untested source note:** `modules/meetings/src/ring_voice.rs:110` uses the same manual age-range shape. Meetings strict Clippy remains **Not done**; this source observation is not a failing test receipt or a reason to change that module in F76.
- **Small fixed failure:** Chat Store’s `voice.rs:89` manual range check fails strict Clippy on C (101). D replaces it with the equivalent inclusive range check, preserving negative/future ages and the inclusive maximum. On D, format, strict Clippy and all 9 native tests exit 0. No new product capability, error or remediation is introduced, so app-map declarations are unchanged.
- **Broad units are incomplete:** the fresh full `test:unit` run was stopped at the session boundary after about 42 minutes (gate 143, wait 1). Before interruption it reported three gateway timing failures, one Wellness settings ordering failure, one connector late-reply failure and two native publication child failures. It has no complete suite totals and is **Not done**. The separate F74 16-file regression completes with 15 files passing, 328 assertions passing and one failing benign-pattern budget assertion (129 ms against 100 ms); Computer/auth fixture ancestry refusals are absent with the safe TMPDIR.
- **Isolated reruns:** fresh disposable gates pass Wellness settings (38/38), connector timeout behavior (5/5), native publication (9/9) and gateway validation (26/26). The gateway run follows stopping this task’s broad unit run and Rust build queue; at its start, the 16-CPU box has load 17.62/29.80/34.97, one other Cargo process and 27 GiB available, compared with load around 45 during earlier contention. This is a quieter run, not an idle-box claim. All original failures remain recorded; no timing budget changed. Those failures do not reproduce in these per-file runs; their precise causes and a full-unit-suite pass are not established.
- **JS-631 follow-up on S:** both touched crates (Backup and Host Jobs) pass format, strict Clippy and native tests. Host Jobs passes 115 native tests with 62 ignored. The full Host Jobs database runner reports 62 selected ignored tests passing (none marked ignored in that execution; the RLS control body returns early unless selected separately), and the exact Backup session-invalidation control also passes on S. The separate digest-startup runner also passes its two selected tests; a fresh exact RLS-removal control passes on S with `DIGEST_CONTROL=rls`. Source identity and runner identity are separate in the follow-up section below.
- **Exact ignored controls:** session invalidation and the standalone digest RLS removal control each pass their exact ignored test on a fresh disposable database (gate/wait 0). The latter is the selected `DIGEST_CONTROL=rls` case, not every digest control or installed restart/release proof.
- **Network gate remains a finding:** its first run exits 1 before assertions because the default server binary is absent under an external target directory. A second fresh gate builds the real server and sets `JS44_SERVER_BIN` and `JS44_WEB`. Host/origin, signed-out and sharing-off checks pass, then `live.ts:289` expects HTTP 200 when enabling sharing and receives 409. The route maps firewall refusals to 409; the failing receipt does not establish the precise refusal reason. No passing isolated rerun establishes an environment-only explanation. Do not close this gate. The port left by the initial pre-finally setup error was explicitly released.
- **Platform gate remains a finding:** with a temporary scratch-target compatibility symlink, its native/ignored database checks reach the real parity harness and fail the complete built-in app-map comparison in `tools/cases.ts`. Rust includes `core.notifications.unavailable` and its retry remediation where the TypeScript expected map does not. Fixing or intentionally projecting that runtime-specific contract needs its own explanation and controls; this task does not delete metadata or weaken the comparison. The gate exits 1 on B; this complete platform gate was not repeated on S, whose changed crates have separate targeted results.
- **Weather package gate:** native tests and the Wasm/component build complete, but the package host compilation exits 101 with 27 type errors. The first reports incompatible `serde_json::Value` identities in `proactive_cards.rs:82`; its dependency source points to the other main snapshot in the shared target. This may be cross-snapshot target contamination, not a product verdict. A fresh host-target rerun passes all 6 package tests (gate/wait 0). A second fresh database runs the complete `pnpm test:rust-weather` path with a separate host target and `WEATHER_GUEST_TARGET_DIR` set to its `guest` subfolder; it passes native tests, component build and all 6 package tests (gate/wait 0). The original 101 is retained as the shared-target environment failure, with both isolated passes and no product-source workaround.
- **Additional database coverage:** UAT seed passes 14 files/35 tests; News repository and module enqueue options each finish with gate/wait 0. The broad integration run was stopped at the session boundary (gate 143, wait 1), without complete totals; it remains **Not done**. Foundation and the full Module Host database gate remain **Not done**.
- **Account contracts and transactions:** both unregistered Module Host gates pass on their own fresh databases (gate/wait 0).

### Scratch wrapper contents

These executable scratch wrappers were passed to `--gate`; each starts with `set -euo pipefail` and refuses unless `JARVIS_GATE_RUN=1`. Environment values below reference gate-owned variables by name, never credentials. The task Cargo launcher adds `nice -n 10` and `-j 4`.

```sh
# session-invalidation.sh
export JS541_PG_URL="$MOSS_BOOTSTRAP_DATABASE_URL"
cargo +1.95.0 test --locked --offline --manifest-path rust-spike/Cargo.toml -p moss-backup --lib import::tests::carried_sessions_end_and_no_lookup_finds_them -- --ignored --exact --nocapture --test-threads=1

# digest-control.sh
export JS48_BOOTSTRAP_URL="$MOSS_BOOTSTRAP_DATABASE_URL"
export JS48_APP_URL="$MOSS_APP_DATABASE_URL"
export JS48_WORKER_URL="$MOSS_WORKER_DATABASE_URL"
export DIGEST_CONTROL=rls
cargo +1.95.0 test --locked --offline --manifest-path rust-spike/host-jobs/Cargo.toml --test digest control_without_row_rules_the_second_account_leaks -- --ignored --exact --nocapture --test-threads=1

# network-gate.sh
export JS44_SERVER_BIN="$CARGO_TARGET_DIR/debug/moss-server"
export JS44_WEB="$F76_SCRATCH/web"
cargo +1.95.0 build --locked --offline --manifest-path rust-spike/shell/Cargo.toml -p moss-server
exec bash rust-spike/network/tools/gate.sh
```

The four isolation wrappers run `pnpm test:unit` with, respectively, `tests/unit/lifestyle-settings-design.test.tsx`, `tests/unit/connectors-extract-deps.test.ts`, `tests/unit/computer-closure-publication-native.test.ts`, and `tests/unit/mcp-gateway-validation.test.ts`. The 16-file wrapper’s exact command is:

```sh
pnpm test:unit tests/unit/computer-signing.test.ts tests/unit/mcp-gateway-validation.test.ts tests/unit/computer-host-recovery.test.ts tests/unit/computer-host.test.ts tests/unit/computer-managed-host.test.ts tests/unit/computer-closure.test.ts tests/unit/computer-receiving-gateway.test.ts tests/unit/computer-lifetime-process.test.ts tests/unit/computer-gateway-process.test.ts tests/unit/computer-watchdog-observe.test.ts tests/unit/computer-auth.test.ts tests/unit/computer-gateway-build.test.ts tests/unit/auth-session-invalidations.test.ts tests/unit/computer-lifetime-startup.test.ts tests/unit/computer-closure-trust.test.ts tests/unit/chat-drawer-surface.test.tsx
```

### Not done

Every **Not done** cell above remains work to run, including most Clippy/native workspace commands, the full `test:unit` completion, `verify:foundation`, the unregistered full People gate, all required connector/memory/installed-News selections, Wasm/real-server/provider and cross-platform/VM/package gates. The source disposition audit of 529 ignored entries in F71 is retained as historical inventory; it was not re-audited or universally executed here. Native host-suite passes never substitute for those owning runners. No VM or production installation was used. This is the authorized one-session partial handoff.

### End-of-run state

Local main is still `b55775175152d6f710dbcb24ff1662336f03ea0a` at the final check. All 13,448 tracked regular files in the source snapshot still match the pinned archive. The task’s build targets, private `/tmp` fixture folder and platform compatibility link are removed. No task gate container or claimed port remains; no VM was started. Fresh read-only Claude round 1 reports no blocker/major findings; its minor provenance and corrected-format-cell notes are addressed, and Meetings’ unrun source pattern is explicitly labelled untested. The final receipt-only update receives the second review before handoff.

## Ledger disposition and limits

The full static/all-live-database row remains **Still open**. Missing commands and required selectors have no passing receipt. F76 closes no tracked ledger item: current-main totals, including the separately merged F73 closure, are **177 tracked, 141 closed, 4 not needed, 32 open**; row 7 is **133 tracked, 110 closed, 4 not needed, 19 open**. The ledger/runbook preserve the merged F73/F75 edits from source snapshot S; F76 adds no closure. The production runbook remains **Partly**. No final installer, cross-platform package, real-provider, physical-device, production migration or fresh VM qualification is claimed.

## Current-main digest merge follow-up

JS-631 merged during this run. The later local-main commit is **S**, `b55775175152d6f710dbcb24ff1662336f03ea0a` (also includes F75 documentation). A complete `git archive --format=tar S` was extracted under `$F76_SCRATCH/current-main`; archive SHA-256 is `f2f183efdaa81d75f3c2b7c265d9324e3b24bf6b2a39d62e1a620999188d9f4a`. The main checkout stays read-only; no second Git worktree is created. Backup and Host Jobs are the touched Rust crates. These commands use that exact snapshot. Existing lockfile dependencies are linked from the task install. No dependency lockfile or database migration changes between A and S; gate preparation therefore uses identical migration sources.

Receipt commit/fingerprint identifies launch checkout D and its setup/docs, **not** the external source snapshot. Each snapshot wrapper prints `SOURCE_COMMIT S`; the archive digest pins the tested source separately.

| Command on source snapshot S                                                                                                                                 | Exit | Runner commit |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- | ------------- |
| `cargo +1.95.0 fmt --manifest-path $F76_SCRATCH/current-main/rust-spike/Cargo.toml -p moss-backup --check`                                                   | 0    | D             |
| `cargo +1.95.0 clippy --locked --offline --manifest-path $F76_SCRATCH/current-main/rust-spike/Cargo.toml -p moss-backup --all-targets -- -D warnings`        | 0    | D             |
| `cargo +1.95.0 test --locked --offline --manifest-path $F76_SCRATCH/current-main/rust-spike/Cargo.toml -p moss-backup -- --test-threads=1`                   | 0    | D             |
| `cargo +1.95.0 fmt --manifest-path $F76_SCRATCH/current-main/rust-spike/host-jobs/Cargo.toml --all --check`                                                  | 0    | D             |
| `cargo +1.95.0 clippy --locked --offline --manifest-path $F76_SCRATCH/current-main/rust-spike/host-jobs/Cargo.toml --workspace --all-targets -- -D warnings` | 0    | D             |
| `cargo +1.95.0 test --locked --offline --manifest-path $F76_SCRATCH/current-main/rust-spike/host-jobs/Cargo.toml --workspace -- --test-threads=1`            | 0    | D             |

The guarded snapshot wrappers change directory to `$F76_SCRATCH/current-main`. `main-session-invalidation.sh` maps `JS541_PG_URL` and repeats the exact Backup ignored test above. `main-host-jobs.sh` executes `pnpm exec tsx rust-spike/host-jobs/tools/gate.ts`, behind `pnpm test:rust-host-jobs`; `main-digest-startup.sh` executes `pnpm exec tsx rust-spike/host-jobs/tools/digest-startup-gate.ts`, behind new `pnpm test:rust-digest-startup`. `main-digest-rls.sh` changes to the same snapshot and repeats the exact `DIGEST_CONTROL=rls` control above on S. Each owns a separate disposable gate; exits/fingerprints are in the receipt table. The original inventory has 165 scripts; S adds digest-startup (166 total), accounted for by this additional runner. Only the exact Host Jobs owning-gate row cites this S execution; all other Not done cells retain their missing coverage.
