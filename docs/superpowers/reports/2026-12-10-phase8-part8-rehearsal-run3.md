# Phase 8 part 8: rehearsal on the copy, run 3

Task JS-550. Build under test: `ad0ba8c22`. **Fail so far: module installation completes, but Finance and Meals reads return 500, and chat does not reach the local model fixture. Rollback checks are still running.**

| Check                                                  | Run 3                                                                                                                      |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| Build and stage first-party packages and cutover tools | Pass, 20 packages                                                                                                          |
| Rehearsal copy unit checks                             | Pass, 6 tests                                                                                                              |
| Fresh copy against part 7’s reference                  | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts                                                                       |
| Outbound probes so far                                 | Pass, no outside destination reached                                                                                       |
| Declared test account and phone browser on old app     | Pass                                                                                                                       |
| Original accented file names and JSON over 16 MiB      | Pass, both input classes present without a workaround                                                                      |
| Export                                                 | Pass, 3,116,866,166 bytes                                                                                                  |
| Real import screen and activation                      | Pass                                                                                                                       |
| Moved tables and declared path rewrites                | Pass, 248 present, 246 matching, 2 declared changes, 0 unexpected, 0 missing                                               |
| Credential records and old sessions                    | Pass, 2 supported password records, 0 stranded; 91 old cookies refused in 182 requests, 0 legacy bearer sessions available |
| First-start module readiness                           | Pass, 4 links across 4 modules; Finance listed                                                                             |
| Module reads                                           | Fail, 14 of 16 return 200; Finance and Meals return 500; 0 expected modules missing                                        |
| Chat through local model fixture                       | Fail, no fixture request or receipt observed                                                                               |
| Negative controls                                      | Pass, retained session, changed file and stranded account detected; other roots unchanged                                  |
| Phone browser after move                               | Pass for HTTPS page and signed-out state; old HTTP-origin draft not carried                                                |
| Reboot after move                                      | Pass for HTTPS availability; 0 old containers running                                                                      |
| Rollback, task-browser proof and cleanup               | Not yet completed                                                                                                          |

## Timings

Seconds are host wall time. “Downtime” marks harness cutover or alternative rollback operations. Import substeps are included in the import row; do not add them twice. These measurements do not establish a production outage estimate.

| Step                            | Seconds | Downtime |
| ------------------------------- | ------: | -------- |
| Fresh copy                      |    28.6 | no       |
| Boot                            |    15.8 | no       |
| Copy against reference          |   113.5 | no       |
| Old stack as one project        |     0.7 | no       |
| Old app start                   |    22.0 | no       |
| Test account on the old app     |     0.8 | no       |
| Phone browser on the old app    |     3.6 | no       |
| Links in captured folders       |     4.7 | no       |
| Unchanged file input counts     |     2.1 | no       |
| Export                          |   327.4 | yes      |
| Source digest at the fence      |   267.7 | no       |
| Boot after export               |    15.6 | no       |
| Import through the screen       |  1086.2 | yes      |
| Screen: open screen             |     0.2 | included |
| Screen: choose export           |     0.9 | included |
| Screen: check export            |    48.2 | included |
| Screen: move                    |  1014.3 | included |
| Screen: reconciliation report   |     1.4 | included |
| Screen: activate                |    18.4 | included |
| Moved digests                   |   150.4 | no       |
| Boot the activated copy         |     8.0 | no       |
| Moved server start              |     1.6 | yes      |
| Modules ready after first start |    61.1 | yes      |
| Phone browser after the move    |     3.7 | no       |
| One read per module             |     6.9 | no       |
| Api read per mounted module     |     2.4 | no       |
| Reboot after the move           |     8.3 | no       |
| Moved server back after reboot  |     0.4 | no       |
| Chat with a tool                |     1.8 | no       |

## Timing qualification

Every stage so far began with zero cargo jobs and zero VMs and at least 12 GiB available. No competing cargo or VM was sampled through export, import, first start or navigation. Memory fell below 12 GiB after some stages started. The coordinator reports a short cargo test and brief Windows VM boot around 11:24–11:26 during before-writes rollback; its timings may be affected. Final load minima and completed rollback timings are pending.

## Not done / not proven

- Successful Finance and Meals reads, their first failing statements and Postgres errors.
- A successful chat-to-tool journey; common chat triage is tracked separately in JS-554.
- Completed rollback paths, task-browser proof, cleanup and final reference comparison.
- A successful move or production downtime estimate.
