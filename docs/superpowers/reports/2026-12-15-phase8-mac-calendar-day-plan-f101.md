# F101: why the Calendar day plan row fails on the Mac (JS-669)

2026-12-15. **Not closed on the Mac, but narrowed.** The committed row passed once on Linux, with
a server built from current main and the module bundle from the F99 build. It needed no changes
to the row or the product. That points away from a plain product or row bug and toward something
in the Mac build or machine, but one pass does not prove it: a flaw that only some environments
hit (clock, timing, account state) is still possible. No product code changed. The Mac row stays
failing until the Mac is rebuilt and rerun (needs one Keychain click from Ben).

## What F95 retained

The failing row's reason string (`ev-par/standins-push.json`, F95 scratch): planning on, automatic
choices on, briefing run row never stored, job state `failed`, 0 plans, 0 blocks, 0 operations.
The inner error was not kept. The Mac install and its build folder are already removed.

## Ruled out

| Suspect                                              | Evidence                                                                                                                                                                                                                                     |
| ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The Calendar fuel-budget bug F65 fixed (was missing) | F65's commit `76ae50571` is an ancestor of the F95 bundle source (`3611296e1`). The signed Calendar 0.35.2 package inside that bundle carries `fuelLimit` 200,000,000 (read from the package's own manifest).                                |
| The model peer                                       | F95 already ran the row twice, once with the Mac-local model fixture. The plain `briefings-run-now` row, which makes the same model call, passed on the Mac.                                                                                 |
| A Calendar planning problem tied to the Mac's clock  | The real Calendar Wasm, run through the module host with the shipped budget, reserves plans for a Los Angeles account at 09:00 UTC (just after local midnight) over six repeated runs. Run once on Linux; the test was not kept in the repo. |

The third check covers the Calendar reservation call only. It does not cover the briefing's
own gather and compose steps, the Mac-built host, or the stand-in Google account's state.

## Linux run

Built a debug server with the stand-in switch from current main (the worktree base, `-j 2`), used
the program folders and bundle from the F99 package build (module sources unchanged since), and
ran it natively on the Linux host under a throwaway home folder and a private session bus with a key store
unlocked by a password. Stand-ins for Google, Outlook and Plaid and the model fixture ran on the
row's fixed local ports. The committed row `job:calendar:calendar-day-plan-apply` then ran
unchanged: **pass**, "the other account holds automatic choices, but the owner's briefing read
its own suggest choices: no task, no plan, no event". That covers the pass case (a plan reserved,
the apply job, one Google event written) and both controls (planning off, a second account).

Deviations: native run instead of a VM guest (no VM was started); the Linux host clock is also
Pacific time, so this run also exercised a Los Angeles clock. One run only. The key-recovery
step reported a locked key store, so the server ran without it; the row does not depend on it.
There was no failure, so no inner error exists to capture.

## What it takes to close

Rebuild the Mac package (about an hour of compiling), rerun only this row on the Mac, and capture
the inner error if it fails again (the worker log only says `module_worker_pass_failed`; F65 used
a kernel probe on Linux, which has no Mac equivalent, so a temporary unshipped log line at the
place where nested errors are flattened is the likely route). The rebuild asks for one macOS
Keychain click from Ben. Not done here.

## Ledger

`job:calendar:calendar-day-plan-apply` on the Mac stays **Fail**. Totals are unchanged: full
ledger 179 tracked, 155 closed, 13 not needed, 11 open; Row 7 135 tracked, 118 closed, 9 not
needed, 8 open; Mac parity 113 pass, 1 fail, 4 incomplete of 118.

## Cleanup

Scratch (`<F101_SCRATCH>`) was deleted after the Linux run; the stand-ins, server and dev port were stopped and released. Nothing was installed on or
changed on the Mac (only a power and file check). Live server and old containers untouched.
