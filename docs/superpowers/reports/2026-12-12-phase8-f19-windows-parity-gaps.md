# Phase 8 F19: remaining Windows parity rows (JS-575)

## Proof status

**Interim inventory; Windows proof pending.** No new Windows row has passed in F19.
The coordinator paused the one disposable VM for a box-wide speed test before the
installer or fixture rows ran. The host-only fixture-driver tests passed. This is
not qualification of that driver on Windows or a new same-build parity run.

The inventory reads runbook row 5, the F7, F11, F12 and F15 reports, the current
`parity_core.build_checklist`, job dispositions and existing row checkers. The
historical F7 baseline and model receipts are still present in the task scratch
storage; they were read to reconcile the numbers, not rerun or relabelled as F19.

## Windows numbers

| Evidence rollup | Pass | Fail | Incomplete | Total |
| --- | ---: | ---: | ---: | ---: |
| F7 baseline, including two Windows driver diagnostics | 63 | 0 | 57 | 120 |
| F7 baseline plus its model passes and F12 restore/sharing/voice | 79 | 0 | 41 | 120 |
| Same rollup, parity checklist only | 77 | 0 | 41 | 118 |

The two extra rows are `windows-job-kinds` and `windows-job-isolation`; both passed
in F7 and are excluded from the 118 parity rows. Thirteen F7 model passes replace
thirteen incomplete baseline rows. F12 adds restore, sharing and voice (three).
The earlier failed voice attempt is superseded by F12's positive and targeted
failing control. F15 reconfirms the two already-passing backup rows on a fixed
installer, so it adds no unique row. These totals combine historical evidence
across builds; they are **not** 77 passes on the fixed installer or a fresh rerun.
Accepted incomplete rows remain in the incomplete column.

## Every remaining non-pass parity row

All 41 rows below are incomplete in the evidence rollup. The reason records what
is missing now, rather than repeating F7's fallback text that a checker does not
exist. A checker in the repository is not Windows proof.

| Row | Missing proof and next control |
| --- | --- |
| `module:connectors:write` | Release proof needs a disposable mail server and a Windows loopback relay; connect, read back, then reject a wrong password. The shared checker exists in `parity_core.run_mail_write`. |
| `module:notes:write` | Release proof needs a folder offered by the Notes root route; save and read it back, then withhold the folder. F19 adds a Windows driver; guest run pending. |
| `module:web:write` | This is a read-only row: fetch a stable public page and check its text, then prove a private destination is refused. F19 adds a Windows driver; guest run pending. |
| `job:calendar:calendar-day-plan-apply` | Existing checker is in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Controls disable writeback and use another owner. |
| `job:commitments:commitments-extraction` | Accepted incomplete: legacy Notes and Chat providers return no candidates, leaving no effect to remove. No new decision is required; real extraction would need an approved feature spec. |
| `job:connectors:calendar-monitor` | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet. |
| `job:connectors:email-monitor` | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet. |
| `job:connectors:email-refresh-google` | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet. |
| `job:connectors:email-refresh-imap` | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet. |
| `job:connectors:email-refresh-sweep` | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet. |
| `job:connectors:google-sync` | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet. |
| `job:connectors:google-sync-sweep` | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet. |
| `job:connectors:imap-sync` | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet. |
| `job:connectors:outlook-calendar` | Checker exists in `job_rows_standins.py`; needs debug MSVC server, Outlook stand-in and Windows restart/relay adapter. Signed-out control must fail; no Windows run yet. |
| `job:finance:finance.connect-poll` | Checker exists in `job_rows_standins.py`; needs debug MSVC server, Plaid stand-in and Windows restart/relay adapter. Wrong Plaid secret must fail; no Windows run yet. |
| `job:finance:finance.sync-run` | Checker exists in `job_rows_standins.py`; needs debug MSVC server, Plaid stand-in and Windows restart/relay adapter. Wrong Plaid secret must fail; no Windows run yet. |
| `job:meetings:meetings.capture-maintenance` | Release checker exists in `job_rows_fixtures.py`; needs the speech fixture upload and a planted expired capture grant. Control keeps the grant live. F19 guest run pending. |
| `job:meetings:meetings.recording-import` | Release checker exists in `job_rows_fixtures.py`; needs local speech fixture and sealed fixture credential. Control stops speech. F19 guest run pending. |
| `job:meetings:meetings.recording-notice` | Debug evidence is allowed by the standing ruling. Existing checker is in `job_rows_standins.py`; needs a debug MSVC server and Windows stand-in adapter, including its no-reading control. |
| `job:news:news-refresh` | Release checker and public synthetic feed exist (`job_rows_fixtures.py`, `public_news_fixture.py`); Windows public-feed run and a targeted missing-story control remain unrun. |
| `job:news:news-revalidate` | Release checker and public synthetic feed exist; Windows run must observe an unhealthy source become healthy and fail when that saved effect is removed. |
| `job:notes:notes.sync` | Release checker exists in `job_rows_fixtures.py`; needs a linked note and the local embedding fixture. Control reads the other owner without the guard. F19 guest run pending. |
| `job:people:sync-person-memory` | Accepted incomplete: no shipped source provider produces person data and the handler writes no effect. No new decision is required; adding a provider is separate feature work. |
| `job:host:chat.deliver-reminder` | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control. |
| `job:host:chat.embed-turn` | Release checker exists in `job_rows_fixtures.py`; needs a planted turn and embedding fixture. Control stops the model. F19 guest run pending. |
| `job:host:chat.extract-facts` | Release checker exists in `job_rows_fixtures.py`; needs a planted preference and local model. Control reads the other owner without the guard. F19 guest run pending. |
| `job:host:chat.heartbeat-beat` | Release checker exists in `job_rows_fixtures.py`; needs local model and planted due heartbeat. Control reads the other owner without the guard. F19 guest run pending. |
| `job:host:chat.heartbeat-notify` | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control. |
| `job:host:chat.scheduled-read` | Release checker exists in `job_rows_fixtures.py`; needs local model and a scheduled task read. Control reads the other owner without the guard. F19 guest run pending. |
| `job:host:chat.scheduled-read-bookkeeping` | Release checker exists in `job_rows_fixtures.py`; needs the scheduled-read watchdog scenario. Control withholds the start schedule. F19 guest run pending. |
| `job:host:chat.summarize-conversation` | Release checker exists in `job_rows_fixtures.py`; needs a planted conversation and local model. Control stops the model. F19 guest run pending. |
| `job:host:connectors.email-refresh-account` | Combined mail and Google checker exists in `job_rows_standins.py`; both halves must pass. Needs debug MSVC server plus Windows mail/Google adapters; proving only mail does not qualify the row. |
| `job:host:connectors.email-refresh-dispatch` | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet. |
| `job:host:connectors.google-sync-continuation` | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet. |
| `job:host:integrations.classifier-prepare` | Release checker exists in `job_rows_fixtures.py`; needs a planted connection and local model. Control stops the model. F19 guest run pending. |
| `job:host:notifications.digest.compose` | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet. |
| `job:host:notifications.push.deliver` | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control. |
| `job:host:notifications.push.summary` | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control. |
| `job:host:proactive-scan-source` | Release checker exists in `job_rows_proactive.py`; needs the mail source as well as the other source plants. Controls are quiet-hours, source-off and nothing-planted; Windows adapter remains unrun. |
| `job:host:system.upgrade-check` | The old reason that no fixture exists is stale: `guest_upgrade.py` and `job_rows_upgrade.py` provide a signed-feed proof. Port Linux program lookup, TLS tools and service restart to Windows; stop-feed and older-release controls remain unrun. |
| `job:host:system.upgrade-notify` | Checker exists in `job_rows_upgrade.py`; same Windows signed-feed adapter is needed. Read the saved notice and deduplication result; stop-feed and older-release controls remain unrun. |

## Additional backup proof outside the row count

`modules/modules/host.lock` still needs a live byte-lock hold during backup on the
fixed build, with a control that fails for the lock rather than a setup timeout.
F15 observed only `module-install.lock` on its fixed run. Its older-installer
observations do not qualify the fixed host-lock path. The separate operation-ID
lock and linked Notes lock from F12 also remain untested; these are not extra
parity checklist rows.

## Agent work versus decisions

The two accepted incomplete rows above need no new ruling. Creating actual Notes
commitment extraction or a person source provider would be feature work: Ben
would need to approve that feature's scope, rather than count an absent effect as
a pass. Every other listed row has an agent-runnable path in principle; remaining
Windows adapters, a matching debug build and VM access are execution gaps, not
requests for Ben to waive them. No physical phone, microphone, speech recognition
or physical Windows computer has been tested by this task.

The existing Windows package workflow builds release installers only and exposes
no debug-profile dispatch input. The coordinator directed this session to leave
debug rows explicitly unproven in that case. This does not revoke the ruling that
debug push and recording-notice evidence may count when it is obtained.

## F19 preparation and checks

- Recovered the fixed installer from GitHub run 48843873612. Its SHA-256 matches
  F15: `8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127`.
  It has not yet been installed in the F19 VM.
- Cold-booted a disposable overlay exported from the clean browser-pre-Moss disk
  snapshot. No saved VM memory or old saved-state clock was restored. Guest clock
  verification before timed checks remains pending.
- Added `guest_windows_followup.py`: Windows Notes/Web setup plus selected existing
  release job checkers with local model and speech fixtures. The Windows pack now
  includes the already-owned model fixture source. This code is host-tested only.
- Before the pause, the existing parity directory passed 284 tests and the new
  fixture-driver suite passed 4 tests. Its live host tests show the model endpoint
  answering, refusing after the stop control, and closing fixture servers on an
  exception. No Rust compilation or product code change was made.

## Not done

- All new Windows positive/control pairs, including the fixed live host-lock hold.
- Mail, signed update-feed and public News Windows adapters and controls.
- Debug MSVC build and Windows debug stand-in/push adapter qualification.
- A fresh full Windows parity run on one product commit.

This report must be updated with actual guest receipts before any row is promoted.
