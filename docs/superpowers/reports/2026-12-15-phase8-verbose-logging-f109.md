# F109: detailed logging while we build and test

JS-677, 2026-12-15. A Claude sign-in failed on a live server and `server.log` said nothing about
why. This change adds a detailed log level that records each step and each failure with its reason.
It ships on by default.

## Design

| Part              | Choice                                                                                                      |
| ----------------- | ----------------------------------------------------------------------------------------------------------- |
| Writer            | One module, `safety_core::diag`. No new crate, so no lockfile churn across the workspaces.                  |
| Line shape        | `{"level":"debug","component","step","failed"?,...fields,"time"}`                                           |
| Output            | Server: standard error, which the launcher already redirects into the instance's `server.log`.              |
| Switch            | Sharing page, row "Detailed logging". Admin only. `PUT /api/network/logging` with `{"detailed": bool}`.     |
| Where it is saved | `<instance>/logging.json`. A missing or unreadable file means on.                                           |
| Why not `Config`  | The network config refuses unknown fields, so a new key there would break a rollback to an older build.     |
| Failure text      | Every failure carries a fixed phrase. Error text, URLs, queries, headers and reply bodies are never logged. |
| Named values      | Short kinds, counts and status numbers only. Each is passed through the text redactor and cut to 120 chars. |
| Rotation          | A file past 8 MiB is copied to `<name>.1` (then `.2`) and emptied. A 60-second sweep covers two files.      |

The sweep covers `server.log` and `runner.log`. `database.log` is not swept because its launcher reopens it empty at each start instead of appending. Copy-then-empty is used because the
launchers hand an append-mode file handle to the child, so a rename would leave the child writing
to the old file.

## What is logged

| Area                | Component            | Steps and failures                                                                                      |
| ------------------- | -------------------- | ------------------------------------------------------------------------------------------------------- |
| Agent sign-in       | `agent-signin`       | begin, program started, code sent, link ready, token received and saved, each refusal with its reason.  |
| Agent install       | `agent-install`      | started, installed, failed with a fixed reason.                                                         |
| Agent model list    | `model-discovery`    | list read with count, list refused with the HTTP status, timeout, connect failure.                      |
| Connector sign-ins  | `connector-signin`   | Google start, finish, each refusal branch, token refresh needing sign-in; mail check result (no login). |
| Modules             | `modules`            | startup attempt, success, failure; installer child started, finished, exit code; request failures.      |
| Updates             | `app-update`         | check and apply start, each step finished, each failure with the updater's fixed code.                  |
| Sharing and network | `network`            | which check refused (Host, sharing off, Origin, cross-site, no Origin), status, this computer or other. |
| Chat model calls    | `chat-model`, `chat` | call started, finished, refused (status), failed with a fixed reason; turn start, finish, failure.      |
| Desktop connection  | `desktop-connection` | connecting, connected, problem code, local server start failures.                                       |

## Desktop app log

The desktop app writes its own rotating file, `moss-app.log`, in its data folder. It is always on
and has no separate switch.

| Platform | File                                                                        |
| -------- | --------------------------------------------------------------------------- |
| Linux    | `$XDG_DATA_HOME/moss/moss-app.log`, else `~/.local/share/moss/moss-app.log` |
| macOS    | `~/Library/Application Support/Moss/moss-app.log`                           |
| Windows  | `%LOCALAPPDATA%\Moss\moss-app.log`                                          |

The local server the app starts keeps its own `server.log` under `servers/<instance>/` in the same
data folder.

## Secrets

`safety-core/tests/diag_secrets.rs` runs the detailed log over a flow whose values carry a marker
token in ten shapes: Bearer header, URL password, access and refresh token query values, a JSON
client secret, `token=`, `password:`, Cookie, Set-Cookie and `api_key=` in upstream text. It reads
back the real log file and asserts the marker is absent.

| Run                                          | Result                           |
| -------------------------------------------- | -------------------------------- |
| With the redaction in place                  | Pass                             |
| With both redaction steps removed (reverted) | Fail: "a secret reached the log" |

An earlier draft of the test used `invalid api_key <marker>` with a space. The redactor does not
mask that shape and the test failed. That is why log lines carry fixed phrases and never error or
reply text. A second test checks that the chat relay maps an error containing a marker to a fixed
reason.

## Not covered or not proven

- The chat runner is a separate program that does not link the logging module. Chat model calls
  are logged from the server side. The runner's own `runner.log` is rotated but not enriched.
- The `code=` form of an authorization code is not masked by the redactor. No code is ever put in a
  log field.
- Rotation was exercised in unit tests on Linux only. Copy-then-empty on Windows is unproven. A few
  lines written during the copy can be lost.
- `server.log` is not in the backup skip list, so backups include it. `server.log.1` and `.2` are
  removed from the staged copy during an update, as `server.log` already is.
- Nothing was run against a live server, and nothing was deployed.
- The Windows and macOS desktop builds were not compiled here. The new code uses no platform calls.
- The Sharing page switch was not clicked in a browser. The server route, the status field and the
  page script were compile-checked only. Saving the setting is covered by unit tests of the
  setting file.
