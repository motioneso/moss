# Phase 8 F108: Claude sign-in showed no sign-in link on the live server

Status: **Fixed and proven live.** Add Claude shows the sign-in link again, and the owner signed in on the live server.

Scope: the live Linux install updated by F105. Counts, exit codes and pass/fail only. No links,
codes or tokens appear here.

## Symptom

Add Claude opened the sign-in dialog with its steps and the code box, but no "Open sign-in page"
button, in a browser and in the desktop app. The server log said nothing about sign-in.

## Cause

The server looks for the `claude` program in a fixed order and finds it in `/usr/local/bin`. On
this box that entry is a link to `~/.local/bin/claude`, which is itself the standard Claude
installer's link into `~/.local/share/claude/versions/<version>`.

The sign-in runs Claude inside the Landlock sandbox (`moss-confine`). The sandbox granted read
access to the folder of the path the server found (`/usr/local/bin`), not to the folder of the real
file. Landlock checks the real file, so the kernel refused to start it:

```
moss-confine: could not start /usr/local/bin/claude: Permission denied (os error 13)
```

The launcher exited at once, Claude never printed its sign-in link, and the sign-in code kept
answering "awaiting authorization" with no link. It logged nothing and did not notice the program
had ended. Each of the owner's attempts left an ended, unreaped `moss-confine` process under the live
server.

The chat runner already allowed the real folder. Only the sign-in path used the link's folder.
The standard Claude installer always installs a link into a versions folder, so this is a product
bug for normal users, not a quirk of this box. JS-666's report does not record where its test
server found Claude.

## Fix

- One helper, `confine::program_folder`, returns the real file's folder. The chat runner and the
  sign-in sandbox both use it.
- The terminal reports the exit code of an ended program and reaps it.
- When the sign-in program ends with no link, or with no login after the code, the dialog shows an
  error with "Try again" instead of waiting.
- The sign-in steps use the detailed log added by JS-677 (component `agent-signin`). This fix adds
  where the program was found and its real folder, the exit code when it ends, whether a link was
  ever seen, the kind of start failure, and a fixed reason when the sandbox refused to start the
  program. The log never carries a link, a code, a token or the program's screen output. A refusal
  reason is reported only when the launch failed before the agent ran, nothing was typed and no
  link appeared.

## Tests

| Test                                                           | Before fix                              | After fix |
| -------------------------------------------------------------- | --------------------------------------- | --------- |
| Real `moss-confine` starts a program reached through a link    | Fails: same "Permission denied" as live | Passes    |
| Sign-in sandbox read list holds a linked program's real folder | Not run on the old code                 | Passes    |
| Terminal reports exit code 3 from `sh -c 'exit 3'`             | New                                     | Passes    |
| A refused launch is logged as a fixed reason                   | New                                     | Passes    |
| No refusal is reported once a code was typed or a link seen    | New                                     | Passes    |

## Review

Two rounds. Round 1 found three majors, all fixed: an echoed code could have reached the log
through the launcher-line filter; an unknown agent name from the request was logged raw; and the
existing-login shortcut logged success when saving its models failed. Round 2 found no blocker or
major.

After both rounds, main gained JS-677's detailed log on the same lines. The merge moved this fix's
log lines onto that log and replaced quoted launcher lines with fixed reasons, which removes the
round 2 minor. The merged code has had no third review round, because the limit is two.

## Live update

Built from the merge of this branch with local main (`6893d180d`), so the live server also gets
JS-677's detailed log. Same path as F105: stop only the live service, copy the program folder
(2,234 entries, equal), swap the version folder, start with a 90-second health check and a
rollback script.

| Item            | Value                                                              |
| --------------- | ------------------------------------------------------------------ |
| Package         | `moss-launcher_7.0.0_amd64.deb`                                    |
| SHA-256         | `dd385a11e62989012d830824db205ed9b17db3da0eb9a9fea22951e5256db42f` |
| Build time      | 49 minutes                                                         |
| Install files   | 2,068 manifest files match, 0 unlisted, 0 missing                  |
| Changed files   | the seven programs, the web app and its wasm, the manifest         |
| Schema, modules | Identical to the installed ones; no `.sql` changed since F105      |
| Running server  | Same SHA-256 as the built server program                           |

The first start failed. The generated service allows three starts in its lifetime
(`StartLimitBurst=3`, no interval), and three restarts earlier that day had used them, so systemd
refused the start before the program ran. The rollback script hit the same refusal. The product's
own start runs `systemctl reset-failed` first; the hand-run update scripts did not. With
`reset-failed` added to both scripts, the swap was rerun and the server answered 2 seconds after
start. The live server was down about two minutes. Any later hand-run update must reset the
counter before starting.

A read-only snapshot of the database, modules and data folders was taken before the stop and
after the start:

| Snapshot | Tables |      Rows | Modules | Folders (modules / notes / vault) |
| -------- | -----: | --------: | ------: | --------------------------------- |
| Before   |    376 | 4,668,036 |      16 | 100 / 5,440 / 1,812               |
| After    |    376 | 4,668,036 |      16 | 100 / 5,440 / 1,812               |

373 tables are identical and no row count changed. Three tables changed content at the same
count: the job queue, its schedules and the desktop notification devices, which a running server
updates on its own. Modules and folder digests are equal. The after snapshot started before the owner's
sign-in, so it does not include his new Claude login.

## Live proof

The owner pressed Add Claude in the live app after the update and finished the sign-in himself. The
detailed log, read without changing anything, showed each step (times relative to the first line):

| Time   | Step                     | Detail                                                                                    |
| ------ | ------------------------ | ----------------------------------------------------------------------------------------- |
| 0.0 s  | begin                    | Claude found at `/usr/local/bin/claude`, real folder in the user's Claude versions folder |
| 0.02 s | sign-in-program-started  |                                                                                           |
| 0.5 s  | authorization-link-ready | link passed the Claude address check                                                      |
| 37.1 s | code-sent                |                                                                                           |
| 38.3 s | token-received           |                                                                                           |
| 38.6 s | signed-in                |                                                                                           |

Before the fix the same click logged nothing and never produced a link. The server only reports
a link once it passes the allowlist of Claude sign-in addresses, so the button pointed at
Claude's real sign-in page.

## Not proven

- The "program stopped before it gave a sign-in link" error and the sandbox refusal reason were
  not seen live, because the live launch now succeeds. Unit tests cover the reason mapping only.
- The sign-in sandbox's read-list unit test was written with the fix and not observed failing on
  the old code. The sandbox test in the agents package was observed failing first.
- Codex sign-in was not exercised. It shares the sandbox change and the closed-program handling.
- macOS and Windows have no sandbox launcher, so they are unaffected and were not tested.
- The merged code (this fix folded into JS-677's log) had no third review round.
