# F54: calendar agent jobs on the moved app (partial)

JS-611, 2026-12-12. **The three assigned proof limits remain open.** Runbook
row 7 stays **Partly**. This report authorizes no production move.

## Host-first findings

The retained F27 retry error is `briefing reserved no plan`, raised by the
240-second polling loop in its private `guest_run.py`. Its result archive contains
that traceback and `proven: false`, but no timed-out briefing run, source metadata
or corresponding queue diagnostic. The F27 disposable guest disk is gone.
`apply-detail.jsonl` and `apply-status.json` instead describe the earlier completed
apply job and its pending operation; they do not identify the retry's cause.
The current `_run_briefing` and `_plan_reserved` helpers match F27's retained
versions exactly. The original timeout is **not diagnosed** by these findings.

Calendar's native auto-plan and execution suites pass **27 tests**. Briefings'
auto-plan, follow-through and morning suites pass **36 tests**. These exercise
in-memory hosts; they do not reproduce the installed reservation timeout.
No runtime bug was established or changed by these checks.

## Calendar monitor boundary

The current Rust `modules/connectors/src/monitors.rs` Calendar branch reads
Calendar context and saves health status with `planned: 0` and `created: 0`.
It has no model invocation or provider-write step. The legacy TypeScript
`packages/connectors/src/monitor-jobs.ts` agrees: `runCalendarMonitor` explicitly
defines v1 as a health signal only and persists the same zero counts.
The existing seven native monitor tests pass; they prove health behavior, not
model-created changes. No model-created calendar change, provider-write receipt
or wrong-result control is claimed. Adding automatic monitor writes would add
behavior beyond both implementations; this report does not invent it to obtain
a proof pass. The ledger row remains open for an explicit scope disposition or
a separately specified implementation.

## Checks and evidence

- `pnpm test:rust-phase8-rehearsal-unit`: **71 passed**.
- Locked, offline Rust 1.95.0 checks: **70 passed**, no failures, covering the
  native suites named above. No Rust test source changed.
- The task-owned copies of both F14 disks passed `qemu-img check` before any boot.
- Private scripts, logs and results are retained only under `<F54_SCRATCH>`, the
  scratch directory named in the task brief. The source runners were copied
  from F32/F27 and originals were not edited. Work is in the task worktree of
  `~/Jarv1s`. No JavaScript or TypeScript was added.

## Not done

- Calendar monitor model-created changes and their own provider/control pair.
- Morning briefing plan creation, reservation, automatic apply and provider/control
  pair on the disposable moved installation.
- Reproduction or recovered diagnostic state identifying the original F27
  reservation timeout, with its own failing control.

No product behavior changed, so no app-map declaration changed. Runtime job
counts and evidence-closure counts are unchanged by this source audit.
