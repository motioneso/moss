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
- The merged code (this fix folded into JS-677's log) was reviewed in round 3, after the live
  sign-in, not before it.

## Follow-up: chat failed after the sign-in

### Symptom

- After the owner signed in to Claude, every chat message failed within half a second.
- The model picker listed models from providers that were not connected.
- The picker showed both "Claude" and "Anthropic" groups, and choosing a model from either failed.

### Cause

- The server held two active Claude subscription entries for the owner.
  - "Anthropic", imported from the old server. It is the instance default and holds only the old
    "signed in elsewhere" marker, with no token.
  - "Claude", an older entry the new sign-in reactivated. It holds the real token.
- Neither entry is an API key. Both are the same Claude subscription.
- Chat ranks the instance default first, so it chose the tokenless "Anthropic" entry. Claude
  started with no token and stopped with "not signed in".
- The sign-in saved its token on the oldest Claude entry of any status, not on the one chat uses.
- The picker listed every model on every active provider. That included entries chat cannot run
  (Google, the decision model, a signed-out OpenCode entry) and the tokenless entry.
- Choosing a model ran an HTTP check against the plain model API and refused the model if it
  failed. Chat with a Claude sign-in runs the Claude program, so that check tests a path chat
  never uses. The two refusals in the log after the sign-in were most likely this check.

### Fix

- One rule decides whether chat can run an entry now. A chat agent must exist for it, and it must
  hold a real token. Codex counts when its shared login file is usable.
- Chat prefers entries that pass the rule. A lone entry that fails still names the agent, so the
  error still says to sign in again.
- The picker lists only models on entries that pass, and "chat ready" means the same. Both
  model-choice routes refuse the rest.
- A Claude sign-in model still runs the HTTP check, but a failure no longer refuses it. Summaries
  go over HTTP, so a pass lets the model write summaries and a failure keeps it chat-only. Codex
  stays chat-only, as before.
- A sign-in saves its token on the active, most recently used assistant entry for that agent and
  gives it the agent's name. When no entry chat can run existed, the sign-in switches on a default
  model.
- The log records which way chat got its credential and whether a token was present, after the
  chat program accepts it, and each refused or chat-only model choice. It never records the value.

### Tests

- Two new tests were observed failing against stubs, then passing.
  - Chat prefers a signed-in entry over an imported default, and keeps a lone unready entry.
  - Only entries chat can run count: a real token passes; the imported marker, an agent with no
    chat program, a provider kind chat cannot use, and Codex without a login fail.
- Full server test set: 130 passed, 3 ignored. Clippy is clean with warnings denied.

### Review

Round 3 (agy, Gemini 4 Neon) covered the merge into JS-677's log and this follow-up. It found no
secret in any log line.

| Level | Finding                                                                        | Outcome |
| ----- | ------------------------------------------------------------------------------ | ------- |
| Major | A Claude sign-in model got summaries with no check                             | Fixed   |
| Major | A new sign-in kept chat on a tokenless entry when no new model was switched on | Fixed   |
| Minor | The credential line was logged before the chat program accepted it             | Fixed   |
| Minor | The sign-in target did not exclude non-assistant entries                       | Fixed   |
| Minor | A typed-in API key entry counts as ready before anyone checks the key opens    | Left    |
| Minor | A Codex personal login counts only after it is copied to the shared login file | Left    |

### Live update

Same recipe as above, commit 56d8c596c. The staged version folder matched its manifest (2,068 files,
no mismatch). Only the server program and the manifest differed from the installed folder. The
server was down about 3 seconds.

| Snapshot | Tables |      Rows | Modules | Folders (modules / notes / vault) |
| -------- | -----: | --------: | ------: | --------------------------------- |
| Before   |    376 | 4,667,932 |      16 | 100 / 5,440 / 1,812               |
| After    |    376 | 4,667,933 |      16 | 100 / 5,440 / 1,812               |

372 tables are identical. The one new row is a queued job. Three more tables changed content at the
same count: job schedules, the proactive monitor state and the desktop notification devices, which a
running server updates on its own.

### Live proof

Ben used chat on the live server after the update, at 22:41 and 22:42.

| Check                                                  | Result                         | Pass |
| ------------------------------------------------------ | ------------------------------ | ---- |
| Ben reports chat answers                               | Confirmed by Ben               | Yes  |
| Ben reports the model picker lists only Claude         | Confirmed by Ben               | Yes  |
| Chat turns requested / started / finished (server log) | 2 / 2 / 2                      | Yes  |
| Credential lines for the Claude agent, owner path      | 2 of 2 turns                   | Yes  |
| Runner "agent not signed in" lines since the update    | 0 (runner log has no new line) | Yes  |
| Server error or warning lines since the update         | 0                              | Yes  |

### Not proven

- The log cannot show whether a token went with the credential. The diag log redacts any field named
  `token`, so the line reads `[redacted]` instead of `present`. Chat answering is the evidence that it
  did.
- The sign-in target query and the model picker filter have no database test. Only the live run and
  Ben's report cover them.
- The 422 that chat returned before this fix was traced to the tokenless imported entry from the
  config and the runner log. No request line names the route, so the link is inferred.
- Review minors 3 and 4 above are left as they were.
