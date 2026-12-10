# Phase 8 part 8: rehearsal on the copy, run 2

Task JS-544. Build under test: `146a27f0e`. Run in progress; this checkpoint is not a completed rehearsal or a downtime estimate.

## Results

| Check                                                    | Run 2                                                |
| -------------------------------------------------------- | ---------------------------------------------------- |
| Build and stage all 20 module packages and cutover tools | Pass                                                 |
| Rehearsal copy unit checks                               | Pass, 6 tests                                        |
| Fresh copy against part 7's reference                    | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts |
| Outbound probes before and after old-app startup         | Pass, nothing outside reachable                      |
| Declared test account and phone browser on the old app   | Pass                                                 |
| Unchanged accented file names                            | 13 files, no rename                                  |
| Unchanged JSON over 16 MiB                               | 1 file, none set aside                               |
| Export                                                   | Pass                                                 |
| Source digest, import, moved checks and rollback stages  | Not finished                                         |

## Timings so far

| Step                         | Seconds | Downtime |
| ---------------------------- | ------: | -------- |
| Fresh copy                   |    69.4 | no       |
| Boot                         |    25.5 | no       |
| Copy against reference       |   143.9 | no       |
| Old stack as one project     |     0.9 | no       |
| Old app start                |    40.7 | no       |
| Test account on the old app  |     1.2 | no       |
| Phone browser on the old app |     4.8 | no       |
| Links in captured folders    |     7.1 | no       |
| Unchanged file input counts  |     4.4 | no       |
| Export                       |   440.4 | yes      |

## Timing qualification

The source stage started with no cargo or other VM and 33 GiB available. Cargo overlapped fresh-copy creation in three load samples; that non-downtime row is contended. No cargo or competing VM was sampled during export. Load sampling continues every 15 seconds.

## Not done

- Import, moved digests, front-address preservation, module reads, chat, session revocation, negative controls and both rollback paths.
- Final cleanup and reference-disk preservation check.
- A completed downtime total. These partial timings do not size production downtime.
- Ben's own sign-in is excluded from run 2, as requested.
