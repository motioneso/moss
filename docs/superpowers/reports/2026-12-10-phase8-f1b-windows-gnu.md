# Phase 8 F1 part 2: Windows GNU parity (JS-549)

## Status

GNU qualification only. Every Windows row still needs a Microsoft build rerun to count toward the kill gate.

The Windows orchestrator now calls the plain-job driver after the shared core, replaces the core's job placeholders with those receipts, and retains incomplete rows if either driver fails. Raw receipts and driver output are kept separately. Two additional diagnostics cover job-kind coverage and owner isolation; they are not extra parity checklist rows.

## Clean Windows preflight

The run uses a disposable clone of the existing `clean-pre-moss` Windows snapshot, as its standard user. No existing instance or database is reused. System libvirt was used because direct QEMU had no KVM access. The original snapshot was not modified.

The old part 18 CI installer was checked before overlaying anything:

```json
{
  "installerExit": 0,
  "selectorPresent": true,
  "instanceExists": false,
  "moss-server.exe": true,
  "moss-launcher.exe": true,
  "moss-db.exe": true,
  "postgres\\bin\\initdb.exe": true,
  "postgres\\bin\\psql.exe": true,
  "openssl\\openssl.exe": true,
  "web\\index.html": true
}
```

This proves its program and database-tool layout only. Current GNU database initialization is a separate check below. The overlay is copied into the selected program directory **before** the current instance fixture runs; a host test checks that order.

The pack was expanded and loaded on Windows with the embeddable Python. It builds 124 rows: 40 module rows and 77 job rows. The Windows job driver's command-line parser also loads there.

## Guest-to-host fixture relay

The Windows core run exposes the host model fixture through a temporary guest-loopback TCP relay. Its lifetime covers the core/chat run and the caller's model URL is restored afterward. A real request on the Windows guest, through that relay to the host model fixture, returned:

```json
{ "httpStatus": 200, "model": "fixture-model", "reply": "fixture reply from fixture-model" }
```

This is network-path proof, not a passing chat or model-backed job row. The Windows server's model/job proof environment remains deferred; the plain-job wrapper deliberately leaves model and mail fixtures off.

## GNU build and full run

The Rust program source is the task archive at `b8911cae3`; later task commits change only Python adapters/tests and documentation. The existing Rust 1.95.0 GNU target and MinGW tools built all seven programs: server, app, launcher, runner, tool gateway, confinement helper and database supervisor. No Microsoft toolchain was used. The shell programs and instance fixture use `release-proof` (debug assertions enabled) with `fixture-web`; agents and database supervisor use `release`. The task-only source copy changes ORT to `load-dynamic`, as in JS-547. No Rust product change is included in this PR.

All 20 first-party packages were built into the native bundle. The old installer has SHA-256 `ab4685886fc76e8f25eaa0d05744c9e2cf08bbd53dc81eea42f98ad93ad9b9dd`. Its selected program folder was overlaid before creating a fresh instance. Guest hashes matched the new server (`7dc366b21f284b4f12adee7f6c9fdcaa0efd1f155d990d659dfc586077107d30`), launcher and database supervisor. The fixture initialized PostgreSQL 17, key migration finished, and the login service wrote `running.json`.

The GNU app imports `WebView2Loader.dll`; the old installer does not supply it. The matching x64 DLL from the already-declared `webview2-com-sys` dependency was copied into the selected folder and confirmed present before the row run. It was also added to the overlay zip for reuse. The desktop window itself was not opened.

Both row drivers completed and returned valid receipts. No driver error or optional-module install error was recorded. Results are **GNU only**, with `buildFlavor: gnu` and `msvcRerunRequired: true`:

| Rows                                                | Pass | Fail | Incomplete |
| --------------------------------------------------- | ---: | ---: | ---------: |
| Full parity checklist                               |   53 |    4 |         67 |
| Of those: module reads/writes                       |   37 |    0 |          3 |
| Of those: jobs                                      |   15 |    2 |         60 |
| Additional job-kind and owner-isolation diagnostics |    2 |    0 |          0 |
| Combined receipt, including diagnostics             |   55 |    4 |         67 |

The job-kind probe returned 68 covered server kinds. The isolation probe saw 24 owner runs before and after planting another owner's run, 25 rows without the guard, and one row as the other actor. The combined verdict is `fail`. The outer launcher session ended with SIGTERM after the verdict and receipts were written; a normal outer-process exit was not captured.

### Failures and product-bug candidates

| Row                             | Observed error                                                                                                | Assessment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat-tools`                    | The model fixture never received the saved model with the tool offered; the server did not use the runner     | JS-554 reproduced the failure on a clean guest: the overlay replaced the versioned launcher but left the older install-root launcher running the login service, so no runner started. Replacing that root launcher with the matching GNU launcher makes this row pass, including the saved-model, tool and created-task receipts. The adapter now updates both launcher copies and omits the unsupported Windows confinement helper.                                                                    |
| `backup-create`                 | HTTP 422, `app_backup_failed`; sanitized server log: `backup failed at capture: app_backup_failed os_error=2` | The original missing-file cause remains unknown. On JS-554's clean overlay, HTTP creation and verification both pass, and the diagnostic GNU backup CLI succeeds. This does not establish that the original failure was a harness or GNU artifact.                                                                                                                                                                                                                                                      |
| `job:goals:goals-memory-sync`   | Run completed but its result is missing: after a failed sync the goal recorded `[]`                           | JS-554 found a product envelope mismatch: the host sends `turnStartedMicros`, which Goals rejected as an unknown field. Goals now accepts that optional host timing while refusing unrelated fields. The exact-envelope regression fails without the fix and passes with it; all 17 native Goals tests pass. The clean Windows rerun against the original bundled Goals 0.1.4 reproduces the same `[]`; the source fix is Goals 0.1.5. Installing and qualifying that rebuilt package remains unproven. |
| `job:host:chat.heartbeat-sweep` | Check crashed: module `os` has no attribute `getuid`                                                          | Confirmed Windows harness bug: the shared row restarted a Linux service. The Windows adapter now supplies service stop/start and refreshes the client origin. Host tests and a seam-removal negative control pass/fail as intended. The fixed row is not yet Windows-qualified.                                                                                                                                                                                                                         |

The original receipts alone did not establish a Rust product cause. JS-554 source inspection subsequently found the Goals failure-envelope defect described below. The Windows chat failure is an overlay defect; the original backup cause remains open despite a passing fresh rerun. The fourth failure was a separate harness defect.

### JS-554 triage follow-up

The original counts above remain the completed JS-549 run. The targeted follow-up used a new disposable Windows overlay from the clean pre-install snapshot, the original GNU binaries and matching WebView2 loader, a stable guest clock checked before certificate creation, and the current parity fixtures. The root-launcher repair was tested in place on that clean instance. The VM used 4 GB; host memory stayed above the 12 GB floor during the completed run. The task VM was then shut down and the slot released.

| Targeted row                                               | Result          | Evidence and limit                                                                                                                                                                                                                                                           |
| ---------------------------------------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat-tools`, before root-launcher repair                  | Fail            | Same missing model/tool receipt. No `runner.addr`, `accounts.json`, runner process or runner log existed; the active launcher was at the install root, outside the overlaid version folder. The root and versioned launcher hashes differed.                                 |
| `chat-tools`, after repair and again after service restart | Pass            | Root and versioned launcher hashes match; runner address and account configuration exist. The unchanged row proves the saved model/tool offer, tool call, created task and assistant answer.                                                                                 |
| `backup-create` and `backup-verify`                        | Pass            | The HTTP rows pass on the fresh instance. The separately built diagnostic GNU `moss-backup` command also returns `ok:true`. Both HTTP rows and the CLI pass again after chat and heartbeat restart with the GNU runner active. The original missing path was not reproduced. |
| `job:goals:goals-memory-sync`                              | Fail, explained | Original bundled Goals 0.1.4 completes the run but still records `[]`. The portable source defect below is fixed and tested; this run does not install the new package.                                                                                                      |
| `job:host:chat.heartbeat-sweep`                            | Pass            | Its restart adapter uses the Windows login service; its result and account-isolation check pass.                                                                                                                                                                             |

- **Goals product cause:** `rust-spike/module-host/src/jobs.rs::work_one` emits `job-failed` with `queue`, `parameters`, `error` and `turnStartedMicros`. `modules/goals/src/sync.rs::Failure` denied unknown fields and omitted the timing field. The SDK produces `Invalid host response` before saving `memory_sync_error_class`; the host deliberately ignores callback errors. This explains the job row reading no recorded class. Goals 0.1.5 accepts optional unsigned host timing and retains unknown-field refusal. The exact-envelope test fails against the old source and passes with the fix; all 17 native Goals tests pass. This is a product defect across platforms, not GNU-only.
- **Windows chat harness cause:** `launcher/src/lib.rs::launcher` chooses the install-root launcher for a versioned install, and `launcher/src/service.rs::register` puts it in the login task. The GNU overlay previously copied only into the version folder. Its old root supervisor did not start a runner, while the GNU server accepted a chat turn without reaching the model fixture. Copying the matching launcher to the root changes this same row from fail to pass. The adapter regression fails without that copy and passes with it. The overlay also now matches `stage-install.py::CHAT_PROGRAMS_WINDOWS` by omitting `moss-confine.exe`, whose Windows implementation exits 126. That exclusion has a host regression; no valid installed helper negative control is claimed.
- **Linux distinction:** JS-550 reported `The agent stopped with an error. Check AI settings and try again.` from the runner's generic error branch. That proves its runner was reached. The Windows root-launcher cause does not explain that Linux result. The parity judge now reports only the missing receipt it actually observes, without inferring that the runner was unused.
- **Backup limit:** `shell/app/src/backups.rs::failure_line` intentionally retains only stage, category and OS error number. `backup/src/capture.rs::backup` covers key custody, database dump, instance-file enumeration/copy and archive publication. The original `os_error=2` does not identify which operation lost a file. Neither the fresh HTTP path nor the diagnostic CLI reproduces it, so there is no justified product fix or artifact classification yet.

Host checks: Windows adapter 13 tests, Windows orchestration 12 tests, shared parity 108 tests, macOS adapter 20 tests, Goals UI 3 tests and the first-party manifest check pass. Both overlay regressions and the Goals envelope regression have failing-before/passing-after command output in the proof artifact. The diagnostic backup GNU build was rechecked with exit 0. The full Goals component/package gate and installed Goals 0.1.5 qualification are not claimed. Rustfmt on the changed Rust files also reports extensive pre-existing formatting differences; those unrelated lines were not rewritten.

This closes the confirmed fixes under the brief's one-session partial-result allowance. **Not done:** identify the original backup missing path; qualify the rebuilt Goals package on Windows; independently diagnose the JS-550 Linux runner error. No Microsoft-build qualification is implied by GNU evidence.

### Rerun limit

A targeted heartbeat rerun stopped before executing the row: TLS said the certificate was not yet valid. The guest then reported `2026-12-10T17:48:35Z`, while its certificate began `2026-12-11T01:36:34Z`. The VM clock had moved back eight hours after certificate creation. No TLS verification was disabled. The reusable VM definition now specifies a local-time RTC.

A second full run reset the instance with the corrected clock, updated Windows restart adapter and loader already in the overlay. Setup finished, but the core run was stopped when box memory fell below the required 12 GB available. Its partial output is not substituted into the completed full-run counts above. The task VM was shut down and task compiler target folders removed. This uses the brief's one-session partial-result allowance.

## Ben's rulings, 2026-12-10

The coordinator relayed Ben's decisions on the parity-gap report: push rows may run on a debug build of the same commit; recording-notice rows may run on a debug build; `people:sync-person-memory` is accepted as unprovable because neither handler writes a result and no source provider ships. This report records that acceptance as a ruling. The people row remains **incomplete in the raw counts**, with the accepted cause, rather than being silently changed to a pass or removed.

This GNU server has debug assertions, but the Windows server proof-environment handoff and stand-in job wiring were not completed. Push and recording-notice rows therefore remain incomplete here. Several raw reasons still say “planned for phase 8 part 7”; the fixtures exist, but this Windows run did not configure them. Those strings are retained as actual runner output.

## Host checks

- `python3 -I rust-spike/cutover/parity/test_phase8_parity_windows.py`: 12 tests pass.
- `python3 -I rust-spike/cutover/parity/test_guest_windows.py`: 13 tests pass.
- `python3 -m unittest discover -s rust-spike/cutover/parity -p test_guest_windows_jobs.py`: 2 tests pass.
- `pnpm test:rust-phase8-parity`: 106 shared tests and 20 macOS adapter tests pass.
- `git diff --check`: passes. No JavaScript or TypeScript was added or changed.

The orchestration checks cover both drivers, job failure propagation, missing/invalid receipts, nonzero command transport, stale receipt removal even with setup skipped, explicit GNU/Microsoft labeling, overlay handling, and relay traffic/listener shutdown.

Negative controls used disposable source copies in task scratch. With the job-receipt merge removed, `test_job_failure_replaces_core_placeholder_and_changes_verdict` fails with a row assertion; restoring it passes. With the overlay copy removed, `Setup.test_setup_order` fails because the expected GNU marker is absent before instance creation; the real implementation passes.

## Review

The first fresh Claude review found no blocker or major findings. Its minor points prompted explicit build labels, invalid receipt handling, transport/stale-receipt tests, and relay error logging. Below the major bar: delayed relay timeout fault injection was not run (normal traffic and listener closure are tested); a generic external command adapter can leave a timed-out guest process running (this task's adapter serializes commands, and the completed run has no driver timeout); the core probes one plain job before the dedicated driver repeats it (the dedicated receipt is authoritative). Shared core/job files are left to the parallel Linux lane.

## Not done / not proven

- Windows server proof-environment handoff and model-backed job qualification; standalone relay proof is not a model job pass.
- Mail stand-ins, update rows, Google/Plaid fixtures, and the newly permitted debug push/recording-notice rows.
- Windows Today browser, the native app window, three setup-dependent module writes, sharing permission prompt and second-machine restore.
- The original backup missing-path cause, installed Windows qualification of Goals 0.1.5, and the separate Linux runner error. The fresh Windows backup create/verify rows pass; see the JS-554 follow-up.
- Windows heartbeat restart row after the adapter fix, and a completed full rerun with stable corrected clock. Host tests cover the fix; the attempted guest reruns do not prove it.
- Normal outer launcher exit for the completed run.
- Official Microsoft build and Windows rerun. No GNU row counts toward the Microsoft kill gate.

## Every incomplete row in the completed full run

The following 67 rows retain their actual causes. “Not run” for second-machine restore means no second Windows machine was started. The accepted people ruling is explained above.

| Row                                             | Cause                                                                                                                                                                                              |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `today-real`                                    | Today is checked in a browser and none was available on this machine                                                                                                                               |
| `backup-verify`                                 | no backup to verify                                                                                                                                                                                |
| `restore-second-vm`                             | not run                                                                                                                                                                                            |
| `phone-sharing`                                 | sharing needs the OS permission prompt; not driven on a headless guest                                                                                                                             |
| `module:connectors:write`                       | no safe write found: needs a linked account, a notes folder or a payment source                                                                                                                    |
| `module:notes:write`                            | no safe write found: needs a linked account, a notes folder or a payment source                                                                                                                    |
| `module:web:write`                              | no safe write found: needs a linked account, a notes folder or a payment source                                                                                                                    |
| `job:backtrack:backtrack.index`                 | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:briefings:briefings-run`                   | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:briefings:briefings-run-now`               | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:calendar:calendar-day-plan-apply`          | runs only in the stand-in harness on a debug package (phase8_standins_linux.py --rows job:calendar:calendar-day-plan-apply --seal ...), which needs the Google stand-in; a plain job run has none  |
| `job:commitments:commitments-email-judgement`   | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:commitments:commitments-extraction`        | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:connectors:calendar-monitor`               | runs only in the stand-in harness (phase8_standins_linux.py), which signs a Google account in to the Google stand-in; a plain job run has none                                                     |
| `job:connectors:email-monitor`                  | no mail test server was set up for this run                                                                                                                                                        |
| `job:connectors:email-refresh-google`           | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:connectors:email-refresh-imap`             | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:connectors:email-refresh-sweep`            | no mail test server was set up for this run                                                                                                                                                        |
| `job:connectors:google-sync`                    | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:connectors:google-sync-sweep`              | runs only in the stand-in harness (phase8_standins_linux.py), which signs a Google account in to the Google stand-in; a plain job run has none                                                     |
| `job:connectors:imap-sync`                      | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:connectors:outlook-calendar`               | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:finance:finance.connect-poll`              | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:finance:finance.sync-run`                  | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:meals:meals-log-estimate`                  | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:meals:meals-meal-job`                      | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:meals:meals-plan-day`                      | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:meetings:meetings.capture-maintenance`     | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:meetings:meetings.recording-import`        | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:meetings:meetings.recording-memory`        | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:meetings:meetings.recording-notice`        | runs only in the stand-in harness on a debug package (phase8_standins_linux.py --rows job:meetings:meetings.recording-notice --seal ...), which starts the model fixture; a plain job run has none |
| `job:meetings:meetings.stop-summary`            | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:memory:memory.reembed-step`                | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:memory:memory.vault-ingest-nudge`          | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:memory:memory.vault-ingest-sweep`          | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:news:news-refresh`                         | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:news:news-revalidate`                      | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:notes:notes.sync`                          | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:people:sync-person-memory`                 | queued only after an index run that found a source provider, and none ships; the Rust handler writes nothing, as the old one did (no result to read)                                               |
| `job:host:chat.archive-day`                     | no Rust counterpart yet (build part 6u04)                                                                                                                                                          |
| `job:host:chat.deliver-reminder`                | needs the test peer planned for phase 8 part 7                                                                                                                                                     |
| `job:host:chat.embed-turn`                      | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:chat.extract-facts`                   | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:chat.heartbeat-beat`                  | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:chat.heartbeat-notify`                | needs the test peer planned for phase 8 part 7                                                                                                                                                     |
| `job:host:chat.notify-reminder`                 | needs the test peer planned for phase 8 part 7                                                                                                                                                     |
| `job:host:chat.purge-classifier-shadow-records` | no Rust counterpart yet (build part 6u12)                                                                                                                                                          |
| `job:host:chat.scheduled-read`                  | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:chat.scheduled-read-bookkeeping`      | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:chat.summarize-conversation`          | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:chat.voice-request`                   | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:host:connectors.email-refresh-account`     | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:connectors.email-refresh-dispatch`    | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:connectors.google-sync-continuation`  | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:integrations.classifier-prepare`      | no local fixtures were set up for this run (pass --fixtures)                                                                                                                                       |
| `job:host:integrations.classifier-sort`         | needs the model fixture planned for phase 8 part 7                                                                                                                                                 |
| `job:host:module-build`                         | no Rust counterpart yet (build part 6u23)                                                                                                                                                          |
| `job:host:notifications.digest.compose`         | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:notifications.push.deliver`           | needs the test peer planned for phase 8 part 7                                                                                                                                                     |
| `job:host:notifications.push.summary`           | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:platform.module-control`              | no Rust counterpart yet (build part 6u27)                                                                                                                                                          |
| `job:host:proactive-scan-source`                | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:rls-probe`                            | no Rust counterpart yet (build part 6u29)                                                                                                                                                          |
| `job:host:system.upgrade-check`                 | needs an outside service and no fixture exists                                                                                                                                                     |
| `job:host:system.upgrade-notify`                | no job row written for this kind yet (see the README, "How to add a job row")                                                                                                                      |
| `job:host:workflow.step.deadletter`             | no Rust counterpart yet (build part 6u33)                                                                                                                                                          |
| `job:host:workflow.step.execute`                | no Rust counterpart yet (build part 6u34)                                                                                                                                                          |
