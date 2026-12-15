# F105: update prod to current main again

JS-673, run 2026-12-15 09:36-11:20 local time. Follows [F102](2026-12-15-phase8-prod-update-f102.md).
This run puts prod on local main `9da75d29f`, which adds the cross-site page-visit fix
([F104](2026-12-15-phase8-cross-site-link-f104.md)). Counts, digests and pass/fail only.

## Result

| Check                                | Result                                                          |
| ------------------------------------ | --------------------------------------------------------------- |
| Program swap                         | Pass                                                            |
| Port answers after                   | Pass: https 303 to sign-in, plain http 308, page worker 200     |
| Row counts                           | Pass: 376 tables, 4,668,014 rows before and after              |
| Table digests                        | 374 of 376 identical; 2 explained below                         |
| Installed modules                    | Pass: 16 before, 16 after, same versions and digests            |
| Folder digests                       | Pass: modules 100, notes 5,440, vault 1,812 files, all equal    |
| Module warm-up                       | Pass: done at start, no failures                                |
| "Waiting for owner setup" lines      | 0                                                               |
| Cross-site page visit (live)         | Pass: 403 before, 303 to sign-in after                          |
| Cross-site POST, fetch, API, Origin  | Pass: still 403 `origin_or_sharing_refused` before and after    |
| Claude sign-in link                  | See [Not proven](#not-proven)                                   |
| Rollback needed                      | No                                                              |

## Build

Same steps as F102, 2 build jobs.

| Item          | Value                                                              |
| ------------- | ------------------------------------------------------------------ |
| Commit        | `9da75d29f751f42c92ad199aaa10d1d8ecdb02ea` (local main)            |
| Package       | `moss-launcher_7.0.0_amd64.deb`                                    |
| SHA-256       | `09b82a16556f2b28c7a21505ac5a46057933ac8ea09d16aac8510c3cc9439970` |
| Build time    | 92 minutes (box under heavy load)                                  |
| Fix commits   | `ae4863ead` and `228992a55` are ancestors of the built commit      |
| Install files | 2,068 manifest files match, 0 unlisted, 0 missing                  |
| Schema folder | Identical to the installed one (module packages included)          |
| Database      | Identical to the installed one                                     |

Files that differ from the installed version: the app, server, update tool, in-package launcher,
web app and its wasm, and the manifest. Nothing in the schema or module packages changed since
F102, so the update runs no database or module migrations and putting the old program back was
safe at any point.

## Update path

The product's own updater needs a signed https feed and a new version number, and this task may
not make signing keys. The package installer never replaces an installed version. So, as in F102:

1. Stop only the live server's service.
2. Copy the whole program folder to scratch (2,234 entries, identical) and register the copy.
3. Move the installed version folder aside and move the new one in under the same name (the
   startup check binds the version name, so it stays 7.0.0). The stable launcher stays in place.
4. Start the service; a 90-second health check was set to trigger the rollback script.

The log shows stop, swap and start inside one second, and the server answering 2 seconds after start. The old version folder is kept for 14 days and
registered for cleanup.

## Data before and after

Each snapshot read every table's row count and a digest of its rows, the installed modules and
the three data folders, read-only, against the running server. The data folder was not copied.

| Snapshot | Tables |      Rows | Modules | Folders (modules / notes / vault) |
| -------- | -----: | --------: | ------: | --------------------------------- |
| Early    |    376 | 4,668,142 |      16 | 100 / 5,440 / 1,812               |
| Before   |    376 | 4,668,014 |      16 | 100 / 5,440 / 1,812               |
| After    |    376 | 4,668,014 |      16 | 100 / 5,440 / 1,812               |

- Early to before, about 95 minutes of normal running, no program change: diagnostic log
  records 131 → 0, job queue rows 4 → 7, and the contents of the schedules and proactive monitor
  state tables changed.
- Before to after: job queue and schedules changed contents with equal counts. Both are the
  queue the server works through while it runs. No other table changed, including sessions and
  migration records, so no session ended and no migration ran.

## Live probe of the fix

Requests to the live server with browser-style cross-site headers. Status codes only.

| Request                                  | Before | After                       |
| ---------------------------------------- | -----: | --------------------------- |
| Plain page visit                         |    303 | 303 to sign-in              |
| Cross-site page visit (navigate)         |    403 | 303 to sign-in (200 there)  |
| Cross-site POST                          |    403 | 403                         |
| Cross-site fetch (cors)                  |    403 | 403                         |
| Cross-site page visit to an API path     |    403 | 403                         |
| Cross-site page visit with a bad Origin  |    403 | 403                         |

The 403 bodies after are `origin_or_sharing_refused`, the same rule that refused before.

## Not proven

- The Claude sign-in link on the live server. Opening it needs Ben's Moss sign-in. Ben signs in
  to Claude himself.
- A real link click from another site, such as from the work laptop. The probe sends the same
  headers a browser sends, but not a browser.
- The system package is still not installed. Moss runs from the user-level copy, as after F99.
