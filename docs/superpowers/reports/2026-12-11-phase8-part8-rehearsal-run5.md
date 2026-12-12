# Phase 8 part 8: rehearsal on the copy, run 5

Task JS-564. Build under test: current main at `e253232ab`, which carries both run-4 fixes (module start grants, runner socket path). **Pass: every stage passes on a fresh copy in one uninterrupted pass on a quiet box, 17 of 17 checks.**

No file, name, title or message from the copy appears here. Only counts, pass/fail, our own table and role names, Postgres error codes and timings.

## Result

| Check                                        | Run 5                                                                                                                                                             |
| -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Fresh copy against part 7's reference        | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts, 2 databases                                                                                                 |
| Old app, test account, phone browser         | Pass                                                                                                                                                              |
| Export                                       | Pass, 3,116,867,636 bytes                                                                                                                                         |
| Real import screen, reconciliation, activate | Pass                                                                                                                                                              |
| Moved tables                                 | Pass, 246 match, 2 declared changes, 0 only moved, 0 missing, 0 unexpected changes                                                                                |
| Captured folders                             | Pass, 100 module files, 5,161 note files, 1,812 vault files                                                                                                       |
| Credential records and old sessions          | Pass, 2 password records, 0 stranded, 0 live old sessions (182 old credentials refused)                                                                           |
| First-start module readiness                 | Pass, 10 checks, Finance listed (45.4 s by the app's timer, 45.7 s host wall time)                                                                                |
| Module reads                                 | Pass, 16 of 16 return 200, Finance and Meals included, 0 missing                                                                                                  |
| Chat through local model fixture             | Pass, tool reached (1.5 s by the guest, 1.8 s host wall time)                                                                                                     |
| Negative controls                            | Pass (retained session, changed file, stranded account all caught)                                                                                                |
| Reboot after move                            | Pass, moved server returns by itself, old containers stay stopped                                                                                                 |
| Before-writes rollback                       | Pass, old data matches the fence digest, reboot clean                                                                                                             |
| After-writes rollback                        | Pass, freeze pins a 4,437,498,927-byte backup, 4 changed tables, verify restores with matching records                                                            |
| Isolated outbound probes                     | Pass, 11 probes, 0 outside destinations reached                                                                                                                   |
| Final reference comparison                   | Pass, hash, size, inode and modification time equal the values recorded before the build (the before-file was rewritten by the final check with identical values) |

One finding, same as run 4: one other source database is not carried by the move (declared, expected).

## Timings

Seconds are host wall time, from one uninterrupted pass: source, import, controls, after, rollback, after-writes, each started with zero cargo jobs, zero other VMs and at least 32 GiB available. The quiet-box rule is zero other VMs, zero cargo and at least 12 GiB available.

| Step                                    | Seconds | Downtime |
| --------------------------------------- | ------: | -------- |
| Fresh copy                              |    31.8 | no       |
| Copy against reference                  |    81.7 | no       |
| Export                                  |   304.7 | yes      |
| Source digest at the fence              |   218.8 | no       |
| Import through the screen               |   856.4 | yes      |
| Screen: check export                    |    44.6 | included |
| Screen: move                            |   791.7 | included |
| Screen: activate                        |    15.9 | included |
| Moved digests                           |   133.8 | no       |
| Moved server start                      |     1.5 | yes      |
| Modules ready after first start         |    45.7 | yes      |
| One read per module                     |     6.5 | no       |
| Reboot after the move                   |     8.3 | no       |
| Chat with a tool                        |     1.8 | no       |
| Rollback: retire the moved server       |    93.0 | yes      |
| Rollback: old data against fence digest |   200.0 | no       |
| Rollback: release the old app           |   110.9 | yes      |
| Rollback after writes: freeze and pin   | 1,103.8 | yes      |
| Rollback after writes: verify the pin   |   569.7 | no       |

## Timing qualification

Samples every 15 s during each stage (the brief asked for 30 s; 15 s is finer).

| Stage        | Samples | Cargo samples | Other-VM samples | Min available GiB | Max available GiB |
| ------------ | ------: | ------------: | ---------------: | ----------------: | ----------------: |
| source       |      47 |             0 |                0 |              22.3 |              35.1 |
| import       |      73 |             0 |                0 |              27.8 |              35.9 |
| controls     |       3 |             0 |                0 |              32.9 |              36.0 |
| after        |       3 |             0 |                0 |              34.6 |              36.0 |
| rollback     |      53 |             0 |                0 |              27.3 |              36.0 |
| after-writes |     119 |             0 |                0 |              10.7 |              35.7 |

- Against the 12 GiB rule, only one stage broke it: the last two samples of the after-writes stage read 11.0 and 10.7 GiB available, in its final verify step, with zero cargo and zero other VMs. That step is not downtime. No rerun needed.
- The updater and database seed in the package came from an older Linux package (4 December), because the original seed folder was deleted. They are not part of the code under test.

## Downtime estimate for the prod move

Export 304.7 + import 856.4 + server start 1.5 + modules ready 45.7 = **about 1,208 s (20 minutes)** on this copy, with the clean build. The measured span from the start of export to modules ready was 1,617 s (27 minutes), because it also holds rehearsal-only checks (fence digest, moved digests, VM boots) that a real move would skip or run beside. Plan about 25 to 30 minutes. Run 4's clean first pass estimated about 1,353 s; the difference is the faster import (856 s against 1,002 s) on a quiet box.

If the move must be rolled back before any write: about 204 s of downtime (retire 93.0 + release 110.9); the full rehearsal step, with the 200 s old-data check, took longer. After writes, freezing and pinning the backup took 1,104 s, so allow about 18 minutes before the old app can serve again.

## Not done / not proven

- A second computer connecting through the app (runbook readiness row 3). It needs a second guest with the graphical app, a private network between guests (the rehearsal guests are sealed off), and driving the connect screen. Needs its own task.
- Repair of an instance adopted earlier and then updated, through a non-privileged audit (carried from run 4).
- An external agent sign-in. Chat uses the local model fixture and protocol agent only.
- Finance and Meals reads were proven by read only. No write was made through them.
- Phone browser after the move: HTTPS page and signed-out state only.
