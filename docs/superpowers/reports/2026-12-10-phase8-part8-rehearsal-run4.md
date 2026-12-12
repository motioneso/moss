# Phase 8 part 8: rehearsal on the copy, run 4

Task JS-559. Build under test: the task branch, final build at `4b5b013ef`. **Pass after two fixes found by this run: every stage passes on a fresh copy, all 16 modules answer a read (Finance and Meals included), and chat reaches a tool through the local model fixture.**

No file, name, title or message from the copy appears here. Only counts, pass/fail, our own table and role names, Postgres error codes and timings.

## Result

| Check                                        | Run 4                                                                                             |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Fresh copy against part 7's reference        | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts, 2 databases                                 |
| Old app, test account, phone browser         | Pass                                                                                              |
| Export                                       | Pass, 3,116,868,358 bytes                                                                         |
| Real import screen, reconciliation, activate | Pass                                                                                              |
| Moved tables                                 | Pass, 246 match, 2 declared changes, 0 only moved, 0 missing                                      |
| Captured folders                             | Pass, 100 module files, 5,161 note files, 1,812 vault files                                       |
| Credential records and old sessions          | Pass, 2 password records, 0 stranded, 0 live old sessions                                         |
| First-start module readiness                 | Pass on the fixed build, 15 checks, Finance listed (first pass on the unfixed build: never ready) |
| Module reads                                 | Pass, 16 of 16 return 200, Finance and Meals included, 0 missing                                  |
| Chat through local model fixture             | Pass on the fixed build (first pass: runner failed at its folder step)                            |
| Negative controls                            | Pass                                                                                              |
| Reboot after move                            | Pass, moved server returns by itself, old containers stay stopped                                 |
| Before-writes rollback                       | Pass, 250 tables compared, old data matches the fence digest, reboot clean                        |
| After-writes rollback                        | Pass, freeze pins a 4,437,505,500-byte backup that restores with matching records                 |
| Isolated outbound probes                     | Pass, 0 outside destinations reached in every probe                                               |
| Final reference comparison                   | Pass, part 7's reference hash, size, inode and modification time unchanged                        |

## First failing steps

1. **Module first start never finished (Postgres 42501).** The startup audit ran as the ordinary migration login. For each adopted legacy table it ran `SET LOCAL ROLE jarvis_mod_<module>_install`. On the real copy that install role has no members, so the login may not switch to it. The server logged "waiting for owner setup or module installation" and retried about every 2.4 seconds, over 1,200 times. JS-556's test missed it because its test login was a superuser.
   Fix: the startup audit reconciles a legacy table only when `pg_has_role(current_user, owner, 'SET')` is true (`rust-spike/module-host/src/migrations.rs`). The first-start install runs as the elevated login and still does the reconcile. No runtime role gets membership in an old install role, so privilege stays minimal. Known gap: an instance adopted earlier and later updated is not repaired by a non-privileged audit.
   Test: `permissions.rs` runs a second audit as the ordinary migration login on a table whose install role has no members, after handing the module schemas to the migration owner as a real install does. Without the fix it fails with `permission denied to set role "jarvis_mod_finance_install"`. With the fix the whole module-host database gate passes (7 of 7).
2. **Chat failed at the runner's folder step.** The runner had hidden the cause behind a generic message. It now logs a fixed failure word and, for folder errors, the system error kind. Run 4's first pass showed the word `folders`. The cause is in the runner's socket path: the moved server's data folder is deep (76 characters to the runner folder), the socket link plus socket name came to 107, over the runner's cap of 100, so it returned "too deep". This is not specific to the copy. Any deep data folder hits it.
   Fix: when the runner folder is too deep, the socket link goes in a short folder named `moss-s` under the per-user runtime folder (`XDG_RUNTIME_DIR`), falling back to the temp folder. The folder is created 0700. On reuse it must be a real folder owned by this user with no group or world access, or the call is refused. A link planted in its place is refused too. Test: `the_short_socket_folder_is_private_and_a_loose_one_is_refused` and the deep-folder test (which expected an error before). Windows uses loopback TCP and has no path limit. Mac uses the same cap, below its 104-byte limit, with a short per-user temp folder.

## Timings

Seconds are host wall time. Run 4 ran in two passes. The **first pass** (unfixed build, started on a quiet box) produced the source, export and first import numbers. The **second pass** (fixed build) re-ran import, after, rollback and after-writes while two other VMs were up, so its numbers are slower and are not a clean timing.

| Step                                    |               First pass | Fixed build, second pass | Downtime |
| --------------------------------------- | -----------------------: | -----------------------: | -------- |
| Fresh copy                              |                     24.6 |                        - | no       |
| Copy against reference                  |                     82.0 |                        - | no       |
| Export                                  |                    277.6 |                        - | yes      |
| Source digest at the fence              |                    276.8 |                        - | no       |
| Import through the screen               |                   1002.1 |                   1392.6 | yes      |
| Screen: check export                    |                     49.3 |                     59.0 | included |
| Screen: move                            |                    929.8 |                   1309.5 | included |
| Screen: activate                        |                     17.9 |                     18.4 | included |
| Moved digests                           |                    176.8 |                    175.1 | no       |
| Moved server start                      |                      1.6 |                      2.8 | yes      |
| Modules ready after first start         | never (over 3,600 limit) |                     72.0 | yes      |
| One read per module                     |                        - |                      8.1 | no       |
| Reboot after the move                   |                        - |                      8.5 | no       |
| Chat with a tool                        |                        - |                      2.1 | no       |
| Rollback: retire the moved server       |                    100.9 |                    150.6 | yes      |
| Rollback: old data against fence digest |                    241.9 |                    335.3 | no       |
| Rollback: release the old app           |                    133.1 |                    192.4 | yes      |
| Rollback after writes: freeze and pin   |                        - |                   1281.1 | yes      |
| Rollback after writes: verify the pin   |                        - |                    620.2 | no       |

Downtime estimate from clean first-pass numbers: export 277.6 + import 1,002.1 + moved server start 1.6 + modules ready 72.0 (second pass) is about 1,353 seconds. Use it as a rough order, not a promise.

## Timing qualification

- Each first-pass stage started with zero cargo jobs, zero VMs and at least 12 GiB available. The gate only checks at launch. Load samples during source and import saw one cargo job at times and available memory down to 4.8 GiB, so the first pass was **not** continuously uncontended. A short build and VM from another task ran before the chain started and delayed it.
- The second pass ran with JS-561 and JS-557 VMs up (the coordinator approved, untimed). Its import, rollback and after-writes times are inflated and the table says so.
- Chain stages were launched by hand for the second pass, so no load samples exist for it.

## Not done / not proven

- A timing run on a continuously quiet box with the fixed build end to end.
- Repair of an instance adopted earlier and then updated, through a non-privileged audit.
- An external agent sign-in. Chat uses the local model fixture and protocol agent only.
- Finance and Meals reads were proven by read only. No write was made through them.
- Phone browser after the move: HTTPS page and signed-out state only. The old HTTP-origin draft is not carried.
