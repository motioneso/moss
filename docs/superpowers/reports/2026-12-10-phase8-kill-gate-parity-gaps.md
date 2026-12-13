# Phase 8 kill gate: parity rows that do not pass (Linux and Windows)

Date: 2026-12-10. Task JS-545. Gate item 2 of the
[phase 8 plan](../plans/2026-12-03-rust-phase8-plan.md) ("Kill gate").

## Sources

| Platform | Run                       | Build                                       | Recorded result                                                       |
| -------- | ------------------------- | ------------------------------------------- | --------------------------------------------------------------------- |
| Linux    | Part 6q (JS-516, PR 4612) | Packages at `65250da8b`, release and debug  | 124 rows on each of Ubuntu and Fedora: 87 pass, 4 fail, 33 incomplete |
| Windows  | Part 6b (JS-533, PR 4625) | GNU (mingw) build, not the shipped MSVC one | 84 rows: 5 pass, 0 fail, 79 incomplete                                |

- The raw results files of both runs are gone. Linux row reasons come from the 6q proof's per-row table.
- The 6b proof lists only the 8 core rows. Its job row reasons were rebuilt from the runner code. The
  runner's `build_checklist` and `run_jobs` at main give exactly the recorded 79 incomplete rows.
- The Mac run (JS-538) is out of scope.
- "Main now" means local main at `16f881dd6`. Line numbers are at that commit unless a row names
  `65250da8b`.

## Findings that change the picture

1. **Windows checked 84 rows, not 124.** The Windows pack copies the runner and backup data but
   no module manifests (`rust-spike/cutover/parity/phase8_parity_windows.py:25`, `:31-38`). The
   checklist builds module rows from those manifests (`parity_core.py:47-49`, `:94-99`), so the 40
   module read and write rows were never created. Linux copies them (`phase8_parity_linux.py:34-36`).
   Windows's "0 fail" covers 84 rows only.
2. **Six "no Rust counterpart" rows are drops Ben already ruled.** E8-1, E8-2, E8-3 and E8-6 drop
   (plan line 530, "Rulings (Ben, 2026-12-04)"). The rulings file the runner reads holds only E8-9
   (`phase8-e8-rulings.json:5-10`), so `dropped_by_ruling` keeps the six rows
   (`parity_core.py:56-62`). The plan's Rulings ledger has no E8 drop entry, and its last line still
   says "none decided".
3. **Most recorded job row reasons are fallback text, and some are stale.** A row with no check gets
   a reason from its fixture class or "no job row written" (`parity_core.py:554-559`).
   - "Planned for phase 8 part 7" is stale. The model fixture and push test peer were built in part
     6h (JS-469, `rust-spike/cutover/fixtures/fixtures.py`). The runner's own copy is at
     `proof_fixtures.py:107`.
   - `chat.archive-day` reads "no Rust counterpart", but its job kind was registered in JS-501
     (`rust-spike/host-jobs/src/lib.rs:294-305`) before the 6q packages were built. The dispositions
     file still marks it missing.
4. **Four of the six Linux failures have fixes merged after the run.** These are Today, the chat
   runner, the heartbeat sweep and the email refresh sweep. Their follow-up is a rerun at main now,
   not a build. The calendar and email monitor failures have unknown causes, and the rerun must
   diagnose them.
5. **No push row can pass on the shipped package.** A release build ignores the push test peer
   (`rust-spike/host-jobs/src/sender.rs:48-50`). E9 sends mail, Google and Plaid rows to a debug
   build. It does not name push, so the push rows need a ruling.
6. **No product gap is confirmed open at main now.** Today and the packaged chat runner were real
   gaps in the 6q packages. The heartbeat schedule save and a first-run email refresh hang were
   likely gaps. All four are fixed since. Two failures have unknown causes. Fifteen ported
   model job kinds have never run on a fresh VM, so their product state is unproven.

## Classes

| Class            | Meaning                                                             |
| ---------------- | ------------------------------------------------------------------- |
| harness          | The runner cannot reach or plant something; the product may be fine |
| product          | The Rust app lacks or breaks something the old app had              |
| stand-in/fixture | Needs a fixture, debug build or outside account by design (E9)      |
| accepted         | A recorded Ben ruling covers it                                     |
| unknown          | The record does not show the cause                                  |

## 1. Rows that do not pass on Linux (39)

The Windows column gives the 6b result for the same row. Every job row was incomplete on Windows
for the reason in section 2.

### Core rows

| Row          | Linux     | Windows    | Cause                                                                                                                                                                                                                           | Class                              | Main now                               |
| ------------ | --------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- | -------------------------------------- |
| `today-real` | fail both | incomplete | Linux: Today returned the sample view (`rust-spike/shell/app/src/runner_data.rs:743-745` at `65250da8b`). Windows: the guest has no node or browser, so the Today check never runs (`guest_linux.py:172`, `parity_core.py:466`) | product (Linux), harness (Windows) | Linux fixed by JS-522 (part 6m); rerun |
| `chat-tools` | fail both | pass       | The 6q packages shipped no chat runner, so chat gave sample replies. The row's fixed fail from 6a was changed to incomplete in the same PR                                                                                      | product                            | Fixed by JS-521 (part 6i); rerun       |

### Job rows that failed on one distro

| Row                              | Linux                            | Cause                                                                                                                                                             | Class                        | Main now                                                                                    |
| -------------------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------- |
| `host:chat.heartbeat-sweep`      | fail Fedora debug, pass others   | Likely cause (PR 4612 calls it unconfirmed): the start-up schedule save was one try with its error dropped (`rust-spike/host-jobs/src/lib.rs:593` at `65250da8b`) | product (likely)             | JS-523 retries until it lands (`lib.rs:596-601`); rerun                                     |
| `connectors:email-refresh-sweep` | fail Fedora debug, pass others   | The refresh did not finish in time. PR 4612 recorded an unconfirmed flake. JS-525 later fixed a first-run email refresh hang in the app                           | product (likely) and harness | JS-525 fixed the hang, and JS-523 and JS-525 make the row wait; rerun                       |
| `connectors:calendar-monitor`    | fail Ubuntu debug, pass Fedora   | The owner's monitor record read "degraded". Cause not recorded                                                                                                    | unknown                      | Row moved to the stand-in harness with controls (JS-517, `job_rows_standins.py:298`); rerun |
| `connectors:email-monitor`       | fail Ubuntu release, pass Fedora | No finished run within 180 seconds. Cause not recorded. JS-525's jobs-first module warm-up may cover it                                                           | unknown                      | Rerun                                                                                       |

### Job rows with a Rust job kind but no runner row (model fixture)

In the 6q run these rows took the fixture fallback (`parity_core.py:557`) and were incomplete
on both distros. JS-552 later registered all fifteen checks and proved fourteen effects on
Ubuntu. JS-553 corrected the remaining Notes extraction row to incomplete: the old Notes
and Chat providers return `[]`, so there is no candidate or saved effect in either app.

| Row                                       | Job kind defined at                                                                      | Class                    |
| ----------------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------ |
| `backtrack:backtrack.index`               | `modules/backtrack/src/index.rs:10`                                                      | harness                  |
| `briefings:briefings-run`                 | `modules/briefings/src/schedule.rs:8`                                                    | harness                  |
| `briefings:briefings-run-now`             | `modules/briefings/src/queue.rs:10`                                                      | harness                  |
| `commitments:commitments-email-judgement` | `modules/commitments/src/jobs.rs:11`                                                     | harness                  |
| `commitments:commitments-extraction`      | `modules/commitments/src/jobs.rs:10`; old Notes/Chat providers are stubs (JS-553, below) | legacy no-op; incomplete |
| `host:chat.voice-request`                 | `rust-spike/host-jobs/src/voice_request.rs:19`                                           | harness                  |
| `host:integrations.classifier-sort`       | `rust-spike/integrations/host/src/manifest.rs:9`                                         | harness                  |
| `meals:meals-log-estimate`                | `modules/meals/src/log.rs:17`                                                            | harness                  |
| `meals:meals-meal-job`                    | `modules/meals/src/swap.rs:22`                                                           | harness                  |
| `meals:meals-plan-day`                    | `modules/meals/src/plans.rs:10`                                                          | harness                  |
| `meetings:meetings.recording-memory`      | `modules/meetings/src/recording_filing.rs:14`                                            | harness                  |
| `meetings:meetings.stop-summary`          | `modules/meetings/src/stop_summary.rs:15`                                                | harness                  |
| `memory:memory.reembed-step`              | `modules/memory/src/reembed.rs:9`                                                        | harness                  |
| `memory:memory.vault-ingest-nudge`        | `modules/memory/src/vault_index.rs:13`                                                   | harness                  |
| `memory:memory.vault-ingest-sweep`        | `modules/memory/src/vault_index.rs:12`. Recorded as "no job row written"                 | harness                  |

### Push rows

| Row                               | Cause                                                                                                                                                                         | Class                           |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------- |
| `host:chat.deliver-reminder`      | Proof is a push peer receipt, and a release build ignores the peer (`rust-spike/host-jobs/src/sender.rs:48-50`). Kind at `rust-spike/host-jobs/src/reminder_deliver.rs:17`    | stand-in/fixture, no ruling yet |
| `host:chat.heartbeat-notify`      | Same. Kind at `rust-spike/host-jobs/src/chat_jobs.rs:15`                                                                                                                      | stand-in/fixture, no ruling yet |
| `host:notifications.push.deliver` | Same. Kind at `rust-spike/host-jobs/src/push_jobs.rs:20`                                                                                                                      | stand-in/fixture, no ruling yet |
| `host:notifications.push.summary` | Same. Kind at `rust-spike/host-jobs/src/push_jobs.rs:21`. Recorded as "no job row written"                                                                                    | stand-in/fixture, no ruling yet |
| `host:chat.notify-reminder`       | Its proof is a notification row, not a push receipt (dispositions file), so it can run on a release build. No row written. Kind at `rust-spike/host-jobs/src/chat_jobs.rs:14` | harness                         |

### Other job rows with no passing check

| Row                                      | Cause                                                                                                                                                                                                                    | Class                            |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------- |
| `host:chat.archive-day`                  | Rust has it (`rust-spike/host-jobs/src/lib.rs:294-305`, queued from `rust-spike/shell/app/src/chat_saved.rs:201`). The dispositions file still says missing, and no row is written                                       | harness                          |
| `host:connectors.email-refresh-dispatch` | Rust folded the dispatch into the sweep (`modules/connectors/src/refresh.rs:150-156`), whose row passes. No row maps the old kind to it                                                                                  | harness                          |
| `host:notifications.digest.compose`      | Kind at `rust-spike/host-jobs/src/digest_job.rs:23`. Needs the mail stand-in, which E9 allows on the release package. No row written                                                                                     | harness                          |
| `host:proactive-scan-source`             | A row exists (`job_rows_proactive.py:230`), run only by `phase8_proactive_linux.py`. The 6q record shows the fallback reason, so whether that harness ran is unknown                                                     | harness                          |
| `calendar:calendar-day-plan-apply`       | A row exists but runs only in the stand-in harness on a debug build with the Google stand-in (`job_rows.py:309-310`, `job_rows_standins.py:521`). The 6q record shows the fallback reason                                | stand-in/fixture (E9, Google)    |
| `meetings:meetings.recording-notice`     | A row exists but runs only in the stand-in harness on a debug build (`job_rows.py:312-313`, `job_rows_standins.py:647`, added by JS-515 after the 6q packages). It needs only the model fixture, which E9 does not cover | stand-in/fixture, no ruling yet  |
| `people:sync-person-memory`              | Explicitly incomplete (`job_rows.py:113-115`). The job queues only after an index run finds a source provider, and none ships. Old and new handlers write nothing, so no result exists to check                          | stand-in/fixture, needs a ruling |

### Kinds Ben dropped (E8)

| Row                                         | Ruling              | Class    |
| ------------------------------------------- | ------------------- | -------- |
| `host:module-build`                         | E8-1, plan line 530 | accepted |
| `host:platform.module-control`              | E8-1, plan line 530 | accepted |
| `host:rls-probe`                            | E8-2, plan line 530 | accepted |
| `host:chat.purge-classifier-shadow-records` | E8-3, plan line 530 | accepted |
| `host:workflow.step.execute`                | E8-6, plan line 530 | accepted |
| `host:workflow.step.deadletter`             | E8-6, plan line 530 | accepted |

They stay on the checklist only because `phase8-e8-rulings.json` lacks these rulings (finding 2).

## 2. Rows that pass on Linux but not on Windows (41)

| Rows                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Cause                                                                                                                                                                                                                                                                                                                   | Class   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| 15 plain job rows: `backtrack:backtrack.upkeep`, `calendar:calendar-cache-evict-event`, `goals:goals-memory-sync`, `host:ai-purge-activity-detail`, `host:ai-purge-audit-log`, `host:diagnostics.log_purge`, `host:export.build`, `host:export.cleanup`, `host:system.focus-judgment-purge`, `memory:memory.vault-ingest-tick`, `notes:notes.sync-tick`, `people:person-index`, `tasks:tasks-recurrence`, `wellness:wellness-export`, `wellness:wellness-medication-reminder` | The Windows guest runs the core only (`guest_windows.py:150` calls `guest_linux.run`). The core registers one job check (`parity_core.py:536`). These rows register in `job_rows.py`, which only the Linux job driver loads (`guest_jobs.py:19-20`). That driver uses a Linux database client path (`guest_jobs.py:78`) | harness |
| 12 model-fixture job rows: `host:chat.embed-turn`, `host:chat.extract-facts`, `host:chat.heartbeat-beat`, `host:chat.scheduled-read`, `host:chat.scheduled-read-bookkeeping`, `host:chat.summarize-conversation`, `host:integrations.classifier-prepare`, `meetings:meetings.capture-maintenance`, `meetings:meetings.recording-import`, `news:news-refresh`, `news:news-revalidate`, `notes:notes.sync`                                                                      | Same. They register in `job_rows_fixtures.py`, loaded by `guest_jobs.py:20` and `guest_checkins.py:15` on Linux only                                                                                                                                                                                                    | harness |
| 10 stand-in job rows: `connectors:email-refresh-google`, `connectors:email-refresh-imap`, `connectors:google-sync`, `connectors:google-sync-sweep`, `connectors:imap-sync`, `connectors:outlook-calendar`, `finance:finance.connect-poll`, `finance:finance.sync-run`, `host:connectors.email-refresh-account`, `host:connectors.google-sync-continuation`                                                                                                                    | Same. They register in `job_rows_standins.py`, run by `phase8_standins_linux.py` and `guest_standins.py`. Google and Plaid rows also need a Windows debug build (E9)                                                                                                                                                    | harness |
| 2 update rows: `host:system.upgrade-check`, `host:system.upgrade-notify`                                                                                                                                                                                                                                                                                                                                                                                                      | Same. They register in `job_rows_upgrade.py`, run by `phase8_upgrade_linux.py`                                                                                                                                                                                                                                          | harness |
| `restore-second-vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                           | The Windows driver has no second-machine step (`phase8_parity_windows.py:69-100`). Linux uses `phase8_restore_share_linux.py`                                                                                                                                                                                           | harness |
| `phone-sharing`                                                                                                                                                                                                                                                                                                                                                                                                                                                               | The core leaves it open on a headless guest (`parity_core.py:623-626`). Linux judges it in `phase8_restore_share_linux.py:112`. Windows also raises an OS prompt when sharing turns on, which nothing answers                                                                                                           | harness |

## 3. Rows Windows never created (40)

| Rows                                                                                                                                                                                                                           | Cause                                                                         | Class   |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------- | ------- |
| `module:<id>:read` and `module:<id>:write` for backtrack, briefings, calendar, commitments, connectors, email, finance, goals, meals, meetings, memory, news, notes, people, scratchpad, sports, tasks, weather, web, wellness | The pack ships no module manifests (finding 1, `phase8_parity_windows.py:25`) | harness |

The GNU build also lacked `onnxruntime.dll` (6b proof), so search features in Memory and Notes may
fail on Windows once these rows run.

## Proposed follow-ups

Counts are rows per platform (Linux, Windows) that a task closes or settles. A row open on both
counts twice. Together with the decisions below they cover all 158: 39 Linux, 79 Windows incomplete
and 40 Windows rows never created. A Windows row counts as closed only on an MSVC build, in release or, where E9
allows it, in debug. Part 6b ran a GNU build that also lacked
`onnxruntime.dll`.

| #   | Follow-up                                                                                                                                                                                                                                                                                                                                                                                                         | Size | Closes                                                                        | Depends on             |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | ----------------------------------------------------------------------------- | ---------------------- |
| F1  | Port the job drivers to Windows (plain, model-fixture, stand-in and update rows), using the Windows database access already in `guest_windows.py:109-118`, plus an MSVC debug build for E9 rows. Runs the 39 rows of section 2 and the 5 Linux-failed or stand-in rows of section 1                                                                                                                               | L    | 44                                                                            |                        |
| F2  | Windows pack ships the module manifests; run the 40 module rows on Windows                                                                                                                                                                                                                                                                                                                                        | S    | 40                                                                            |                        |
| F3  | JS-552/JS-553 Linux: 15 checks registered; 14 effects and removal controls proven. Notes extraction stays incomplete in both modes because old Notes/Chat providers return `[]`, not a Rust parity regression. [Report](2026-12-10-phase8-f3-model-jobs-linux.md). No new VM run; Windows remains open.                                                                                                           | L    | 28 potential passes: 14 kinds × Linux/Windows; Notes stays incomplete on both | F1 for Windows         |
| F4  | Bookkeeping: add E8-1, E8-2, E8-3 and E8-6 to `phase8-e8-rulings.json` and the plan's Rulings ledger; mark `chat.archive-day` ported in the dispositions file; drop "planned for phase 8 part 7" from the fixture reasons                                                                                                                                                                                         | S    | 12                                                                            |                        |
| F5  | Rows for five kinds that need no new fixture: `chat.archive-day`, `chat.notify-reminder`, `email-refresh-dispatch` (as the sweep), `digest.compose` (mail stand-in), and `proactive-scan-source` in the main run                                                                                                                                                                                                  | M    | 10                                                                            | F1 for Windows         |
| F6  | JS-555 rerun at local main `103ba5091`: Ubuntu **107 pass / 8 fail / 3 incomplete**, Fedora **110 / 6 / 2**, 118 rows each. Debug stand-ins, day-plan apply, recording notice and restore/sharing ran; reminder push is unqualified after a fixture timing fault. Both old unknowns passed baseline + three repeats per distro; historical cause remains unproven. [Report](2026-12-10-phase8-f6-linux-rerun.md). | M    | measured; remaining failures listed                                           | F3–F5 included         |
| F7  | Windows Today, restore and sharing: node and the Today browser on the guest, a second Windows VM, and the sharing prompt. Rerun on the shipped MSVC build                                                                                                                                                                                                                                                         | M    | 3                                                                             | F1, F2 in the same run |

### Possible future feature: Notes and Chat commitment text (JS-553)

The old [`packages/notes/src/commitment-provider.ts`](../../../packages/notes/src/commitment-provider.ts)
and [`packages/chat/src/commitment-provider.ts`](../../../packages/chat/src/commitment-provider.ts)
both return `[]`; their actor and `since` queries are TODOs. Rust also supplies no Notes
or Chat boundaries (`modules/commitments/src/extract.rs`, `modules/notes/src/guest.rs`).
The extraction row remains incomplete, like `people:sync-person-memory`, with no saved
effect to remove. Real text extraction would be a new feature requiring an approved spec
for ownership, source identity/version and `since` behavior, then module and live controls.
It is not implemented by JS-553. See the F3 report for the scope correction and local checks.

### Decisions for Ben

| Decision                                                        | Rows | Options                                                                                                                              |
| --------------------------------------------------------------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Push rows on a debug build                                      | 8    | (a) Extend E9 (b) to push: run on a debug build of the same commit. (b) Allow the test peer on release behind an install-time switch |
| `meetings.recording-notice` on a debug build                    | 2    | (a) Accept the debug build. (b) Rewrite the row for the release package, since the model fixture works there                         |
| `people:sync-person-memory`, which writes nothing in either app | 2    | (a) Accept as unprovable, recorded as a ruling. (b) Plant a test source provider and check the queue only                            |

## Email finding from F5 (JS-546), followed up in JS-551

The failing call is Email's public `collectMonitorSignals`, after Connectors' `listGrantedAccounts` supplies the
allowed accounts. It traps with `all fuel consumed by WebAssembly` while `providers::sanitize` initializes its
regular expressions (`regex_syntax::hir::literal::Extractor` and `regex_automata` prefilter construction in the
backtrace). Email 0.5.2 declares no `fuelLimit`, so each fresh Wasm invocation gets the default 10,000,000 fuel
units. The scan translates the trap to `EmailCallFailed`. This is a product budget bug, not an unreachable or
unseeded mail stand-in.

Email 0.5.3 requests 200,000,000 fuel units, below the installed shell's existing 250,000,000 ceiling. The global
default, call deadline and memory limit stay as they were. A real-component regression test
(`monitor_collects_a_signal_through_the_real_wasm_host`) uses the real host clock and a cached reply-request
message. It fails with the original manifest and passes with the allowance, using exactly the same Wasm bytes.
The package and signed-registry tests also pass. A single ordinary email signal remains below the existing card
threshold: the email row must see a signal and a healthy scan state, and must not require a card.

Fresh Ubuntu VM proof with the packaged fix at `c94d49955`, using the unmodified
`phase8_proactive_linux.py` harness and a tunnelled GreenMail stand-in:

- Positive run: all four source rows and the queue row pass (exit 0). Email has one schedule, one run,
  one received signal, zero failures, no error class, no card, and refresh HTTP 202.
- `--negative nothing-planted`: every source row and the queue row fail as required (exit 1). Email
  has zero signals and a healthy scan state; the failure is missing evidence, not `EmailCallFailed`.
- `--negative quiet-hours`: the queue and task/calendar card rows fail as required (exit 1); Email and
  Notes pass with healthy scan states and signals. All sources have zero scheduled and refresh cards.

All four parity unit groups pass together (`test_parity test_guest_mac test_guest_windows
test_guest_windows_jobs`, 169 tests), along with eight Email package/registry tests, 50 native Email
tests, Clippy with warnings denied, pinned rustfmt and scoped Prettier checks.

The archive-day, notify-reminder, refresh-dispatch and digest rows passed in F5 on a fresh Linux VM and failed when
their effect was removed; JS-551 does not change those rows.

## Not proven

- The original inventory audit's "main now" is read from code and merged commits, not a fresh run. Follow-up runs
  are named separately above.
- The Windows job row reasons were rebuilt from runner code because the run's results file is gone.
- Restore and sharing on Linux ran from Ubuntu to Fedora only (6q).
- The 6q failing rows were not rerun enough to tell a flake from a bug.
