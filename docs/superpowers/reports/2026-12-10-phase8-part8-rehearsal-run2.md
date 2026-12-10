# Phase 8 part 8: rehearsal on the copy, run 2

Task JS-544. Build under test: `146a27f0e`. Startup readiness failed its 900-second bound. Independent checks continue; this checkpoint is not a completed rehearsal or a downtime estimate.

## Results

| Check                                                    | Run 2                                                                           |
| -------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Build and stage all 20 module packages and cutover tools | Pass                                                                            |
| Rehearsal copy unit checks                               | Pass, 6 tests                                                                   |
| Fresh copy against part 7's reference                    | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts                            |
| Outbound probes before and after old-app startup         | Pass, nothing outside reachable                                                 |
| Declared test account and phone browser on the old app   | Pass                                                                            |
| Unchanged accented file names                            | 13 files, no rename                                                             |
| Unchanged JSON over 16 MiB                               | 1 file, none set aside                                                          |
| Export                                                   | Pass                                                                            |
| Source digest, real import screen and activation         | Pass, archive 3,116,865,124 bytes                                               |
| Moved tables and declared path rewrites                  | Pass, 248 present, 246 matching, 2 declared changes, 0 unexpected               |
| Carried file roots                                       | Pass, 100 module, 5,161 notes and 1,812 vault files; digests equal              |
| Accounts                                                 | Pass, 2 passwords, 0 stranded                                                   |
| Old sessions                                             | Pass, 91 cookie sessions refused in 182 requests; both old-session tables empty |
| HTTPS front configuration without a stand-in             | Pass, unchanged digest, 1 front among 6 origins                                 |
| Module startup readiness                                 | Fail, still bootstrapping after 902.3 seconds; 4 catalog entries observed       |
| Chat, negative controls and rollback stages              | Not finished                                                                    |

## Timings so far

| Step                                     | Seconds | Downtime |
| ---------------------------------------- | ------: | -------- |
| Fresh copy                               |    69.4 | no       |
| Boot                                     |    25.5 | no       |
| Copy against reference                   |   143.9 | no       |
| Old stack as one project                 |     0.9 | no       |
| Old app start                            |    40.7 | no       |
| Test account on the old app              |     1.2 | no       |
| Phone browser on the old app             |     4.8 | no       |
| Links in captured folders                |     7.1 | no       |
| Unchanged file input counts              |     4.4 | no       |
| Export                                   |   440.4 | yes      |
| Source digest at the fence               |   283.4 | no       |
| Boot after export                        |    15.5 | no       |
| Import through the screen                |  1224.9 | yes      |
| Moved digests, repeated check            |   167.3 | no       |
| Boot the activated copy, repeated check  |     8.0 | no       |
| Moved server HTTPS start, repeated check |     1.6 | yes      |
| Module readiness wait, timed out         |   902.3 | yes      |

## Startup finding

The immediate module reads returned 503 before background installation finished. Checks were repeated from the untouched activated copy with a bounded readiness wait. The wait still expired: navigation reported bootstrapping, no install error, and zero links. At a diagnostic sample, 4 catalog entries existed and a snapshot-copy query had been active for 709 seconds. Its statement matched the installer's copy into an indexed snapshot table. No package, row or configuration stand-in was applied.

## Timing qualification

The source stage started with no cargo or other VM and 33 GiB available. Cargo overlapped fresh-copy creation in three load samples; that non-downtime row is contended. No cargo or competing VM was sampled during export. Load sampling continues every 15 seconds.

## Not done

- Usable modules and a completed startup duration.
- Chat, negative controls and both rollback paths remain in progress.
- Final cleanup and reference-disk preservation check.
- A completed downtime total. These partial timings do not size production downtime.
- Ben's own sign-in is excluded from run 2, as requested.
