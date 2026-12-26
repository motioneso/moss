# Phase 8 F12 Windows restore, sharing, voice and backup locks (JS-565)

The two Windows 11 guests used disposable 4 GB overlays and the same MSVC installer as F11. Its SHA-256 was `5749aad54617a206fb3f59c1e24e5a9846b06f764d5201edddc6676085412aa3`. All machine results below concern that installer. The Rust file-selection regression runs against this branch.

## Windows runs

| Run                              | What happened                                                                                                                                                                                                                                                                                   |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Positive restore and sharing     | Machine B restored A’s backup, signed in as the original owner and observed the damaged-archive refusal before restoring. Sharing allowed the signed-in read only between enabling and disabling it.                                                                                            |
| Wrong recovery words             | The damaged archive was refused using its original words. The final attempt then supplied two swapped words to the intact archive. Edge displayed `app_backup_wrong_key`, the destination remained empty, and only the restore row failed. Sharing passed.                                      |
| Sharing left off                 | Machine B was refused twice. Fresh link-layer resolution identified machine A. Enabling sharing then allowed the same signed-in read, and disabling it closed access again. Only the sharing row failed. Restore passed.                                                                        |
| Voice in Main, then another chat | The real host job and runner saved the reserved reply in Main. With another drawer chat selected, the job completed, the request remained queued without a reply, and a new offer for that request carried one 15-second wait unit. The control failed the voice row for that specific outcome. |

The initial positive run read the cached ARP entry. The later sharing-off control actively resolved the neighbour and repeated the signed-in probe after enabling sharing. The install package was the same across runs.

## Scope

The voice fixture starts with a stored transcript and a local model response. Its observable result is a saved reply in Main. The control checks for a deferred offer and an absent reply directly. The normal reply assertion ran only in the positive case. Microphone capture and speech recognition are outside this row. The sharing client was a second Windows computer. A physical phone and mixed installer versions were outside these runs.

## Windows backup failure after owner setup

On the original installer, the backup endpoint returned HTTP 422, and the server logged `backup failed at capture: app_backup_failed os_error=33`. On a fresh instance the first two attempts failed. The third created and verified the archive. The saved server log contains three error-33 lines. The driver recorded two failed requests, and the log has no request identifiers to account for the additional line. During those attempts the probe called Windows ReadFile and asked Restart Manager which process held each unreadable file. Tasklist matched the PID for both files to the same server executable.

| Guest clock | ReadFile | File relative to the instance | Restart Manager and tasklist |
| ----------- | -------- | ----------------------------- | ---------------------------- |
| 02:59:39    | error 33 | `module-install.lock`         | `moss-server.exe`, PID 5476  |
| 03:00:13    | error 33 | `modules/modules/host.lock`   | `moss-server.exe`, PID 5476  |

Both belong to Moss. The bundled-module bootstrap locks the first file in `module_bootstrap::prepare`. The module installer takes the second in `store::Installer::disk_lock`. The backup used to enumerate both. The fix skips those two runtime paths while preserving user files elsewhere, including files named `host.lock`. The server log omits filenames, so the observations identify both unreadable candidates without assigning a particular HTTP failure to just one of them.

## Checks and limitations

The five focused Python suites passed 70 tests, the app-map suite passed 23, and ESLint passed for the backup declaration. The Rust backup crate passed 58 tests with two ignored. With both exclusions removed in an isolated build, the regression failed: both runtime paths appeared alongside the two expected user files. With the exclusions present, only the user files appeared and the same test passed. A freshly packaged Windows installer containing the fix was outside this run. The Windows setup failures above were observed on the original installer.

Two other locks merit separate Windows tests. An install with an operation ID holds `module-operations/<id>.lock`. A linked Notes folder uses `.moss-notes.lock` on Windows. A backup that enumerates either file while it is byte-locked could still fail. Neither path appeared in the recorded setup failures.
