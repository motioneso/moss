# Phase 8 part 8: rehearsal on the copy, run 1

Plan row 8 in `docs/superpowers/plans/2026-12-03-rust-phase8-plan.md`. Task JS-534.

Run 1 moved a fresh copy of part 7's real-data capture with the real exporter, the real import
screen and activation, inside a VM with no way out. Proof is counts, pass/fail and timings only.
Nothing from the copy is in this repo.

Run 2 (the timed run that sizes prod's downtime) waits on four fixes for gaps run 1 found: JS-536
(large JSON files), JS-539 (the https front address), JS-540 (modules after the move) and JS-541
(old sessions). JS-535 (file names) has merged.

## Harness

`rust-spike/cutover/rehearsal/phase8_rehearsal.py`, stages in its README. Each stage resumes from
the disk the stage before it left.

## Results

| Check                                                                       | Run 1                                         |
| --------------------------------------------------------------------------- | --------------------------------------------- |
| Outbound probe on each boot, before the old app starts                      | Nothing outside reachable, every probe        |
| Fresh copy matches part 7's reference (249 tables, 15 roles, 9 mounts)      | Pass                                          |
| Real export through the fence                                               | Pass, 3.04 GB archive, receipt written        |
| Import through the real screen, reconciliation, activation                  | Pass                                          |
| Every source table exists on the moved copy                                 | Pass, 248 of 248                              |
| Rows match table by table                                                   | Pass, 247 equal; 1 changed by the import only |
| Declared path rewrites change only the declared columns                     | Pass                                          |
| File roots carried (modules 100, notes 5160, vault 1812 files)              | Pass, digests equal                           |
| Every active account has a password the moved server can check (2 accounts) | Pass, 0 stranded                              |
| Declared test account signs in on the moved server; wrong password refused  | Pass                                          |
| Old sessions carry over or are all revoked                                  | Finding: neither (JS-541)                     |
| Phone-sized browser with the old app, before and after                      | Rust page loads; old draft lost (see Notes)   |
| One read per module                                                         | Finding: no modules mounted (JS-540)          |
| Chat with tools through the local model fixture                             | Finding: no tool reached the model (JS-540)   |
| Reboot: moved server back by itself, old containers stay stopped            | Pass                                          |
| Control: one moved file changed                                             | Digest check fails, as it must                |
| Control: one account stranded                                               | Account check fails, as it must               |
| Rollback before writes: retire, start attempts refused, old app back        | Pass, old data equals the fence digest        |
| Rollback before writes, after a reboot                                      | Pass, only the old side runs                  |
| Rollback after writes: retire refuses once Rust wrote                       | Pass                                          |
| Rollback after writes: freeze pins a backup of the Rust branch              | Pass, 3.18 GB backup                          |
| Rollback after writes: pinned backup verifies, old app stays fenced         | Pass, same records, both sides stay stopped   |

## Run 1 timings

Run 1 ran on stand-ins (renamed files, set-aside JSON, dropped front address) and on a shared box,
so these are not prod's downtime. Run 2 gives the table that sizes it.

| Step                                            | Seconds | Downtime |
| ----------------------------------------------- | ------: | -------- |
| fresh copy                                      |    45.4 | no       |
| boot                                            |    23.2 | no       |
| copy against reference                          |    89.8 | no       |
| old stack as one project                        |     0.5 | no       |
| old app start                                   |    19.9 | no       |
| test account on the old app                     |     0.8 | no       |
| phone browser on the old app                    |     3.8 | no       |
| links in captured folders                       |     5.3 | no       |
| old rows naming refused files                   |    48.7 | no       |
| rename refused file names                       |     2.3 | no       |
| set aside oversized JSON files                  |     2.0 | no       |
| export                                          |   429.5 | yes      |
| source digest at the fence                      |   237.8 | no       |
| boot after export                               |    16.8 | no       |
| import through the screen                       |  1095.5 | yes      |
| moved digests                                   |   227.9 | no       |
| boot the activated copy                         |    16.5 | no       |
| stand-in: drop origins the moved server refuses |     0.7 | yes      |
| moved server start                              |     3.7 | yes      |
| phone browser after the move                    |     5.5 | no       |
| one read per module                             |     4.5 | no       |
| reboot after the move                           |    17.6 | no       |
| moved server back after reboot                  |     1.5 | no       |
| chat with a tool                                |     3.3 | no       |

The move's downtime: 1529 s (25.5 min).

| Step                                             | Seconds | Downtime |
| ------------------------------------------------ | ------: | -------- |
| rollback: retire the moved server                |   136.9 | yes      |
| rollback: old data against the fence digest      |   270.6 | no       |
| rollback: release the old app                    |   151.0 | yes      |
| rollback: reboot                                 |     8.4 | no       |
| rollback after writes: freeze and pin the branch |   949.5 | yes      |
| rollback after writes: verify the pinned branch  |   754.7 | no       |

The rollback rows are alternatives. A before-writes rollback costs retire plus release; an
after-writes rollback costs the freeze.

## Not done

Each is a difference from the old app or a missing proof, with its cause.

- The exporter refuses links (`backup/src/docker.rs:626-628`), and the two CLI folders hold 891 of
  them (857 dangling). So those folders (38,416 files) are not carried: every CLI signs in again and
  reinstalls after the move.
- File names outside ASCII were refused, the screen did not list refused names, nothing checked
  names before the old app stopped, and a refused export left the old app fenced. JS-535 fixed all
  four after run 1 (names accepted, collisions refused before the stop and listed on the screen,
  `moss-docker-export start-old-app`). Run 1 used a logged stand-in that renamed 13 files on the copy,
  which left 173 path rows and 209 title rows in 4 tables naming the old file names. Run 2 proves
  the fix on real data.
- Carried JSON files over 16 MiB are refused (`backup/src/import/database.rs:315-316`). JS-536.
  Run 1 set 1 file aside before export.
- The https front address carried from the old app is refused at server start
  (`backup/src/takeover.rs:91-94` against `network/src/config.rs:115-121`). JS-539. Run 1 dropped it
  from the moved server's network settings, logged and timed.
- No modules after the move. The Docker import offers only modules named in a file nothing writes
  (`shell/connect/src/docker_import.rs:175-181`) and never writes the server's module settings, which
  module routes need (`shell/app/src/main.rs:710-715, 806`; compare `shell/connect/src/provision.rs:213-222`).
  JS-540. So reads, chat with tools and one job per kind fail on real data.
- Old sessions are neither carried nor revoked. Over https the moved server reads the session cookie
  under another name (`safety-core/src/auth.rs:69-75`), so old cookies are refused while their tokens
  stay valid. JS-541.
- No password reset or social sign-in on the moved server (`safety-core/src/auth.rs:934-937`).
- No harness yet for an interrupted upload resuming, a companion signing back in, or a push under a
  retired AI key.
- One job per kind against receipt-recording peers is not run on real data (blocked by JS-540).
- The second computer adding the moved server is a native-app flow (`shell/connect/src/main.rs:1084,
1542`); not run in a second VM.
- Reconciliation part 4b and the old-runner ledger check are not run on real data.
- Ben's one sign-in on the copy is not done yet. It moves to run 2. Until then only the declared
  test account has signed in on the moved server.
- On the boot that first started the moved server, the probe ran after the server started, not
  before. The VM's network was the same no-way-out network every earlier probe proved, but the
  order breaks the rule. The harness now probes first on every boot; run 2 proves it.
- Prod's database server also holds one other database, named like the throwaway build databases
  the test scripts make. The move does not carry it, because the export dumps only the one database
  its plan names (`backup/src/docker.rs:255, 461`). Run 1 did not flag it. The harness now records
  it as a finding; whether it matters is open.
- Every account signing in or completing an owner-controlled recovery is not proven. Run 1 checks
  that every active account has a password the moved server can check, and signs in the declared
  test account only. With no reset on the moved server (above), recovery is not possible yet.
- The review round 1 fixes and the part 7 folder option were compile-checked only. The run 1 copies
  were deleted for disk space, so run 2 is their first real run.

## Notes

- The copy check skips the raw database file digests, because part 7 started the database after
  hashing them. Rows, roles and jobs still compare.
- A chat draft typed on the old plain-http address is lost at the move, because the moved server
  redirects every plain-http request to https (`network/src/redirect.rs:61-79`). One-time effect.
- Clients that used the https front address are not proven (JS-539).
- Freezing the Rust branch takes a full encrypted backup (about 16 minutes here). Only the
  after-writes rollback pays it.
