# F85h: final-commit module gate receipts

JS-653, 2026-12-13. **Partial evidence: 4 named commands passed, 2 failed and reproduced alone, and 10 remain Not run.** The full-gates row remains open. No source, ledger or runbook change is made here.

## Tested source and isolation

- Tested commit: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. The task worktree was temporarily detached at that pin. The task branch was restored after all gate executions, before adding this report. These receipts qualify the pin, not the later report commit or intervening source changes.
- Every database attempt used `.claude/skills/verify-gate/SKILL.md`: `scripts/run-gate.sh start --no-sweep --gate <selection>`, then `scripts/run-gate.sh wait --follow --log <receipt>`. Each attempt owned a fresh disposable pgvector server. Exit codes below are the terminal `### FINAL rc=`, not a pipeline or queue-launcher exit.
- All eight completed gate receipts record a clean tree, the pin above, and fingerprint `sha256:05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`. Node was `v22.22.2`, pnpm `10.6.2` and PostgreSQL `17.12`. No previous shard result is reused.
- `$F85H_SCRATCH` means the task-assigned scratch folder. Cargo registry cache, targets, temporary files and receipts were task-owned there. Rust used the full 1.95.0 toolchain under `$HOME/.rustup`. Cargo ran locked/offline at nice 10 with four build jobs and `RUST_TEST_THREADS=1`. A renamed admission launcher serialized task-owned Cargo commands and checked at most two other exact Cargo processes and at least 12 GiB available, using the coordinator exception. Guest/component-encoder targets were separated from host targets. The launcher retained each admission reading locally.
- Both digest variants used a task-owned container of the already-declared GreenMail image, with claimed ports passed through `GREENMAIL_IMAP_PORT` and `GREENMAIL_SMTP_PORT` to the Cargo fixture launches. No real account or external provider was used. No production or live development database, VM or physical device was touched.
- The queue stopped launching further selections at the session boundary. The active Email command was allowed to finish normally. No named gate was terminated to manufacture this partial result.

## Setup and required check

| Command                                    | Exit | Result                                        |
| ------------------------------------------ | ---- | --------------------------------------------- |
| `pnpm install --frozen-lockfile --offline` | 0    | Installed only existing lockfile dependencies |
| `pnpm build:app-map`                       | 0    | Built before database gates                   |
| `pnpm test:rust-phase8-rehearsal-unit`     | 0    | 78 tests passed on the pin                    |

## Named command inventory

Rust totals are **passed / failed / ignored**, summed over printed test binaries and doctests, including prerequisites. They are not unique-case totals. Filtered cases are not passes. Receipt suffixes identify the retained task-owned logs and proof excerpts. A successful prerequisite does not qualify an unrun command.

| Command                               | Receipt  | Exit | Printed totals or disposition                                    |
| ------------------------------------- | -------- | ---- | ---------------------------------------------------------------- |
| `pnpm test:rust-commitments-live`     | `JG0Acw` | 101  | Rust 0 / 1 / 0; declined firewall approval                       |
| `pnpm test:rust-commitments-screen`   | `cTVA6r` | 101  | Rust 0 / 1 / 0; declined firewall approval before browser checks |
| `pnpm test:rust-connectors-live`      | `SZ5GHx` | 0    | Rust 1 / 0 / 0                                                   |
| `pnpm test:rust-digest-live`          | `WozAxb` | 0    | Rust 1 / 0 / 0                                                   |
| `pnpm test:rust-digest-live-release`  | `NxHkSL` | 0    | Rust 1 / 0 / 0; optimized release-proof server                   |
| `pnpm test:rust-email`                | `7J8FQb` | 0    | Rust 83 / 0 / 0; 20 route comparisons passed                     |
| `pnpm test:rust-email-greenmail-live` | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-email-live`           | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-finance`              | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-finance-live`         | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-finance-ui`           | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-goals`                | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-goals-live`           | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-heartbeat-server`     | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-install-endpoints`    | —        | —    | **Not run:** session boundary; no exit or totals                 |
| `pnpm test:rust-job-retention-live`   | —        | —    | **Not run:** session boundary; no exit or totals                 |

## Isolated reruns and failure cause

Each failed named command selects only `installed_commitments_package_serves_routes_from_the_real_server`. Its full named rerun therefore reruns that single failed test alone, with the same source and a new disposable database. Only one task-owned Cargo command ran at a time; this does not claim the shared box was idle.

| Isolated selection                  | Receipt  | Exit | Rust totals |
| ----------------------------------- | -------- | ---- | ----------- |
| `pnpm test:rust-commitments-live`   | `73zrIi` | 101  | 0 / 1 / 0   |
| `pnpm test:rust-commitments-screen` | `OOc3eW` | 101  | 0 / 1 / 0   |

All four failures panic at `rust-spike/module-host/tests/commitments_server.rs:348`. The authenticated sharing request returns HTTP **409**, `sharing: false`, code `app_firewall_refused`, reason `declined`; the assertion expects HTTP **200** and `sharing: true`. The owning firewall helper supplies scripted approval only in GitHub Actions; these local attempts did not supply it. The screen variant builds its real assets but stops before its browser checks. These runs establish a local approval-environment failure, not a rendered-screen result or a demonstrated product regression. No assertion, deadline or source was changed to obtain a pass. No failure was a time-budget assertion, and no load-only failure became green alone.

## Skipped

None of the 16 assigned commands was classified as requiring a real account/provider, Mac, VM or device. The ten commands below are **Not run**, not skipped or passed.

## Not run / Not done

Fresh builds, package checks and serialized gate attempts exhausted this session's inventory budget. Under the brief's partial-report exception, no further command was launched after Email. There is no result for:

- `pnpm test:rust-email-greenmail-live`
- `pnpm test:rust-email-live`
- `pnpm test:rust-finance`
- `pnpm test:rust-finance-live`
- `pnpm test:rust-finance-ui`
- `pnpm test:rust-goals`
- `pnpm test:rust-goals-live`
- `pnpm test:rust-heartbeat-server`
- `pnpm test:rust-install-endpoints`
- `pnpm test:rust-job-retention-live`

This report does not establish a complete green static/live suite, installed-application qualification, an independent rendered-page proof, real OS approval, external-provider/account behavior, Mac, VM or physical-device acceptance, or CI qualification. The coordinator must retain both reproduced failures and the ten missing named receipts when folding this shard into the ledger.

## Cleanup and report checks

All eight gate attempts reached terminal sentinels and recorded removal of their disposable database containers. The task-owned GreenMail container was stopped, its two claimed ports released, and all task-owned Cargo target folders deleted. The source tree matched the pin and remained clean after execution. No VM or task browser was started. The task branch is restored; this change adds only this report.

The report is checked with Prettier and `git diff --check`. The required rehearsal result is recorded above. The proof artifact contains current command output and a Not proven list, outside the commit. Independent read-only review is recorded on the report commit before ready. This partial report neither updates the ledger/runbook nor authorizes a production move.
