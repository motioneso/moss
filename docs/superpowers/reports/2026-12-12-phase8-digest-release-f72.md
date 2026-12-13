# F72: imported digest release and Windows update rows

JS-630, 2026-12-12. **Partial result: the two Windows update rows close in debug scope;
automatic imported digest release remains open and unfixed.** This uses the brief's
one-session partial-result allowance. It does not approve a production move or accept
history-only digest import as the intended design. No product behavior changed.

## Windows update dispositions

Ben's JS-630 brief rules that **debug-build rows count**, and explicitly directs closing
these two ledger rows from [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications)
without a new VM run. F39's earlier release-build condition is superseded for these rows.

| Windows row                      | F39 positive / fresh recovery prefixes | Own failing control                  |
| -------------------------------- | -------------------------------------- | ------------------------------------ |
| `job:host:system.upgrade-check`  | `b117b4ac-b25` / `2131f599-86b`        | Delete the saved signed-feed release |
| `job:host:system.upgrade-notify` | `121ab96e-3de` / `1eb6609e-c21`        | Delete the saved update notice       |

F39 records native MSVC, same-source debug-package completed jobs, saved effects,
wrong-result failures while the original jobs remain completed, and fresh completed
recovery jobs. The notice also suppresses duplicates. These are inherited observations,
not new F72 Windows executions. They qualify update metadata checking and notices,
not payload download, installation, a new final release build or installer behavior.

Only these two rows change closure state. The [F43 ledger](2026-12-12-phase8-row7-ledger-f43.md)
becomes **177 tracked, 139 closed, 4 not needed, 34 open**; Windows becomes
**38 tracked, 31 closed, 7 open**. Row 7 remains **133 tracked, 108 closed,
4 not needed, 21 open**. The cumulative Windows checklist becomes **116 pass,
0 fail, 2 accepted incomplete of 118**, or **118/0/2 of 120** including inherited
diagnostics. These are disposition totals across builds, not a fresh suite pass.

## Digest import diagnosis

Current source was inspected in this task's checkout of `~/Jarv1s`:

- `rust-spike/backup/data/phase8-classification.json` lists
  `notifications.digest.compose` with an empty `rust` array.
- `rust-spike/backup/src/import/pending.rs`, `Classification::shipped` and `decide`,
  interpret that as no Rust kind. The history return happens before state, receipt,
  owner or idempotence decisions. The schedule mapper also retains an unmapped kind
  as visible history. Import records alone do not enqueue jobs.
- `rust-spike/host-jobs/src/lib.rs` already declares the real host digest kind, and
  `digest_job.rs` implements its handler and preference-based schedule. Therefore
  an empty mapping does not establish that digest functionality is absent.
- `rust-spike/platform/jobs/src/import.rs`, `release_ready`, releases only ready
  records using their source IDs for deduplication. Its only direct caller found
  in the current Rust source is the `pending_jobs_fixture` example; no production
  server caller was found.
- `rust-spike/shell/app/src/shell_routes.rs` calls `digest_mail::reconcile` when an
  authenticated user reads the shell. That helper creates a schedule from the saved
  preference. It does not release an imported job. Opening the app is not evidence
  that activation automatically released an old job without a manual step.

The [phase 8 plan, pending-work contract](../plans/2026-12-03-rust-phase8-plan.md)
says known kinds map to Rust kinds, while unknown kinds remain history. The
[data/install rules, Jobs and side effects](../specs/2026-11-06-rust-port-data-and-install-rules.md#jobs-and-side-effects)
require per-source-job identity, preservation of schedule timezones/retry identity,
receipt suppression, and reconciliation of uncertain non-idempotent work. Their
history exception is for unknown jobs; no digest-specific history-only disposition
was found there or in the production runbook. F27b and
[F56](2026-12-12-phase8-outbound-fresh-move-f56.md) record the current limitation,
not an owner acceptance of it. This task does **not** turn that limitation into an
approved design exception.

Changing only the classification would be insufficient: the real activation/startup
path must hand safe work to the queue, keep uncertain sends held, suppress completed
work, and avoid introducing a second per-owner digest schedule beside preference
reconciliation. Those assembled-path changes and controls were not completed in
this session; no partial runtime change is shipped.

## Checks and execution limits

This session collected **source diagnosis only** for digest import. The planned
host mapping/release diagnostic did not run: the required zero-Cargo clearance
remained occupied by other work. The queued runner was stopped before any task-owned
build or Docker fixture started. No activation, worker effect, failing live control
or passing-after-fix result is claimed.

| Check                                                                            | Result                                                                                                                                                                         |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `pnpm test:rust-phase8-rehearsal-unit`                                           | **Pass: 78 tests.**                                                                                                                                                            |
| Ledger scope, arithmetic and relative links                                      | **Pass.** Exactly the three assigned requirement rows and Windows subtotal changed; totals match the runbook.                                                                  |
| New F72 report, Prettier                                                         | **Pass**, using the repository's existing formatter.                                                                                                                           |
| Rust 1.95.0 rustfmt, inspected `backup/src/import/pending.rs`                    | **Pass.**                                                                                                                                                                      |
| `cargo +1.95.0 fmt --manifest-path rust-spike/Cargo.toml -p moss-backup --check` | **Fail: existing formatting differences** in untouched `docker-import-fixture.rs`, `import/mod.rs`, `import/tests.rs`, `reconcile.rs` and `takeover.rs`. No Rust file changed. |
| Backup crate tests and Clippy                                                    | **Not run:** no permitted compile slot became available during this session.                                                                                                   |

No Rust, JavaScript or TypeScript source changed. This is a docs-only partial
result, not a claim that the brief's full verification gate passed. No VM, dev
server or Docker fixture was started; no target folder was created. The proof
artifact contains this work's command output and the inherited Windows evidence
references. The first read-only Claude review found no blockers or majors; the
final report is reviewed separately before handoff.

## Not done

- The requested backup crate tests and Clippy, and the planned fresh host diagnostic.
- A failing-before/passing-after regression and a runtime fix for digest import.
- Real activation automatically releasing a never-started imported digest, with a
  failing release control and a completed worker effect, without a manual enqueue
  or app-open scheduling step.
- Fresh end-to-end controls for uncertain/completed digest suppression and schedule
  deduplication on the fixed activation path.
- Any new Windows execution, release-build qualification, payload update installation,
  real-provider mail, production data or approval to move production.
