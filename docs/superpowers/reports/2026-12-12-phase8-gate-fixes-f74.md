# F74: fixes from the F71 final-gate rerun

JS-632, 2026-12-12. **Partial handoff; the full-gates ledger stays open.**

Base: `e2ffad48368046c08febfe7b1c513c3a679ce5de`, the merged [F71 report](2026-12-12-phase8-final-gates-f71.md). F74 repairs formatting, the portability lock fixture, schedule accounting, digest-control setup and strict Clippy findings. It does not qualify a final installer or authorize a production move. The remaining unit findings and missing UI prerequisites below still prevent a full green rerun.

## Inputs and commands

Commands run from the task worktree (`~/Jarv1s`). `F74_SCRATCH` means the scratch folder in the task brief. Cargo, check and gate commands export `CARGO_TARGET_DIR=$F74_SCRATCH/target`, `TMPDIR=$F74_SCRATCH/tmp`, `JARVIS_GATE_DIR=$F74_SCRATCH/gates`, and `RUSTUP_HOME=$HOME/.rustup`. The focused portability run uses a separate `$F74_SCRATCH/portability-target`. Toolchain 1.95.0 supplies Clippy and rustfmt. Debug information and incremental compilation are disabled; test threads are serial.

A task-local Cargo launcher renames itself before checking process counts, serializes this task's compiles, and waits for at most two other Cargo processes and at least 12 GiB available, as the coordinator exception permits. It invokes `nice -n 10 cargo ... -j 4`. No third-party tool was installed; `pnpm install --frozen-lockfile` installed only declared dependencies.

Database tests, including narrowed unit fixtures, use the repository verify-gate procedure: `scripts/run-gate.sh start --no-sweep --gate <command>`, then `scripts/run-gate.sh wait --follow --log <printed-log>`. Each has a fresh disposable server. No production or live development database was used. No VM or development server was started.

The F71 workspace commands were reused, substituting the indicated manifest:

```sh
cargo +1.95.0 fmt --manifest-path "$manifest" --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path "$manifest" --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path "$manifest" --workspace -j 4 -- --test-threads=1
```

Receipts span formatting and fix commits, rather than one frozen release tree. The proof artifact retains real before/after output. Later report edits do not retroactively qualify an installer.

## Findings and changes

| F71 finding                   | Reproduction before                                                                                                                                | Change                                                                                                                                                                                       | Result after                                                                                                                      |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Repository Prettier backlog   | `pnpm format:check` exited 1                                                                                                                       | Ran the repository formatter on all 27 F71 paths                                                                                                                                             | Exit 0 after formatting                                                                                                           |
| Rust formatting backlog       | The same 84 manifest checks reproduced 64 failures                                                                                                 | Used rustfmt 1.95.0 on the reported files; nested fixture queries needed a second pass                                                                                                       | 84/84 manifest checks exit 0                                                                                                      |
| Portability child readiness   | Focused `process_death_releases_lock_and_wakes_waiter` exited 101, waiting for exact `LOCK_ACQUIRED`                                               | Added the same `--quiet` child test-harness argument F71 kept for supervisor-lock; retained exact readiness matching                                                                         | Focused test exit 0; all six portability library tests pass                                                                       |
| Schedule comparison           | `pnpm test:rust-phase8-job-schedules` exited 1: 22/25 compared and an unlisted Wellness schedule                                                   | Added heartbeat's existing Rust schedule, explained two archived Job Search exclusions and named Wellness's Rust-only schedule                                                               | Exit 0: 23 compared, 2 explicitly excluded, 1 separately checked Rust-only schedule; all 10 mutation controls detect their faults |
| Standalone RLS digest control | Fresh verify-gate database, `DIGEST_CONTROL=rls`, ignored exact control test: exit 101                                                             | The control lacked queue schema setup performed only by the positive sibling test. Both now use the same advisory-locked idempotent queue initializer; control also requires the gate marker | Standalone fresh-database control exit 0 and reaches its second-account leakage assertion                                         |
| Root strict Clippy            | Exact strict workspace command exited 101 on four usefulness-rule warnings; later reruns exposed keystore, safety-core, tasks and backup warnings  | Equivalent range/option operations, redundant-conversion removal, iterator/slice fixes and grouping backup-import destination/tool references                                                | Final result recorded below                                                                                                       |
| Shell strict Clippy           | Exact strict workspace command exited 101, including unused helpers/imports, large response errors, redundant operations and test-module placement | Mechanical fixes; box large internal error responses, group relay request inputs through its existing grant, remove unused UI helpers, move test modules without changing their contents     | Final result recorded below                                                                                                       |

The Prettier baseline ran while the 27-path formatter was being applied: it reported 25 Markdown warnings before reaching the two already-formatted scripts. Thus F74 reproduces the global failure, while the exact original 27-path inventory comes from F71. Formatting-only commits are `23d2ecc8d` and `08f4dfa396db966419e86d1a04f0b84808c47262`, separate from functional/test fixes.

The focused portability reproduction is the F71 test filtered from its workspace command:

```sh
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path rust-spike/portability/Cargo.toml -j 4 file_lock::tests::process_death_releases_lock_and_wakes_waiter -- --exact --nocapture --test-threads=1
```

The schedule checker reads source cron expressions for both parity rows and approved Rust-only rows. Heartbeat runs every five minutes. Job Search's two archived E8-8 schedules remain excluded with mandatory reasons. Wellness's existing daily UTC maintenance wake is part of JS-591; the old app declared that queue without scheduling it. Per-dose enqueue timing is unchanged. New negative controls remove heartbeat, alter Wellness and remove an exclusion reason.

The digest reproduction uses the same environment aliases as the host-jobs gate, populated only inside verify-gate:

```sh
export JS48_BOOTSTRAP_URL="$MOSS_BOOTSTRAP_DATABASE_URL"
export JS48_APP_URL="$MOSS_APP_DATABASE_URL"
export JS48_WORKER_URL="$MOSS_WORKER_DATABASE_URL"
export DIGEST_CONTROL=rls
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path rust-spike/host-jobs/Cargo.toml --test digest -j 4 control_without_row_rules_the_second_account_leaks -- --ignored --exact --nocapture --test-threads=1
```

F71 associated its panic line with `run_one`; the pinned source shows that line was `enqueue_digest`. The fresh database had no queue schema because selecting the ignored control alone skipped the positive test's setup. The repair changes fixture setup only. It retains the fault injection, second-account leakage assertion and row-rule restoration.

Clippy changes preserve HTTP response contents and status codes. The desktop notifier guard remains held on Windows/macOS; Linux's unit-returning call has no binding. No product capability, navigation or settings metadata changes, so the app-map declarations remain unchanged.

## Other reproduced F71 failures

All 16 F71 failing unit files were rerun **individually**, each with `pnpm test:unit <file>`, in a disposable verify-gate environment. Only `tests/unit/chat-drawer-surface.test.tsx` passed alone (25 tests). The other 15 remain findings:

| Unit file under `tests/unit/`        | Isolated result                                                                     |
| ------------------------------------ | ----------------------------------------------------------------------------------- |
| `computer-signing.test.ts`           | Exit 1; 52 failures, unsafe ancestor refusal                                        |
| `mcp-gateway-validation.test.ts`     | Exit 1; four failed assertions, including benign pattern rejection and queue timing |
| `computer-host-recovery.test.ts`     | Exit 1                                                                              |
| `computer-host.test.ts`              | Exit 1                                                                              |
| `computer-managed-host.test.ts`      | Exit 1                                                                              |
| `computer-closure.test.ts`           | Exit 1                                                                              |
| `computer-receiving-gateway.test.ts` | Exit 1                                                                              |
| `computer-lifetime-process.test.ts`  | Exit 1                                                                              |
| `computer-gateway-process.test.ts`   | Exit 1                                                                              |
| `computer-watchdog-observe.test.ts`  | Exit 1                                                                              |
| `computer-auth.test.ts`              | Exit 1                                                                              |
| `computer-gateway-build.test.ts`     | Exit 1                                                                              |
| `auth-session-invalidations.test.ts` | Exit 1                                                                              |
| `computer-lifetime-startup.test.ts`  | Exit 1                                                                              |
| `computer-closure-trust.test.ts`     | Exit 1                                                                              |

The Computer fixtures reject this task's group-writable scratch ancestry. The guard explicitly walks all ancestors and allows writable ancestors only when root-owned and sticky. Auth fixtures also encounter Computer IPC setup refusal. This explains the environment obstacle; it does **not** turn these runs into passes. Shared parent permissions were not changed and the trust check was not weakened. A private user namespace was unavailable, so no task-local mount workaround was used.

The pattern worker has a 100 ms invocation budget. This run rejected benign patterns and exceeded one 250 ms queue assertion. No evidence establishes that changing the budget is correct; the finding remains open rather than being dismissed as a load flake.

`pnpm test:rust-phase8-first-start-ui` again exits 1 before browser startup because `CLIENT_TEST_PORT` and `CLIENT_TEST_WEB` are missing. A compiled web build and claimed port are required. No browser/page/screenshot success is claimed.

## Validation

| Command                                               | Exit | Evidence                                                                  |
| ----------------------------------------------------- | ---- | ------------------------------------------------------------------------- |
| `pnpm lint`                                           | 0    | Repeated after source fixes                                               |
| `pnpm format:check`                                   | 0    | Global check after final report formatting                                |
| `pnpm check:file-size`                                | 0    | Completed in F74                                                          |
| `pnpm typecheck`                                      | 0    | Completed in F74                                                          |
| `pnpm test:rust-phase8-job-schedules`                 | 0    | 23 comparisons, 2 explained exclusions, 1 Rust-only schedule, 10 controls |
| `pnpm test:rust-phase8-rehearsal-unit`                | 0    | 78 passing tests, repeated after source fixes                             |
| rustfmt on the F71 84-manifest inventory              | 0    | 84/84 pass after corrections                                              |
| Root strict workspace Clippy                          | 0    | Full locked/offline, all targets, warnings denied                         |
| Shell strict workspace Clippy                         | 0    | Full locked/offline, all targets, warnings denied                         |
| Root workspace tests                                  | 0    | 312 pass, 3 ignored                                                       |
| Shell workspace tests                                 | 0    | 268 pass, 10 ignored                                                      |
| Portability library tests                             | 0    | 6 pass; focused lock test also passes                                     |
| Standalone `DIGEST_CONTROL=rls` test                  | 0    | Fresh verify-gate database                                                |
| Full `pnpm test:rust-host-jobs`, `DIGEST_CONTROL=rls` | 0    | Fresh verify-gate database; ordinary tests and negative control pass      |

Shell Clippy still prints capped dependency warnings from the Meetings and Memory host dependency graph; the strict workspace command itself exits 0. This does not establish strict Clippy success for those dependencies' own workspaces. Root tests do not opt into ignored database tests; the separate host-jobs gate supplies that database evidence.

## Not done / not proven

- The 15 individually failing unit suites above remain unresolved. A full unit/foundation/integration rerun is not green.
- First-start browser proof and its build prerequisites are not completed.
- Tests/Clippy for every formatting-only workspace among F71's 84 manifests were not run. Formatting checks alone do not prove runtime behavior.
- Installed/VM, cross-platform and final-installer qualification were not repeated. F71's interrupted or unrun gates remain unproven.
- The full-gates ledger row remains **Still open**. Its note points here; a fresh full rerun is still required.
