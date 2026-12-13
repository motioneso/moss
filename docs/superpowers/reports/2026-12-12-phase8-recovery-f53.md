# F53: scheduled-read recovery branch and account controls

JS-610, 2026-12-12. **Closes “Scheduled-read recovery, every lease/retry and
cross-account case” in the stated host-test and disposable installed Linux scope.**
This completes the specific missing cases in [F52](2026-12-12-phase8-recovery-f52.md).
Row 7 remains **Partly: 133 tracked, 98 closed, 3 not needed, 32 open**.
The full ledger becomes **176 tracked, 109 closed, 3 not needed, 64 open**;
the runtime subtotal stays **65/68**. No other ledger requirement closes.
This does not authorize a production move or qualify a final installer.

## Execution boundary

F52's scripts were read and copied into `<F53_SCRATCH>`, then extended there;
the originals were not edited. Both prescribed F14 server/client disks were
copied, byte-compared and checked with `qemu-img check` before boot. Only the
server copy booted: one disposable 5 GiB Linux guest, its configured management
MAC, restricted networking and preloaded images with `PHASE7_DOCKER_OFFLINE=1`.
The guest clock was synchronized at boot. External TCP/DNS probes failed before
and after the proofs. A memory guard preserved the 12 GiB reserve without an
interruption. Neither production nor the live development database was used.

The guest reused F14's installed 7.0.0 server, PostgreSQL and real job runners.
It used synthetic accounts/tasks and a local model peer. No guest Cargo build or
new host binary installation occurred. **The two code fixes below are proven by
host tests; this is not an installed proof of those fixes.** The existing
installed runtime still exercised its normal row security.

Host database tests used `scripts/run-gate.sh` and a fresh disposable PostgreSQL
container. A scratch Cargo shim scoped `test:rust-host-jobs` to the
`scheduled_read` integration target, serial tests and the named mutation runs;
it did not run the entire host-jobs gate. All Cargo builds used a scratch target,
`nice -n 10`, four build jobs, and waited for zero other Cargo processes and at
least 12 GiB available memory. Pure Rust tests selected the scheduled-read/report
modules. A VM adds no coverage to injected source-error classification, direct
renewal-token calls, concurrent late completion, or individual handler guard
removal, so those ran on the host.

## Branches and independent failing controls

All installed result controls operate on real saved rows or actual held work.
Changing a saved result tests the judge's sensitivity; it does not demonstrate
removal of the installed handler. Host mutations below provide that separate
protection-removal evidence. Each named host mutant compiled, ran exactly its
selected test, and failed the expected assertion; compilation failures were not
counted. The original source bytes were restored before the full green rerun.

| Branch                   | Where and observed result                                                                                                                                                                                                                                                                    | Control that failed                                                                                                               |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Temporary source failure | Host: retryable source failure returns a queue error, enters `retry_pending`, saves no report, and dispatches the stable recovery. Attempt two succeeds with one report. Lasting failure reports immediately without that retry.                                                             | Disable first-attempt retry admission (`source-retry`).                                                                           |
| Lost follow-up           | Host and installed: remove the real notification queue row; matching bookkeeping restores one follow-up and terminal report. Another wake adds no duplicate.                                                                                                                                 | Host bypasses `owed()` redispatch (`lost-followup`); installed missing-row judge fails before the wake.                           |
| Exhausted recovery       | Host: a failed matching recovery queue row yields exactly the interruption text and terminal occurrence, with no duplicate on replay. Installed: the real second model call waits; its lease expires before release, saves no report, and matching bookkeeping posts the exact interruption. | Host looks for the wrong queue state (`exhaustion`); installed held retry has no terminal report and fails the same result judge. |
| Deadline                 | Installed, separately for first read and recovery: expired recurring deadline ends the reminder, records the expired run and makes no model call or report; recovery is terminal.                                                                                                            | For each path, change saved reminder state back to queued: `endedCorrectly` fails; restore passes.                                |
| Destination              | Installed, separately for first read and recovery: a non-main destination ends failed, with no model call or report; recovery is terminal.                                                                                                                                                   | Each path's saved-state corruption fails `endedCorrectly`; restore passes.                                                        |
| Repeating change         | Host and installed: first read records a quiet baseline, unchanged stays quiet, actual task API change to done produces one correct report, a new observation key and reset failure streak.                                                                                                  | Host reverses the change/quiet decision (`repeat-change`); installed wrong saved status text fails then restores.                 |
| Repeating failure        | Host and installed: consecutive source failures one/two are quiet, three posts exact failure text, four is quiet; streak reaches four.                                                                                                                                                       | Host moves the notification threshold from three to four (`repeat-failure`); installed wrong failure text fails then restores.    |
| Stale renewal token      | Host direct API: the current live token renews; a different token cannot renew.                                                                                                                                                                                                              | Remove token validation at both the read and update fences (`stale-renewal`).                                                     |
| Expired renewal token    | Host direct API: an expired attempt cannot renew, while a current live attempt can.                                                                                                                                                                                                          | Remove the lease expiry read/update fences (`expired-renewal`).                                                                   |
| Late first attempt       | Host concurrency without row security: hold attempt one, expire it, complete recovery attempt two, then release attempt one. One original report body, one notification, two admitted attempts and only one model call remain.                                                               | Remove the attempt and terminal-load fences (`late-first`): the late run invokes the model again and the named assertion fails.   |

The installed run also reran F52's eight bounded cases: foreign initial admission,
automatic lease extension, live and stale wakes, foreign bookkeeping, causal
held/released recovery, source/report isolation and report-content replay. Its
combined summary contains **16 passing cases**, each with a failing control and
restored result. The first ten cases and the remaining six were executed in two
stages on the same guest after fixing driver setup errors; this is not a claim
of one uninterrupted full-script run. Two additional source/report controls below
were then executed separately before shutdown.

SQL supplied attempt expiry and failure fixtures, non-main destinations,
deadlines, repeating terms and due-time advancement. Reminder term/result edits
used an exclusive table lock and temporarily disabled the reminder update trigger
inside that transaction, restoring it before commit. Workers ran with the
protection active. This proves handling of those saved inputs, not API acceptance
of forbidden edits or natural elapsed repeating intervals. The source-failure
retry classifier and failed-queue exhaustion branch are host proofs; the guest
exhaustion proof uses an actual admitted second attempt and expired lease.

## Cross-account protection matrix

The six new host tests intentionally use an unscoped connection so row security
cannot hide a missing application guard. Each foreign call has a positive owner
contrast and a named removal control. Direct recovery and bookkeeping share the
same source fences; that mutation was run separately through each entry. Where
both reminder and operation
owner fences protect the same entry, its control removes both together; this is
entry-path coverage, not a claim that each redundant line was mutated alone.

| Protection             | Passing observation                                                                                                                                    | Removal control for this entry                                                                                  |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| Initial read           | Foreign read leaves ready/count-zero, no source call/report; owner succeeds.                                                                           | `foreign-read`: remove reminder and operation owner fences.                                                     |
| Direct recovery        | Foreign call leaves the expired owner attempt untouched, no foreign recovery; owner dispatches recovery.                                               | `foreign-recovery`: remove reminder and operation owner fences.                                                 |
| Bookkeeping            | Foreign matching wake is inactive and preserves owner attempt; owner dispatches recovery.                                                              | `foreign-bookkeeping`: remove the shared recovery owner fences, tested through bookkeeping.                     |
| Renewal                | Foreign caller holding the actual token cannot extend the owner's lease; owner can.                                                                    | `foreign-renewal`: remove the explicit owner match.                                                             |
| Delivered follow-up    | Foreign wake cannot recreate a deleted notification under either account; owner recreates exactly one.                                                 | `foreign-followup`: remove the owner filter from `owed()`.                                                      |
| Exhaustion queue actor | A different actor's failed row with the exact recovery key/resource does not exhaust the owner; restoring its actor makes the actual failure terminal. | `foreign-exhaustion`: remove the queue actor filter.                                                            |
| Source visibility      | Installed runtime-role query hides the actual task from another account and shows it to owner.                                                         | Separate source-only unscoped query exposes the task and fails `foreignHidden`; restore runtime scope passes.   |
| Report visibility      | Installed runtime-role query hides the actual saved report from another account and shows it to owner.                                                 | Separate report-only unscoped query exposes the report and fails `foreignHidden`; restore runtime scope passes. |

The source/report controls remove read scope on the disposable database; they do
not alter the installed RLS policy. F52's earlier actor contrasts and saved-row
controls remain distinctly labeled, and are not counted as handler mutations.

## Two failing-test-first owner fixes

Before the fixes, the new tests failed because `renew_attempt` accepted a foreign
actor holding the real token, and the delivered-reminder `owed()` fallback could
redispatch a notification under a foreign actor. These failures required the
intentional unscoped test connection. Normal runtime RLS already protected both
paths; this report does not claim a demonstrated production cross-account leak.

`renew_attempt` now requires the locked reminder owner to match the caller.
`owed()` now selects by reminder and owner. The same tests pass, their owner
contrasts pass, and separately removing either fix fails its assertion again.
The first red suite had **14 passes and five failures**: these two owner failures
and three fixture-shape failures. Later fixture corrections supplied the derived
watchdog key and explicit UUID/text casts. Those setup failures are not reported
as runtime defects. The final restored suite has **19 passes, zero failures**.

No new product surface, setting or remediation was added: the fixes enforce the
already declared owner-only behavior, so the app map remains unchanged.

## Checks and evidence

- `pnpm test:rust-phase8-rehearsal-unit`: **67 passed**.
- Scoped fresh-database Rust `scheduled_read` integration target: **19 passed**.
- Rust `--lib scheduled_`: **10 passed**, 84 unrelated tests filtered out.
- Host source-removal controls: **14/14 detected**, each one compiled test failure;
  exact production source restored, then all 19 database and 10 unit tests pass.
- Installed summary: **16/16 pass/control-fail/restore**, plus **2/2 independent
  source/report scope controls**. All use real saved output, not staged receipts.
- New Rust child test module: full 1.95.0 rustfmt check passes. Scoped Markdown
  formatting, row/count/link checks and `git diff --check` are checked before review.
  No JavaScript/TypeScript file was added. No broad static, provider or CI pass is inferred.

Drivers, exact mutants and their source hashes, initial red logs, restored test
logs, installed JSON receipts and proof recipe remain under `<F53_SCRATCH>`, outside
the public repository. Both copied disks and the copied guest key were removed,
the owned guest stopped, ports released, the gate container removed, and Cargo
target folders deleted after checks. The public report contains no private
addresses, credentials or personal data; repository paths are relative to `~/Jarv1s`.

**Not proven:** one final installer containing the fixes; other operating systems;
real providers, real users/data, naturally elapsed cadence, every possible fault
interleaving, other ledger rows or production readiness. News and rollback are
outside this task. These limits keep runbook row 7 Partly, while the specifically
listed scheduled-read recovery branches and account entry paths are closed.
