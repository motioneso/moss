# F102: update prod to current main

JS-670, run 2026-12-15 07:33–08:45 local time. Follows [F99](2026-12-14-phase8-prod-move-f99.md),
which installed a build of `b31f108ba`. This run puts prod on local main, which carries the
Claude sign-in fix (`8f40bf602`). Counts, digests and pass/fail only.

## Result

| Check                            | Result                                                       |
| -------------------------------- | ------------------------------------------------------------ |
| Program swap                     | Pass                                                         |
| Port answers after               | Pass: https 303 to sign-in, plain http 308, page worker 200  |
| Row counts                       | Pass: 376 tables, 4,668,130 rows before and after            |
| Table digests                    | 374 of 376 identical; 2 explained below                      |
| Installed modules                | Pass: 16 before, 16 after, same versions and digests         |
| Folder digests                   | Pass: modules 100, notes 5,440, vault 1,812 files, all equal |
| Module warm-up                   | Pass: done 3 seconds after start, no failures                |
| "Waiting for owner setup" lines  | 0                                                            |
| Claude sign-in link from the fix | See [Not proven](#not-proven)                                |
| Rollback needed                  | No                                                           |

## Build

Same steps as F99 at 2 build jobs, without the move-only tools.

| Item          | Value                                                              |
| ------------- | ------------------------------------------------------------------ |
| Commit        | `c1855ff43b9de236ddbfd65a5f19538fc9b012a6` (local main)            |
| Package       | `moss-launcher_7.0.0_amd64.deb`                                    |
| SHA-256       | `d12962759bf98bee6bd92d6d27b9e188f85530662c271cfb818dbbb8f2244306` |
| Build time    | 53 minutes                                                         |
| Sign-in fix   | `8f40bf602` is an ancestor of the built commit                     |
| Modules       | 20 bundled, same package set as F99's build                        |
| Schema folder | Identical to F99's build                                           |
| Install files | 2,068 manifest files match, 0 unlisted                             |

The module packages and schema match F99's build, so this update runs no database or module
migrations. Putting the old program back would have been safe at any point.

## Update path

The product's own updater was not used. It needs a signed https update feed and a new version
number, and this task may not make signing keys. The package installer never replaces an
installed version. So the swap followed the brief's fallback:

1. Stop only the live server's service. All of its processes and its database stopped with it.
2. Copy the whole program folder to scratch (2,077 files, identical) and register the copy
   for cleanup.
3. Move the installed version folder aside and move the new one in under the same version
   name. The startup check binds the version name, so it must stay 7.0.0. The stable launcher
   was left in place: its source did not change, and its upgrade belongs to the system package.
4. Start the service.

Downtime was 16 seconds.

## Data before and after

Each snapshot read every table's row count and a digest of its rows, the installed modules
and the three data folders, read-only, against the running server.

| Snapshot | Tables |      Rows | Modules | Folders (modules / notes / vault) |
| -------- | -----: | --------: | ------: | --------------------------------- |
| Early    |    376 | 4,668,132 |      16 | 100 / 5,440 / 1,812               |
| Before   |    376 | 4,668,130 |      16 | 100 / 5,440 / 1,812               |
| After    |    376 | 4,668,130 |      16 | 100 / 5,440 / 1,812               |

- Early to before, 45 minutes of normal running with no change to the program: job queue
  rows 5 → 3 and the schedules table's contents changed.
- Before to after: the same two tables changed contents with equal counts. Both are the job
  queue the server works through while it runs. No other table changed, including sessions
  and migration records, so no session ended and no migration ran.

## Not proven

- The Claude sign-in link on the live server. Every session ended in the move, so opening the
  sign-in screen needs Ben's Moss sign-in. This report only shows that the fix is in the
  installed build. Ben signs in to Claude himself.
- The system package is still not installed. Moss runs from the user-level copy, as after F99.
