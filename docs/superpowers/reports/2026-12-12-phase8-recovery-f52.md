# F52: installed scheduled-read and Wellness outage recovery

JS-609, 2026-12-12. **Partial delivery: Wellness long-outage recovery closes in
its stated disposable Linux scope; exhaustive scheduled-read recovery stays open.**
Row 7 stays **Partly**: **133 tracked, 97 closed, 3 not needed, 33 open**.
The full ledger is **176 tracked, 108 closed, 3 not needed, 65 open**; the
runtime subtotal remains **65/68**, because no runtime-kind row changes.
This follows [F44](2026-12-12-phase8-recovery-f44.md). It does not authorize a
production move, qualify a final installer, or reopen rollback work.

## Disposable instance and boundary

One sealed 5 GiB Linux guest booted from a complete task-owned copy of the F14
server disk. Both prescribed server/client disk copies were byte-compared with
their unbooted originals and passed `qemu-img check` before boot. Only the server
copy was booted, with its configured management MAC and restricted networking.
External TCP and DNS probes failed. The 12 GiB reserve guard stayed active.
No production or live development database, container or volume was used.

The guest reused F14's installed server, real PostgreSQL database and job runners.
The signed F33 Wellness package was installed through the normal registry
confirmation and install review/execute APIs. Its package digest is
`f6a19f26490d865362fe0b4a91b74da06780bcff2e6860f5a5adec5c55188bcd`.
The disposable copy trusted the fixture publisher; no public registry was changed.
No Cargo build, runtime code change or Rust test change was required.

The drivers use the authenticated API for medication/task creation and installed
workers for execution. SQL supplies failure fixtures and reads saved results on
this disposable copy. Inherited pending jobs and schedules were cleared before
each independent proof to isolate the observations. The model is a local
synthetic OpenAI-compatible peer; no real provider or personal data is involved.

## Wellness: stopped service, two-week outage, saved-dose recovery

1. The real medication API created one active, opted-in daily medication with a
   dose ten minutes ahead. PostgreSQL held its pending instant, delayed job and
   daily maintenance schedule. There was no notification.
2. The installed launcher stopped the service and database before that instant.
   With the service stopped, the guest clock advanced to fourteen days and five
   minutes after the saved dose, exceeding the four-date lookahead. The actual
   simulated outage was **1,210,490.03 seconds** from the setup timestamp.
3. The installed launcher restarted the same instance and database. The original
   delayed job had expired: pending jobs expire fourteen days after `run_at`.
   A new job for the medication completed and recovered the original saved
   pending dose. The daily maintenance schedule was present, but the receipt
   does not directly link this job to that schedule. No pending instant or
   reminder result was rewritten to create this recovery.
4. The result judge required the completed recovery job, exactly one owner notice
   with the original slot's event key and generic medication text/link, an exact
   `lastSentFor` match, and the next pending dose strictly in the future.
5. A separately queued real job with the same medication parameters completed
   without a second notice or watermark change. This checks a repeated fire
   after recovery, while the next dose is still in the future.
6. Changing the saved notification body made the same judge fail. Restoring it
   passed. Clearing `lastSentFor` independently failed the handled-slot check;
   restoring it passed. Completed job state alone satisfied neither control.

```text
baseline: recoveryJobCompleted=true exactNotice=true exactlyOneNotice=true
          handledOriginalSlot=true nextSlotInFuture=true
repeat:   all five checks true; no second notification
wrong notice: exactNotice=false; completed recovery job still true
wrong handled slot: handledOriginalSlot=false; completed recovery job still true
restored: all five checks true
```

These are wrong-result sensitivity controls on real saved database rows, not
mutations of the installed handler. The observed policy handles the retained
pending slot and advances to the next future slot; it does not replay every dose
missed during the outage. No different catch-up policy is approved here. The
guest clock was resynchronized before other proofs resumed.

## Scheduled-read: bounded installed recovery proof

The proof uses a real task, an owner and a second synthetic account, the installed
host job runner, and a local model peer. A first owner attempt reaches the peer
and waits there while its real lease renews. SQL then expires only that attempt's
lease before releasing the peer response. The original job completes without a
saved report. This creates an observed abandoned occurrence rather than merely
planting a terminal output fixture.

The installed bookkeeping and read jobs then exercise the following cuts. The
controls distinguish result sensitivity from removal of a runtime protection.

| Branch                             | Installed observation                                                                                                                                                                | Failing control                                                                                                                     |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| Foreign initial admission          | Second account's queued read completes without admission, model request or report; owner attempt then starts.                                                                        | The same no-admission predicate fails on the actual owner attempt. This is an actor contrast, not removal of the owner guard.       |
| Automatic lease renewal            | While the real model response waits, the first attempt's lease extends and no report appears.                                                                                        | Reset the stored lease to its earlier value: the extension judge fails; restore it.                                                 |
| Live lease wake                    | Matching bookkeeping advances the generation, keeps attempt one running and creates no recovery/report.                                                                              | Change the saved generation back: the same advancement judge fails; restore it.                                                     |
| Stale wake after expiry            | An old generation changes neither the attempt row nor report count and dispatches no recovery.                                                                                       | Change the saved generation: the unchanged-row judge fails; restore it.                                                             |
| Foreign bookkeeping                | A current wake queued for the second account changes no owner state and produces no report.                                                                                          | Change the saved generation: the unchanged-row judge fails; restore it. This is result sensitivity, not removal of the owner guard. |
| Expired attempt and causal retry   | A matching wake creates one stable recovery key; withholding that queue row leaves attempt one and zero reports. Releasing it completes attempt two with exactly one correct report. | Hold the actual recovery job in the future: the terminal/attempt-two/result judge fails. Release it: that same judge passes.        |
| Source/report visibility           | Runtime-role reads show the source and report to the owner and hide them from the second account; no second-account assistant report exists.                                         | Read the same rows without the runtime role/actor scope: the isolation judge fails.                                                 |
| Terminal replay and report content | Another genuine job for the completed occurrence leaves exactly one correct report.                                                                                                  | Replace that saved report body: the same terminal/result judge fails despite the completed worker; restore it.                      |

The causal result requires all of: terminal occurrence, attempt count two,
exactly one reserved report naming the actual task, the expected stable recovery
key, and a completed recovery queue row. A successful bookkeeping job alone
cannot pass it. The original attempt and recovery queue IDs are retained in the
private proof receipt; the withheld-retry control inspects the actual persisted
queue row before releasing it.

This does **not** close the exhaustive ledger row. The foreign admission control
is an actor contrast, and the foreign wake control changes a result rather than
removing the owner check. Neither establishes mutation coverage of every
cross-account protection. Missing branches are listed below. The installed host
worker runs one job at a time; this run does not claim an old concurrent attempt
returning after recovery has completed.

## Checks, cleanup and remaining work

- `pnpm test:rust-phase8-rehearsal-unit`: **67 passed**.
- Scratch Python drivers passed `py_compile`; no JavaScript or TypeScript file
  was added, and no Rust source/test was changed.
- Report formatting, ledger row/count consistency and `git diff --check` are
  checked before review. No full static suite, live provider gate or CI pass is
  inferred from these scoped checks.

Scripts, logs, raw receipts and the proof recipe remain under `<F52_SCRATCH>`
outside the public repository. The owned guest was shut down, both disk copies
and the copied guest key were removed, and the reserved ports were released.
The guard recorded no low-memory stop; no Cargo target folders were created.
The report uses paths relative to `~/Jarv1s`.

**Not done:** exhaustive scheduled-read source-failure retry, lost follow-up
redispatch, exhausted recovery, deadline/destination and repeating change/failure
branches; explicit stale/expired renewal-token calls; a late first attempt after
completed recovery; each cross-account protection's own removal control. No
Windows, Mac, News, rollback, real-user-data, external provider, push or final
installer qualification is claimed. These limits keep scheduled-read recovery
and runbook row 7 open.
