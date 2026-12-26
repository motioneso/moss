# Phase 8 F15 Windows backup right after a fresh install (JS-571)

F12 (JS-565) made backups skip two lock files held by `moss-server.exe` (`module-install.lock` and `modules/modules/host.lock`). Its Windows runs used the older installer, so the fix was unverified on a fresh build. This run checks it.

## Result

| Run                                                             | Installer SHA-256                                                  | Backup attempts right after owner setup                                                                         |
| --------------------------------------------------------------- | ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| Fixed build (MSVC, GitHub run 48843873612, branch of this task) | `8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127` | First attempt passed: backup-create and backup-verify both pass.                                                |
| Control, older installer (no skip)                              | `5749aad54617a206fb3f59c1e24e5a9846b06f764d5201edddc6676085412aa3` | Attempt 1 failed (`app_backup_failed os_error=33`). Attempt 2 failed (`app_backup_database`). Attempt 3 passed. |

## Evidence that the window was real

In both runs a watcher read the lock files while the backup ran.

| Run     | Guest clock | File                        | Result   | Holder            |
| ------- | ----------- | --------------------------- | -------- | ----------------- |
| Fixed   | 20:38:27    | `module-install.lock`       | error 33 | `moss-server.exe` |
| Control | 21:02:39    | `module-install.lock`       | error 33 | `moss-server.exe` |
| Control | 21:03:05    | `modules/modules/host.lock` | error 33 | `moss-server.exe` |

In the fixed run the backup started in the same one-second clock tick in which the watcher saw `module-install.lock` held, and it passed. The watcher saw only that lock in this run. The control's first failure was `os_error=33` (the F12 signature) and the second was `app_backup_database`. The server log names no file for either, and its lines carry no timestamps, so each error is matched to an attempt by order. The control's first backup started 2 s before the watcher first saw a held lock, and its second started 4 s after the watcher saw the host lock held.

## Method

- Windows 11 guest on a throwaway overlay of the clean browser-pre-Moss snapshot, one guest at a time, 4 GB RAM. Guest agent ran at standard (medium) integrity, because Moss refuses to run as administrator.
- Installer from the build, then the app's own first run: "This computer", recovery key shown and confirmed, server started. The backup was requested as soon as `running.json` appeared.
- Control used a fresh overlay and the older installer. Its first-run state came from deleting the instance folder and repeating the same app first run.

## Not proven

- The fixed run used the app's first run. The test helper that creates an instance (`instance-fixture.exe`) is the old build and does not work with the new installer (database start fails with os error 32), so the F12 helper path was not repeated on the new build.
- The control's first setup used that helper and left the server unstarted. The instance was deleted and recreated through the app before the measured run. Its installer is still the older one.
- One fixed run and one control run. The fixed pass is a single first-attempt success, not a statistical result. The control timing varies run to run (F12 saw two failures then a pass, this run the same).
- Other locks named in the F12 report (`module-operations/<id>.lock`, `.moss-notes.lock`) were not exercised.
- The control installer hash is the hash of the host file the harness staged. The guest copy was not re-hashed before shutdown.

- `modules/modules/host.lock` was never seen held in the fixed run, so the fix for that file was not tested against a live hold.
- The watcher clock has one-second resolution, so "same tick" shows the events were close, not that the backup read the file while it was locked.
- The build details (MSVC, run number) and the control label come from the build workflow and the harness, not from the evidence files.
