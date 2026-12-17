# Phase 8 F19: remaining Windows parity rows (JS-575)

Eleven previously incomplete Windows rows now have passing positives, targeted failing
controls and passing recovery runs on the fixed F15 MSVC installer. Backup creation
and verification also pass while a test process holds the real module host-lock path.
The repeated fact-extraction check remains an unresolved failure; 29 rows remain
incomplete. Runbook row 5 stays **Partly**.

Follow-up [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) reproduces the repeat
on Linux and fixes the fixture collision with owner-wide candidate deduplication.
Its Windows setup was blocked, so the Windows row and numbers below remain open.

This audit read row 5, the [F7](2026-12-10-phase8-f7-windows-msvc.md),
[F11](2026-12-10-phase8-f11-windows-restore-sharing-voice.md),
[F12](2026-12-11-phase8-f12-windows-restore-sharing-voice.md) and
[F15](2026-12-11-phase8-f15-windows-backup-fresh-install.md) reports, the current
118-row parity checklist, dispositions and row checkers. All 41 inherited non-passes
are accounted for below: 11 newly proven and 30 remaining non-passes.

## Windows numbers

| Evidence rollup                                           | Pass | Fail | Incomplete | Total |
| --------------------------------------------------------- | ---: | ---: | ---------: | ----: |
| F7 baseline, including two Windows driver diagnostics     |   63 |    0 |         57 |   120 |
| Historical F7 model passes plus F12 restore/sharing/voice |   79 |    0 |         41 |   120 |
| Same inherited evidence, parity checklist only            |   77 |    0 |         41 |   118 |
| F19 updated checklist rollup                              |   88 |    1 |         29 |   118 |
| F19 rollup plus the two inherited Windows diagnostics     |   90 |    1 |         29 |   120 |

These are cumulative evidence across builds, **not** a fresh full run on one build.
F19 qualifies a 13-row slice on the fixed installer: 11 new rows plus the two
already-passing backup rows. The failed fact-extraction repeat is shown as a failure,
not hidden in the incomplete column; its cause remains unisolated. Intentional failing
controls and superseded harness failures are separate from this rollup.

The two diagnostic rows are `windows-job-kinds` and `windows-job-isolation`, both
historically passed in F7. Thirteen F7 model passes replace thirteen incomplete
baseline rows; F12 adds restore, sharing and voice. F15 reconfirms the existing two
backup passes and therefore adds no unique row. Accepted incomplete rows remain
incomplete, never counted as passes.

## Fixed-build positive, control and recovery receipts

The receipt names below identify JSON captured from the real guest in this work.
Each listed row is **pass / fail / pass**; unrelated rows in a selected-job receipt
are not promoted. Proof excerpts are published in the task's proof recipe.

| Newly proven row                            | Positive receipt | Targeted failing control   | Recovered positive    |
| ------------------------------------------- | ---------------- | -------------------------- | --------------------- |
| `module:notes:write`                        | `setup-positive` | `setup-no-folder`          | `setup-recovered`     |
| `module:web:write`                          | `setup-positive` | `setup-private`            | `setup-recovered`     |
| `job:meetings:meetings.capture-maintenance` | `jobs-recovered` | `jobs-capture-control`     | `jobs-final-positive` |
| `job:meetings:meetings.recording-import`    | `jobs-recovered` | `jobs-speech-control`      | `jobs-final-positive` |
| `job:notes:notes.sync`                      | `jobs-positive`  | `jobs-notes-unguarded`     | `jobs-final-positive` |
| `job:host:chat.embed-turn`                  | `jobs-positive`  | `jobs-stop-model`          | `jobs-final-positive` |
| `job:host:chat.heartbeat-beat`              | `jobs-positive`  | `jobs-heartbeat-unguarded` | `jobs-final-positive` |
| `job:host:chat.scheduled-read`              | `jobs-positive`  | `jobs-read-unguarded`      | `jobs-final-positive` |
| `job:host:chat.scheduled-read-bookkeeping`  | `jobs-positive`  | `jobs-bookkeeping-control` | `jobs-final-positive` |
| `job:host:chat.summarize-conversation`      | `jobs-positive`  | `jobs-stop-model`          | `jobs-final-positive` |
| `job:host:integrations.classifier-prepare`  | `jobs-recovered` | `jobs-classifier-control`  | `jobs-final-positive` |

Control observations:

- Withholding the Notes folder gives HTTP 400, “Path does not exist or cannot be
  resolved”; restoring the folder passes. The private Web destination reads `blocked`;
  the public-page read passes again.
- Stopping the model prevents the expected saved embedding, summary or classifier
  preparation effect. Restoring a fresh fixture makes each row pass again.
- Removing the guarded read exposes the owner's saved heartbeat check-ins, scheduled
  report or note chunk to the second-account probe; the guarded positives expose none.
  These are the existing database-role probes, not a new frontend security claim.
- Keeping the scheduled-read lease live makes both watchdog wakes finish without a
  report: zero messages and `running,1`; the expired-lease positives recover exactly
  one report and finish `terminal,2`. `no-start-schedule` targets a different row and
  was discarded after it passed this checker.
- Stopping speech leaves recording import failed with no fixture transcript. The
  fresh speech fixture restores the saved transcript result.
- Replacing an expired capture grant with a future grant removes the expiry result:
  the control reads `revoked/recording-permission-revoked`, while positives read
  `revoked/expired`. This proves the expiry-reason check, not that every future grant
  stays approved.

The initial speech attempts crashed because the new driver omitted `speechMarker`;
those attempts are not passes or qualifying controls. The first classifier removal
attempt hit a duplicate synthetic connection name and is also discarded. Both
harness issues were fixed and rerun with the receipts above.

## Every remaining non-pass Windows row

There are 30: one unresolved failed repeat and 29 incomplete rows. Existing checkers
replace stale F7 fallback descriptions that no row had been written.

| Row                                            | Status            | Missing proof and next control                                                                                                                                                                                                                                                                         |
| ---------------------------------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `module:connectors:write`                      | Incomplete        | Release proof needs a disposable mail server and a Windows loopback relay; connect, read back, then reject a wrong password. The shared checker exists in `parity_core.run_mail_write`.                                                                                                                |
| `job:calendar:calendar-day-plan-apply`         | Incomplete        | Existing checker is in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Controls disable writeback and use another owner.                                                                                                                         |
| `job:commitments:commitments-extraction`       | Incomplete        | Accepted incomplete: legacy Notes and Chat providers return no candidates, leaving no effect to remove. No new decision is required; real extraction would need an approved feature spec.                                                                                                              |
| `job:connectors:calendar-monitor`              | Incomplete        | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet.                                                                                 |
| `job:connectors:email-monitor`                 | Incomplete        | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet.                                          |
| `job:connectors:email-refresh-google`          | Incomplete        | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet.                                                                                 |
| `job:connectors:email-refresh-imap`            | Incomplete        | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet.                                          |
| `job:connectors:email-refresh-sweep`           | Incomplete        | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet.                                          |
| `job:connectors:google-sync`                   | Incomplete        | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet.                                                                                 |
| `job:connectors:google-sync-sweep`             | Incomplete        | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet.                                                                                 |
| `job:connectors:imap-sync`                     | Incomplete        | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet.                                          |
| `job:connectors:outlook-calendar`              | Incomplete        | Checker exists in `job_rows_standins.py`; needs debug MSVC server, Outlook stand-in and Windows restart/relay adapter. Signed-out control must fail; no Windows run yet.                                                                                                                               |
| `job:finance:finance.connect-poll`             | Incomplete        | Checker exists in `job_rows_standins.py`; needs debug MSVC server, Plaid stand-in and Windows restart/relay adapter. Wrong Plaid secret must fail; no Windows run yet.                                                                                                                                 |
| `job:finance:finance.sync-run`                 | Incomplete        | Checker exists in `job_rows_standins.py`; needs debug MSVC server, Plaid stand-in and Windows restart/relay adapter. Wrong Plaid secret must fail; no Windows run yet.                                                                                                                                 |
| `job:meetings:meetings.recording-notice`       | Incomplete        | Debug evidence is allowed by the standing ruling. Existing checker is in `job_rows_standins.py`; needs a debug MSVC server and Windows stand-in adapter, including its no-reading control.                                                                                                             |
| `job:news:news-refresh`                        | Incomplete        | Release checker and public synthetic feed exist (`job_rows_fixtures.py`, `public_news_fixture.py`); Windows public-feed run and a targeted missing-story control remain unrun.                                                                                                                         |
| `job:news:news-revalidate`                     | Incomplete        | Release checker and public synthetic feed exist; Windows run must observe an unhealthy source become healthy and fail when that saved effect is removed.                                                                                                                                               |
| `job:people:sync-person-memory`                | Incomplete        | Accepted incomplete: no shipped source provider produces person data and the handler writes no effect. No new decision is required; adding a provider is separate feature work.                                                                                                                        |
| `job:host:chat.deliver-reminder`               | Incomplete        | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control.                                                                      |
| `job:host:chat.extract-facts`                  | Fail (unresolved) | First run passed. Both the attempted unguarded control and the repeated positive completed but found no source-linked owner fact; the control therefore did not isolate guard removal. No product regression is attributed yet. Investigate repeatability on a fresh fixture before claiming this row. |
| `job:host:chat.heartbeat-notify`               | Incomplete        | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control.                                                                      |
| `job:host:connectors.email-refresh-account`    | Incomplete        | Combined mail and Google checker exists in `job_rows_standins.py`; both halves must pass. Needs debug MSVC server plus Windows mail/Google adapters; proving only mail does not qualify the row.                                                                                                       |
| `job:host:connectors.email-refresh-dispatch`   | Incomplete        | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet.                                          |
| `job:host:connectors.google-sync-continuation` | Incomplete        | Checker exists in `job_rows_standins.py`; needs a debug MSVC server, Google stand-in and Windows restart/relay adapter. Wrong-client-secret or revoked-account control must fail the targeted row; no Windows run yet.                                                                                 |
| `job:host:notifications.digest.compose`        | Incomplete        | Release checker exists in `job_rows.py`, `job_rows_f5.py` or `job_rows_standins.py`; needs disposable mail service and Windows relay/restart setup. Wrong mail password, stopped mail service or disabled dispatch must fail its own row; no Windows run yet.                                          |
| `job:host:notifications.push.deliver`          | Incomplete        | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control.                                                                      |
| `job:host:notifications.push.summary`          | Incomplete        | Debug evidence is allowed by the standing ruling. `job_rows_push.py` has the checker; `guest_push.py` still uses Linux service environment setup. Needs a debug MSVC server, Windows adapter and no-subscription failing control.                                                                      |
| `job:host:proactive-scan-source`               | Incomplete        | Release checker exists in `job_rows_proactive.py`; needs the mail source as well as the other source plants. Controls are quiet-hours, source-off and nothing-planted; Windows adapter remains unrun.                                                                                                  |
| `job:host:system.upgrade-check`                | Incomplete        | The old reason that no fixture exists is stale: `guest_upgrade.py` and `job_rows_upgrade.py` provide a signed-feed proof. Port Linux program lookup, TLS tools and service restart to Windows; stop-feed and older-release controls remain unrun.                                                      |
| `job:host:system.upgrade-notify`               | Incomplete        | Checker exists in `job_rows_upgrade.py`; same Windows signed-feed adapter is needed. Read the saved notice and deduplication result; stop-feed and older-release controls remain unrun.                                                                                                                |

## Live host-lock backup proof

The fixed installer is from GitHub packaging run **48843873612**, SHA-256
`8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127`, matching F15.
The `backup-hold` receipt records this sequence:

| Held locks during request                             | ReadFile before / after          | Create                             | Verify                |
| ----------------------------------------------------- | -------------------------------- | ---------------------------------- | --------------------- |
| Actual `modules/modules/host.lock`                    | error 33 / error 33              | Pass                               | Pass                  |
| Same runtime lock plus ordinary user-file `host.lock` | error 33 / error 33 on user file | Fail: HTTP 422 `app_backup_failed` | Incomplete: no backup |
| User-file lock removed, same runtime lock still held  | error 33 / error 33              | Pass                               | Pass                  |

One outer byte-lock context spans all three attempts. The final strict receipt
validator accepts the captured attempts. This closes the fixed-build live hold of
the actual runtime path and demonstrates that an ordinary user file with the same
basename is still copied and can fail backup. The holder is explicitly the **test
process**, not the native installer; installer-owned timing remains unproven. The
operation-ID lock and linked Notes lock from F12 remain untested and add no checklist
rows. Backup adds no unique pass to the cumulative count.

## Setup, fixes and host checks

- One disposable Windows overlay came from the clean pre-Moss disk snapshot. After
  the coordinator's suspension, the guest clock was reset from the host HTTP Date
  before timed checks. The guest reported the resync at `2026-12-12T13:05:17Z` and
  the fixed installer's SHA before the proofs. All guest commands ran as the standard
  user; only the task-approved agent-folder Defender exclusion was used.
- Installer-only setup followed by the real app's first-run flow created this
  instance instead of using the old instance fixture executable. A firewall prompt and the
  native authorization dialog were answered before the server started. No recovery
  words or account password are in the report or proof.
- Added a Windows selected-row driver with local model/speech fixtures and packed
  the existing model fixture source. Fixed the missing speech marker, gave each
  synthetic classifier connection a unique name, added the live-lease control and
  made the backup receipt validator reject missing or mislabelled successes.
- Host regressions were observed failing before each relevant fix and passing after.
  The speech test checks the actual fixture transcript; the classifier test repeats
  the checker against the owner/name uniqueness contract; the watchdog test retains
  both wakes while withholding lease expiry; lock tests require native lock evidence
  and release on exceptions.
- `python3 -m unittest discover -s rust-spike/cutover/parity`: **296 passed**. This is
  284 existing tests plus 12 new tests. No Rust product code or JavaScript/TypeScript
  changed and no Rust compilation was needed.
- The VM is shut down and undefined, its disks removed, the task command server
  stopped and both claimed host ports released. No task target folder remains.

## Agent work versus decisions

Person-memory remains incomplete because no shipped source produces person data;
Ben would need to approve a source-provider feature before an effect can be tested.
Commitments extraction remains incomplete because the shipped Notes/Chat providers
produce no candidates; Ben would need to approve real extraction feature scope.
These are the standing accepted incomplete cases, not new requests for a ruling.

The existing Windows packaging workflow emits only release installers and has no
debug-profile dispatch input. The coordinator agreed to leave debug rows explicitly
unproven under that constraint. A separate debug package task would enable their
agent proofs; debug push and recording-notice evidence is still allowed to count.
Mail, public News, signed update-feed and the facts repeat are agent execution or
fixture-investigation gaps, not reasons to ask Ben to waive a failed check.

## Not done

- Resolve the failed fact-extraction repeat and obtain a targeted failing control.
- Mail, signed update-feed and public News Windows adapters and controls.
- Debug MSVC build and Windows debug stand-in/push adapter qualification.
- Installer-owned host-lock timing, the operation-ID lock and linked Notes lock.
- A fresh full Windows parity run on one product commit, or physical devices.
