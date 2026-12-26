# F54: calendar agent jobs on the moved app (partial)

JS-611, 2026-12-12. **One of the three assigned proof limits is closed:** morning
briefing plan creation, reservation and automatic dispatch. Calendar monitor
model-created changes and the original F27 reservation timeout remain open.
Runbook row 7 stays **Partly**. This report authorizes no production move.

## Timeout diagnosis first

Before booting a guest, the retained F27 evidence was inspected and the native
Calendar and Briefings tests ran. F27's retry error is `briefing reserved no plan`,
raised by the 240-second polling loop in its private `guest_run.py`. Its result
archive and proof recipe retain that traceback and `proven: false`, but no
timed-out briefing run, source metadata or corresponding queue diagnostic. The
F27 disposable guest disk is gone. `apply-detail.jsonl` and `apply-status.json`
instead describe the earlier completed apply job and its pending operation;
they do not identify the retry's cause. The current `_run_briefing` and
`_plan_reserved` helpers match F27's retained versions exactly.

The host suites passed without establishing a runtime bug. On the disposable
moved installation, the original helper then successfully reserved a plan and
automatically dispatched apply. A second trigger after the first result control
also reserved a plan and completed both jobs. Each attempt now retains its run
metadata, queue state and provider/model receipt window. These observations do
**not** reproduce or diagnose the historical timeout, whose original diagnostic
state remains missing. No timeout cause or timeout failing-control pass is claimed.
No runtime code changed.

## Moved morning briefing proof

One task-owned 5 GB guest ran the existing installed 7.0.0 server from a checked
copy of F14's synthetic moved installation. Both F14 disks and the guest key
were copied before boot; neither original was booted. The configured management
MAC was preserved. Boot waited for the 17 GB available-memory floor and allowed
VM count, and a 12 GB guard remained active. The guest clock was synchronized.
Preloaded Docker images and `PHASE7_DOCKER_OFFLINE=1` were used; the guest compiled
nothing. Initial and final external TCP/DNS probes all failed. No production
instance, real provider or live development database was used.

The task copied F32's runners and F27's local Google/Outlook peer binaries into
`<F54_SCRATCH>` without editing the originals, and staged the committed parity and
rehearsal helpers from `~/Jarv1s`. The app's guest port was reserved before peer
startup; peer ports were claimed. The fixture connected only a synthetic Google
calendar account, configured a synthetic model peer, enabled Calendar planning
and automatic writeback, and planted a fresh prep-needed source event **at the
provider**. It then synced that event, created a manual morning briefing definition
and invoked its real run route. No plan, block, reservation, apply item or
completed job was planted. The saved composition has `planContext: null` and
no `day_plan` gap before the same run saves its new `dayPlanAuto` plan ID.

| Observation                 | Actual result                                                                                                                                                                                                                          |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Morning briefing run        | `35124db7-22f8-4814-b39b-52aaeac181a9`, succeeded after one model chat request.                                                                                                                                                        |
| Automatic reservation       | Saved `dayPlanAuto` names operation `132e28c9-ac42-4509-901d-e5843888bc49`.                                                                                                                                                            |
| Automatic apply dispatch    | Worker run `b9123659-af37-4945-8ef6-8e4701235aad` completed; its payload names the exact briefing run and operation.                                                                                                                   |
| Persisted effect            | Operation read reports an applied item, written calendar mirror and mirrored block.                                                                                                                                                    |
| Independent provider effect | Exactly one matching peer-held event, `jap9q7grmll3e7ssh4s5n8damd1jhevjv3q`, and one creation POST with HTTP 200 in this run's window.                                                                                                 |
| Own wrong-result control    | Set this operation's item outcome to pending. The same completed-run predicate, including the exact provider event ID, saved briefing reservation and dispatch linkage, changes from 1 to 0; the same judge changes from pass to fail. |

This closes the morning briefing proof limit left by F32's planted reservation.
It does not add a runtime job kind to the already-proven 65/68 subtotal. The
second trigger is diagnostic evidence only, not another counted proof pair.

## Calendar monitor boundary

The current Rust `modules/connectors/src/monitors.rs` Calendar branch reads
Calendar context and saves health status with `planned: 0` and `created: 0`.
It has no model invocation or provider-write step. The legacy TypeScript
`packages/connectors/src/monitor-jobs.ts` agrees: `runCalendarMonitor` explicitly
defines v1 as a health signal only and persists the same zero counts.

Installed monitor run `97a42d7d-9230-41d0-b04a-41c4dcafc762` completed with the
synthetic model configured and a fresh prep-needed event at the live peer. Its
window contains one provider read, zero model chat requests and zero calendar
writes. Its healthy zero-count preference passed; deleting that preference made
the same health checker fail. That narrower control proves health behavior only.
No model-created change, provider-write receipt or corresponding wrong-result
control is claimed. Adding automatic monitor writes would add behavior beyond
both implementations; the ledger row remains open for an explicit scope
disposition or a separately specified implementation.

## Checks, evidence and cleanup

- `pnpm test:rust-phase8-rehearsal-unit`: **71 passed**, in
  `<F54_SCRATCH>/rehearsal-unit.log`.
- Locked, offline Rust 1.95.0: **70 passed**. `calendar-host-tests.log` records
  **27** auto-plan/execution tests; `briefings-host-tests.log` records **36**
  auto-plan/follow-through/morning tests; `connectors-host-tests.log` records
  **7** monitor tests. No Rust test source changed.
- `original-result.json` holds the briefing's exact predicate, passing result,
  failing mutation control, operation read, dispatch and provider/model receipts.
  `original-diagnostic.json` and `retry-diagnostic.json` retain both attempts;
  `runner-identity.json` records the comparison with F27's helpers.
- `monitor-result.json` records the narrower installed health pair and zero
  model/write observations. These files are under `<F54_SCRATCH>`, the scratch
  directory named in the task brief, outside commits.
- `server-copy-check.log` and `client-copy-check.log` record successful image
  checks before boot. `server/boot-probe.json` and `seal-final.json` record the
  failed external probes. `cleanup.json` records the stopped guest and removal
  of both disposable disks, copied key, host port reservation and build target;
  `cleanup-guest.json` records stopped peers/service and released app port.
- Host tests exercise the current checkout; the live proof reuses the existing
  F14 installed package. This does not qualify a newly built final installer.
  The retained private runners and F14 fixture are required to reproduce the
  run; the committed helpers alone are not a standalone fixture.
- The report passes the project's existing Prettier check; `git diff --check`
  passes. No JavaScript or TypeScript was added. No product behavior changed,
  so no app-map declaration changed.

## Not done

- Calendar monitor model-created changes and their own provider/control pair.
- Reproduction or recovered diagnostic state identifying the original F27
  reservation timeout, with its own failing control.

The ledger closes only the morning briefing row. Row 7 reaches **133 tracked,
99 closed, 3 not needed and 31 open**; the full ledger reaches **176 tracked,
110 closed, 3 not needed and 63 open**. The runtime subtotal remains **65/68**.
