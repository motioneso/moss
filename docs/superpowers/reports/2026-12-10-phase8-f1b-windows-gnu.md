# Phase 8 F1 part 2: Windows GNU parity (JS-549)

## Status

GNU qualification only. Every Windows row still needs a Microsoft build rerun to count toward the kill gate.

The Windows orchestrator now calls the plain-job driver after the shared core, replaces the core's job placeholders with those receipts, and retains incomplete rows if either driver fails. Raw receipts and driver output are kept separately. Two additional diagnostics cover job-kind coverage and owner isolation; they are not extra parity checklist rows.

## Clean Windows preflight

The run uses a disposable clone of the existing `clean-pre-moss` Windows snapshot, as its standard user. No existing instance or database is reused. System libvirt was used because direct QEMU had no KVM access. The original snapshot was not modified.

The old part 18 CI installer was checked before overlaying anything:

```json
{"installerExit":0,"selectorPresent":true,"instanceExists":false,"moss-server.exe":true,"moss-launcher.exe":true,"moss-db.exe":true,"postgres\\bin\\initdb.exe":true,"postgres\\bin\\psql.exe":true,"openssl\\openssl.exe":true,"web\\index.html":true}
```

This proves its program and database-tool layout only. Current GNU database initialization is a separate check below. The overlay is copied into the selected program directory **before** the current instance fixture runs; a host test checks that order.

The pack was expanded and loaded on Windows with the embeddable Python. It builds 124 rows: 40 module rows and 77 job rows. The Windows job driver's command-line parser also loads there.

## Guest-to-host fixture relay

The Windows core run exposes the host model fixture through a temporary guest-loopback TCP relay. Its lifetime covers the core/chat run and the caller's model URL is restored afterward. A real request on the Windows guest, through that relay to the host model fixture, returned:

```json
{"httpStatus":200,"model":"fixture-model","reply":"fixture reply from fixture-model"}
```

This is network-path proof, not a passing chat or model-backed job row. The Windows server's model/job proof environment remains deferred; the plain-job wrapper deliberately leaves model and mail fixtures off.

## GNU build and full run

The Rust program source is the task archive at `b8911cae3`; later task commits change only Python adapters/tests and documentation. The existing Rust 1.95.0 GNU target and MinGW tools built all seven programs: server, app, launcher, runner, tool gateway, confinement helper and database supervisor. No Microsoft toolchain was used. The shell programs and instance fixture use `release-proof` (debug assertions enabled) with `fixture-web`; agents and database supervisor use `release`. The task-only source copy changes ORT to `load-dynamic`, as in JS-547. No Rust product change is included in this PR.

All 20 first-party packages were built into the native bundle. The old installer has SHA-256 `ab4685886fc76e8f25eaa0d05744c9e2cf08bbd53dc81eea42f98ad93ad9b9dd`. Its selected program folder was overlaid before creating a fresh instance. Guest hashes matched the new server (`7dc366b21f284b4f12adee7f6c9fdcaa0efd1f155d990d659dfc586077107d30`), launcher and database supervisor. The fixture initialized PostgreSQL 17, key migration finished, and the login service wrote `running.json`.

The GNU app imports `WebView2Loader.dll`; the old installer does not supply it. The matching x64 DLL from the already-declared `webview2-com-sys` dependency was copied into the selected folder and confirmed present before the row run. It was also added to the overlay zip for reuse. The desktop window itself was not opened.

Both row drivers completed and returned valid receipts. No driver error or optional-module install error was recorded. Results are **GNU only**, with `buildFlavor: gnu` and `msvcRerunRequired: true`:

| Rows | Pass | Fail | Incomplete |
|---|---:|---:|---:|
| Full parity checklist | 53 | 4 | 67 |
| Of those: module reads/writes | 37 | 0 | 3 |
| Of those: jobs | 15 | 2 | 60 |
| Additional job-kind and owner-isolation diagnostics | 2 | 0 | 0 |
| Combined receipt, including diagnostics | 55 | 4 | 67 |

The job-kind probe returned 68 covered server kinds. The isolation probe saw 24 owner runs before and after planting another owner's run, 25 rows without the guard, and one row as the other actor. The combined verdict is `fail`. The outer launcher session ended with SIGTERM after the verdict and receipts were written; a normal outer-process exit was not captured.

### Failures and product-bug candidates

| Row | Observed error | Assessment |
|---|---|---|
| `chat-tools` | The model fixture never received the saved model with the tool offered; the server did not use the runner | JS-554 found that the GNU overlay includes the unsupported Windows confinement helper. The adapter now follows normal Windows staging and omits it; the host regression fails before and passes after that change. Whether this explains the row still needs a Windows rerun. |
| `backup-create` | HTTP 422, `app_backup_failed`; sanitized server log: `backup failed at capture: app_backup_failed os_error=2` | Product-facing backup failure on this GNU overlay. Missing-file root cause is not established. Backup verification could not run. |
| `job:goals:goals-memory-sync` | Run completed but its result is missing: after a failed sync the goal recorded `[]` | JS-554 found a product envelope mismatch: the host sends `turnStartedMicros`, which Goals rejected as an unknown field. Goals now accepts that optional host timing while refusing unrelated fields. The exact-envelope regression fails without the fix and passes with it; all 17 native Goals tests pass. The installed Windows rerun remains pending the box-load hold. |
| `job:host:chat.heartbeat-sweep` | Check crashed: module `os` has no attribute `getuid` | Confirmed Windows harness bug: the shared row restarted a Linux service. The Windows adapter now supplies service stop/start and refreshes the client origin. Host tests and a seam-removal negative control pass/fail as intended. The fixed row is not yet Windows-qualified. |

The original receipts alone did not establish a Rust product cause. JS-554 source inspection subsequently found the Goals failure-envelope defect described below. Chat and backup remain open until targeted runtime evidence is captured; the fourth failure was a harness defect.

### JS-554 triage follow-up (in progress)

The original counts above remain the completed JS-549 run, not results from the follow-up.

- **Goals:** `rust-spike/module-host/src/jobs.rs::work_one` emits `job-failed` with `queue`, `parameters`, `error` and `turnStartedMicros`. `modules/goals/src/sync.rs::Failure` denied unknown fields and omitted the timing field. That rejects the host envelope before saving `memory_sync_error_class`; the host deliberately ignores callback errors. This explains the job row reading no recorded class. The fix accepts optional unsigned host timing and retains unknown-field refusal. It is a product defect across platforms, not a GNU-only issue.
- **Chat candidate:** `moss-runner` selects a confinement helper whenever one exists beside it; `moss-confine` exits 126 on Windows. The GNU zip included that helper, while `stage-install.py::CHAT_PROGRAMS_WINDOWS` intentionally stages only the runner and gateway. The Windows overlay adapter now matches the shipped layout. This is deliberately a harness correction: it does not change runner behavior for manually assembled installations with unsupported programs. A passing row and an original-overlay negative control are still needed to connect this candidate to the recorded symptom.
- **Backup:** the sanitized `os_error=2` does not identify which operation failed. The next probe is the backup CLI against the disposable guest instance, which can distinguish missing dump tools, capture input files and private database state without changing the server's privacy-preserving logs.

Host evidence so far: Windows adapter 13 tests, Windows orchestration 12 tests, shared parity 108 tests, macOS adapter 20 tests and Goals UI 3 tests pass. The overlay regression failed before the exclusion and passed after it. After a brief coordinator clearance, the Rust regression failed against the original source with `Invalid host response` and passed with the fix; all 17 native Goals tests pass. The coordinator then reinstated the hold for timed rollback. The just-started Windows VM was stopped before setup or rows ran; the coordinator was told of that overlap. Installed Windows results are not yet claimed.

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
- Root-cause triage/fixes for chat, backup and goals; backup verification is blocked by backup creation.
- Windows heartbeat restart row after the adapter fix, and a completed full rerun with stable corrected clock. Host tests cover the fix; the attempted guest reruns do not prove it.
- Normal outer launcher exit for the completed run.
- Official Microsoft build and Windows rerun. No GNU row counts toward the Microsoft kill gate.

## Every incomplete row in the completed full run

The following 67 rows retain their actual causes. “Not run” for second-machine restore means no second Windows machine was started. The accepted people ruling is explained above.

| Row | Cause |
|---|---|
| `today-real` | Today is checked in a browser and none was available on this machine |
| `backup-verify` | no backup to verify |
| `restore-second-vm` | not run |
| `phone-sharing` | sharing needs the OS permission prompt; not driven on a headless guest |
| `module:connectors:write` | no safe write found: needs a linked account, a notes folder or a payment source |
| `module:notes:write` | no safe write found: needs a linked account, a notes folder or a payment source |
| `module:web:write` | no safe write found: needs a linked account, a notes folder or a payment source |
| `job:backtrack:backtrack.index` | needs the model fixture planned for phase 8 part 7 |
| `job:briefings:briefings-run` | needs the model fixture planned for phase 8 part 7 |
| `job:briefings:briefings-run-now` | needs the model fixture planned for phase 8 part 7 |
| `job:calendar:calendar-day-plan-apply` | runs only in the stand-in harness on a debug package (phase8_standins_linux.py --rows job:calendar:calendar-day-plan-apply --seal ...), which needs the Google stand-in; a plain job run has none |
| `job:commitments:commitments-email-judgement` | needs the model fixture planned for phase 8 part 7 |
| `job:commitments:commitments-extraction` | needs the model fixture planned for phase 8 part 7 |
| `job:connectors:calendar-monitor` | runs only in the stand-in harness (phase8_standins_linux.py), which signs a Google account in to the Google stand-in; a plain job run has none |
| `job:connectors:email-monitor` | no mail test server was set up for this run |
| `job:connectors:email-refresh-google` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:connectors:email-refresh-imap` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:connectors:email-refresh-sweep` | no mail test server was set up for this run |
| `job:connectors:google-sync` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:connectors:google-sync-sweep` | runs only in the stand-in harness (phase8_standins_linux.py), which signs a Google account in to the Google stand-in; a plain job run has none |
| `job:connectors:imap-sync` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:connectors:outlook-calendar` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:finance:finance.connect-poll` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:finance:finance.sync-run` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:meals:meals-log-estimate` | needs the model fixture planned for phase 8 part 7 |
| `job:meals:meals-meal-job` | needs the model fixture planned for phase 8 part 7 |
| `job:meals:meals-plan-day` | needs the model fixture planned for phase 8 part 7 |
| `job:meetings:meetings.capture-maintenance` | no local fixtures were set up for this run (pass --fixtures) |
| `job:meetings:meetings.recording-import` | no local fixtures were set up for this run (pass --fixtures) |
| `job:meetings:meetings.recording-memory` | needs the model fixture planned for phase 8 part 7 |
| `job:meetings:meetings.recording-notice` | runs only in the stand-in harness on a debug package (phase8_standins_linux.py --rows job:meetings:meetings.recording-notice --seal ...), which starts the model fixture; a plain job run has none |
| `job:meetings:meetings.stop-summary` | needs the model fixture planned for phase 8 part 7 |
| `job:memory:memory.reembed-step` | needs the model fixture planned for phase 8 part 7 |
| `job:memory:memory.vault-ingest-nudge` | needs the model fixture planned for phase 8 part 7 |
| `job:memory:memory.vault-ingest-sweep` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:news:news-refresh` | no local fixtures were set up for this run (pass --fixtures) |
| `job:news:news-revalidate` | no local fixtures were set up for this run (pass --fixtures) |
| `job:notes:notes.sync` | no local fixtures were set up for this run (pass --fixtures) |
| `job:people:sync-person-memory` | queued only after an index run that found a source provider, and none ships; the Rust handler writes nothing, as the old one did (no result to read) |
| `job:host:chat.archive-day` | no Rust counterpart yet (build part 6u04) |
| `job:host:chat.deliver-reminder` | needs the test peer planned for phase 8 part 7 |
| `job:host:chat.embed-turn` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:chat.extract-facts` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:chat.heartbeat-beat` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:chat.heartbeat-notify` | needs the test peer planned for phase 8 part 7 |
| `job:host:chat.notify-reminder` | needs the test peer planned for phase 8 part 7 |
| `job:host:chat.purge-classifier-shadow-records` | no Rust counterpart yet (build part 6u12) |
| `job:host:chat.scheduled-read` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:chat.scheduled-read-bookkeeping` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:chat.summarize-conversation` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:chat.voice-request` | needs the model fixture planned for phase 8 part 7 |
| `job:host:connectors.email-refresh-account` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:connectors.email-refresh-dispatch` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:connectors.google-sync-continuation` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:integrations.classifier-prepare` | no local fixtures were set up for this run (pass --fixtures) |
| `job:host:integrations.classifier-sort` | needs the model fixture planned for phase 8 part 7 |
| `job:host:module-build` | no Rust counterpart yet (build part 6u23) |
| `job:host:notifications.digest.compose` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:notifications.push.deliver` | needs the test peer planned for phase 8 part 7 |
| `job:host:notifications.push.summary` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:platform.module-control` | no Rust counterpart yet (build part 6u27) |
| `job:host:proactive-scan-source` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:rls-probe` | no Rust counterpart yet (build part 6u29) |
| `job:host:system.upgrade-check` | needs an outside service and no fixture exists |
| `job:host:system.upgrade-notify` | no job row written for this kind yet (see the README, "How to add a job row") |
| `job:host:workflow.step.deadletter` | no Rust counterpart yet (build part 6u33) |
| `job:host:workflow.step.execute` | no Rust counterpart yet (build part 6u34) |
