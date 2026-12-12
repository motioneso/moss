# Phase 8 F39: Windows debug packaging and adapter preparation (JS-597)

Partial delivery under the task's one-session rule. The optional debug MSVC
packaging path and host-tested Windows adapters are prepared. GitHub did not
start the requested packaging run, so no debug installer was produced in this
session and none of the 15 Windows rows was executed or promoted.

## Packaging and provenance

The existing Windows packaging workflow had no fixture input. It now accepts
`fixture_debug`, default false. An enabled run first builds and uploads the
ordinary release installer using the unchanged `ci-build.ps1`, then builds a
debug `moss-server` with `fixture-web`, copies the validated release stage and
replaces only its server. It packages that copy separately as
`Moss-7.0.0-debug-setup.exe`; the remaining programs, modules and assets come from
the same release build. The runner must be x64 Windows MSVC. Both fixture helpers
are also built for the separate debug artifact.

The optional path records the paired source commit, both run IDs, both installer
SHA-256 values and both server hashes in `paired-build.json`. Both installer run
IDs will be the same because one invocation builds them together. It checks that
the release installer is byte-identical before and after the debug work. A fixture
request ignores `native_run_id`, preventing reuse of an older release artifact.

Actual run requested here:

| Item                          | Recorded state                                                                                                       |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Packaging run                 | [49002739684](https://github.com/motioneso/moss/actions/runs/49002739684), `workflow_dispatch`, `fixture_debug=true` |
| Source commit                 | `6d626b0853265fecfa1465240a435fb5353ae026`                                                                           |
| Release run / debug run       | Both requested in run 49002739684; still queued at the last check                                                    |
| New release installer SHA-256 | Unavailable: its Windows build has not started                                                                       |
| Debug installer SHA-256       | Unavailable: its Windows build has not started                                                                       |
| Paired manifest               | Not produced; no synthetic hashes are substituted                                                                    |

The queued run targets the packaging commit above, not the final PR head. Later
changes add adapters, tests, documentation and test discovery; before guest proof,
re-dispatch on the final head or verify the full intervening diff contains no
packaged product or packaging-build changes.

F37's previously tested release is from run **48843873612**, commit
`fceb6b6e4c980d9340b113ba7fb867fac3ad37e2`, SHA-256
`8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127`.
Those identifiers are inherited from the [F37 report](2026-12-12-phase8-f37-windows-defender-and-release-rows.md),
not rehashed here. It is **not** paired with F39's requested build.

Host tests establish that the release stage is unchanged and only the copied
server and its inventory digest change. A test also changes the release installer
during a simulated compiler invocation and observes refusal to issue a paired
record. These are host contract checks using synthetic file bytes; they do not
prove native compilation, an actual installer hash, or release-installer byte
preservation on Windows. PowerShell execution and MSVC compilation remain untested.

## Windows adapter preparation and host checks

`guest_windows_debug.py` selects exactly F23's 15 debug rows and calls the existing
checkers with Windows authentication, instance and SQL seams. Raw TCP relays put
host control, Google, Outlook, Plaid, model, push, IMAP and SMTP services on guest
loopback. Each invocation saves the debug fixture settings, explicitly starts the
Windows service with the push redirect environment, and stops it before the
relays close. The environment applies to that start, not a later scheduled logon.

The task copied F27A's Google/Outlook binaries and F31's Plaid/corrected-date mail
binaries into its own scratch folder, without editing the originals. The host
smoke test drives real peers through all eight channels:

- Google accepts the valid token request, rejects a wrong secret, and returns the
  event planted through its control protocol and Calendar API.
- Outlook's helper protocol answers with its synthetic account; signing out
  changes the real reply to `sign-in-needed`.
- Plaid accepts valid credentials and rejects the wrong secret through its
  original-host-prefixed request path.
- TLS mail accepts an IMAP APPEND, reads its exact subject back using UID FETCH,
  and rejects the wrong password. A separate TLS SMTP send is accepted. F31's
  mail peer records SMTP sends without adding them to the inbox, so the adapter
  plants incoming mail using dated IMAP APPEND, as F31 did; plain GreenMail still
  uses SMTP intake.
- Model embeddings and a push POST reach their peers. The existing push judge
  accepts that receipt with its matching test delivery key and rejects the same
  receipt with a different test key. This is host checker sensitivity, not a
  worker delivery or a changed Windows database result.
- All eight relay listeners close afterward.

The first smoke script used the wrong Outlook and Plaid request shapes and an
unsupported IMAP command; those failed attempts are retained in scratch and
excluded. Reading the existing peer protocols corrected the script. The mail
probe also exposed the SMTP/intake distinction above, which the adapter now follows.

A separate real regression reproduces an adapter failure: after serving traffic,
the original relay cannot reopen its fixed port (`Address already in use`). The
same test passes after enabling address reuse on Linux and exclusive port ownership on Windows.
A second live listener is refused in the host test. This was
observed on the Linux host; Windows reuse behavior remains unproven.

The [adapter run sheet](../../../rust-spike/cutover/parity/WINDOWS-DEBUG.md) records
the config, commands and prerequisites. Push planting needs an already available
Node executable; its envelope key ID comes from the instance settings, defaulting
to the worker's `v1` when absent. Neither was verified on
Windows. Per-row saved-effect controls and attributed outbound receipt windows
still need Windows adapters; a positive checker result alone must not qualify a row.

## Windows numbers and remaining rows

F39 adds **zero** Windows passes. The accepted F37 baseline remains **99 pass /
0 fail / 19 incomplete of 118**, or **101 / 0 / 19 of 120** with inherited Windows
diagnostics. These are cumulative results across builds, not a fresh one-build run.

| Still incomplete                               | Why it remains unproven in F39                                                                                                                               |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `job:calendar:calendar-day-plan-apply`         | No completed debug package, Windows apply execution or saved-effect control; the existing briefing reservation fixture may also need F32's specific adapter. |
| `job:connectors:calendar-monitor`              | No completed debug package or Windows run/control pair.                                                                                                      |
| `job:connectors:email-refresh-google`          | No completed debug package or Windows run/control pair.                                                                                                      |
| `job:connectors:google-sync`                   | No completed debug package or Windows run/control pair.                                                                                                      |
| `job:connectors:google-sync-sweep`             | No completed debug package or Windows run/control pair.                                                                                                      |
| `job:connectors:outlook-calendar`              | No completed debug package or Windows run/control pair.                                                                                                      |
| `job:finance:finance.connect-poll`             | No completed debug package or Windows bank connection/control pair.                                                                                          |
| `job:finance:finance.sync-run`                 | No completed debug package or Windows connected-bank sync/control pair.                                                                                      |
| `job:meetings:meetings.recording-notice`       | No completed debug package or Windows model/notice/control pair.                                                                                             |
| `job:host:chat.deliver-reminder`               | No completed debug package or Windows push prerequisites, delivery and saved-result control.                                                                 |
| `job:host:chat.heartbeat-notify`               | No completed debug package or Windows push prerequisites, delivery and saved-result control.                                                                 |
| `job:host:connectors.email-refresh-account`    | No completed debug package or Windows run/control pair.                                                                                                      |
| `job:host:connectors.google-sync-continuation` | No completed debug package or Windows continuation/control pair.                                                                                             |
| `job:host:notifications.push.deliver`          | No completed debug package or Windows push prerequisites, delivery and saved-result control.                                                                 |
| `job:host:notifications.push.summary`          | No completed debug package or Windows push prerequisites, delivery and saved-result control.                                                                 |

The coordinator's extra `host:system.upgrade-check` and
`host:system.upgrade-notify` rows were not attempted; they remain incomplete and
still need the signed-feed Windows adapter and their own controls. Commitments
extraction and person-memory remain the two previously accepted incomplete rows.
The unsigned-installer Defender finding from F23 remains open as F37 describes.

## Local validation and cleanup

- Windows package tests: **46 passed**, including stage-copy and installer-mutation controls.
- Existing Windows package guard-removal controls: **24 passed**.
- Parity tests: **308 passed**; this includes eight adapter tests and real relay-reopen/exclusive-listener checks.
- Fixture tests: **11 passed**.
- Workflow concurrency/deadline tests: **48 passed**.
- Scoped Prettier and `git diff --check` passed.
- The retained scratch host smoke results record the actual peer requests and cleanup.

No local Cargo build or target folder, VM, product server, production connection,
live development database, or Defender modification was needed. Host peer processes
and fixture servers were stopped and their claimed ports released. Scratch logs,
copied peer binaries, scripts and receipts remain under the task's assigned scratch
folder, outside commits. The temporary dependency symlink used for the scoped
repository checks was removed before delivery.

## Not done / not proven

Completed MSVC artifacts and paired hashes; native PowerShell execution; debug
installer installation; all 15 Windows row/control/recovery sequences; the two
upgrade rows; Windows Node/key-ID compatibility; per-row receipt attribution;
Windows relay restart behavior; physical hardware; and a fresh complete Windows
qualification remain unproven. No VM was booted while waiting for an unavailable
package. The queued run can produce the paired provenance when GitHub resumes;
download it and verify its hashes before any later guest proof.
