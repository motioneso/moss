# F101: why the Calendar day plan row fails on the Mac (JS-669)

2026-12-15. **Not closed.** The cause is still not isolated. Two suspects named by
[F95](2026-12-14-phase8-mac-qualification-f95.md) are ruled out, one more is ruled out for
the Calendar call only, and the row stays failing on the Mac. No product code changed.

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

## Why the row is not a Mac verdict yet

The committed row has not been shown passing on any platform with the repo harness alone.
F54 closed the Linux case with private runners on a moved install; Windows passed through a private
adapter that plants a reserved batch. So "Mac only" is unproven: the repo row may fail anywhere.

## What it takes to close

1. Run the committed row on a fresh Linux install (a guest) built from current main, with a
   capture of the inner error (F65 used a kernel probe because the worker log only says
   `module_worker_pass_failed`). If it fails there, fix the product or the row on Linux.
2. If Linux passes, rebuild the Mac package (about an hour of compiling) and rerun only this row,
   again capturing the inner error. The rebuild asks for one macOS Keychain click from Ben.

Neither was done here. The Linux guest run needs a full server, database and bundle build plus a
guest, and the Mac rerun needs Ben's click; both are larger than this slice.

## Ledger

`job:calendar:calendar-day-plan-apply` on the Mac stays **Fail**. Totals are unchanged: full
ledger 179 tracked, 155 closed, 13 not needed, 11 open; Row 7 135 tracked, 118 closed, 9 not
needed, 8 open; Mac parity 113 pass, 1 fail, 4 incomplete of 118.

## Cleanup

Scratch (`/mnt/unity-nvme2/work/moss/js-f101/`) holds nothing. Nothing was installed on or
changed on the Mac (only a power and file check). Live server and old containers untouched.
