# Phase 8 part 8: rehearsal on the copy, run 3

Task JS-550. Build under test: `ad0ba8c22`. **Incomplete: source and export passed; import is running.**

| Check                                                  | Run 3                                                     |
| ------------------------------------------------------ | --------------------------------------------------------- |
| Build and stage first-party packages and cutover tools | Pass, 20 packages                                         |
| Rehearsal copy unit checks                             | Pass, 6 tests                                             |
| Fresh copy against part 7’s reference                  | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts      |
| Outbound probes so far                                 | Pass, no outside destination reached                      |
| Declared test account and phone browser on old app     | Pass                                                      |
| Original accented file names and JSON over 16 MiB      | Pass, both input classes present without a workaround     |
| Export                                                 | Pass, 3,116,866,166 bytes                                 |
| Source digest at fence                                 | Pass, 248 tables, 2,188,102 rows in the selected database |
| Import and remaining stages                            | Not yet completed                                         |

## Timings

Seconds are host wall time. “Downtime” marks harness cutover operations; deliberate proof checks are separate. These are incomplete measurements, not a production downtime estimate.

| Step                         | Seconds | Downtime |
| ---------------------------- | ------: | -------- |
| Fresh copy                   |    28.6 | no       |
| Boot                         |    15.8 | no       |
| Copy against reference       |   113.5 | no       |
| Old stack as one project     |     0.7 | no       |
| Old app start                |    22.0 | no       |
| Test account on the old app  |     0.8 | no       |
| Phone browser on the old app |     3.6 | no       |
| Links in captured folders    |     4.7 | no       |
| Unchanged file input counts  |     2.1 | no       |
| Export                       |   327.4 | yes      |
| Source digest at the fence   |   267.7 | no       |

The source stage began with zero cargo jobs and zero VMs, with 24.56 GiB available. No competing cargo or VM was sampled during that stage. Available memory fell below 12 GiB during the stage; the final report will retain that qualification.

## Not done / not proven

- Completed import and activation, module navigation and reads, Finance, local-fixture chat, controls, reboot and both rollback paths.
- Task-browser proof, cleanup and final reference comparison.
- A successful move or production downtime estimate.
