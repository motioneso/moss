# F103: Mac rebuild, Calendar day plan rerun, and new-computer restore

JS-671, 2026-12-15. Follow-up to [F101](2026-12-15-phase8-mac-calendar-day-plan-f101.md) and
[F95](2026-12-14-phase8-mac-qualification-f95.md). Ben's MacBook (Apple silicon, 8 GB, on mains
power, synthetic data only). Ben clicked each Keychain "Always Allow" prompt; the agent never did.

## Result

| Question                                      | Answer                                                                                    |
| --------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Does the rebuilt Mac image contain the helper | Yes. `moss-update` is in the release and debug images (F95 fix proven by a real rebuild). |
| Why did the day plan row fail on the Mac      | Briefings asked for the default 5 second call time; the slow Mac needed more.             |
| Does it pass now                              | Yes, on a clean image built from the fix. Mac parity is 114 pass, 0 fail, 4 incomplete.   |
| Does new-computer restore pass on the Mac     | Partly. Restore completes; the sign-in step after it was not proven.                      |
| Is the Mac clean afterwards                   | Yes (checklist below).                                                                    |

## Rebuild

Built on the MacBook from the repo tree with `-j 2`: database bundle, server build, installed
tree with the update helper, package, ad-hoc signing, then a paired release and fixture-enabled
debug image. Two builds were made: one from `main` (to test F95), one after the Briefings fix.

| Image (fix build) | Size (bytes) | SHA-256                                                            |
| ----------------- | -----------: | ------------------------------------------------------------------ |
| Release           |   73,464,747 | `dcb964f5e70e5813598835c031699d7aa597f1ba1ca8066afc6c8845764dbb64` |
| Debug (fixture)   |  112,575,489 | `b3c7328076907edffdad60ce76fbd9b6453df18f97338eef3919f5d36bd1c625` |

The update helper has the same hash in both images (`0add955f…`), and the release image was
unchanged by a second build.

## Day plan row

The inner error was hidden by the module host, which flattens module errors. Reading the chain
showed the briefing failing on a context read with "The module call timed out". On the Mac each
host call takes roughly 0.7 to 6 seconds, so one morning run exceeded the 5 second default. Seven
modules already ask for 30 seconds; Briefings did not.

Fix: Briefings 0.1.4 declares the 30 second call time. New test `call_budget` was seen failing
first ("a morning run gets only 5s per call") and passes after the change.

A second, separate failure then showed up on repeat runs: the Google stand-in keeps events from
earlier runs, a new instance syncs them into several calendar prep tasks, and the apply step
refuses overlapping blocks (the job still completes, leaving no event). A fresh stand-in per run
avoids it. This is a property of the repeated test setup, not of the product.

Final run: clean image from the fix, unmodified, fresh install, fresh stand-in accounts. Row
result: pass. After restarting the stand-ins, their saved secrets had to be re-copied to the Mac
or the Google sign-in returned an error.

## New-computer restore on the Mac

Run as a second clean data folder on the same Mac (not a second physical Mac), with the restore
helper and the browser test library installed for this test only.

- Real backup made through the app, plus a copy with its last byte changed.
- Wrong recovery words: refused, nothing written to the staging area.
- Damaged archive: refused before any staging write.
- Correct words: restore completed and the "Your Moss is ready" screen showed.
- Sign-in step: not proven. The browser test waited 120 seconds for the restored server to open
  and timed out. The helper's own trace shows its database start was refused. Reading the code,
  a restore deliberately removes the old computer's program binding and leaves binding to the
  caller, and the dev helper does not bind the restored folder to the installed program. This
  reading was not tested. Whether the shipped app binds it correctly on a Mac install is untested.

Two earlier attempts failed on the test script itself (a wrong expected source name, and a
shutdown that hung); both were fixed in the script, not in the product.

## Cleanup proof

Removed and checked absent on the Mac: the app, the service entry and all launch jobs this task
made, the saved Keychain entries for the test instances, the temporary environment settings, the
test folders, the browser library cache, the restore helper and leftover processes. Node and the
package manager were already installed and were left alone. Scratch on the build computer was
deleted.

## Not proven

- Sign-in to the restored copy on the Mac, and a restore onto a second physical Mac.
- That the shipped app binds a restored folder correctly on a Mac install.
- Phone sharing, and anything needing Ben's real accounts.
- The 30 second call time on hardware faster or slower than this MacBook.
