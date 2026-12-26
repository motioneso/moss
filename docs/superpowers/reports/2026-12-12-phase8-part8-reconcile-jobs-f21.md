# Phase 8 part 8: installed-write reconciliation and job inventory (F21)

Task JS-577. **Partial: runbook row 7 remains Partly.** This follows
[F20](2026-12-12-phase8-part8-rehearsal-gaps-f20.md), priorities 1 and 2.
No production move is approved by this report.

## Source-derived inventory

The current source declares **68 Rust kinds**: 42 in
`modules/*/moss.module.json`, 24 in `rust-spike/host-jobs/src/lib.rs`'s `KINDS`,
and two in `rust-spike/integrations/host/src/manifest.rs`'s `queue_specs`.
`rust-spike/shell/app/src/modules.rs`'s `job_status` combines those same three
sources, with module visibility restricted to the signed-in account's installed modules.
Consequently an observed server count depends on which optional modules are installed;
F20's 59-kind observation was not the full source inventory.

The canonical parity checklist has **71 rows**, covering those 68 kinds plus
three legacy scenarios: `connectors.email-refresh-account` split into provider-specific
module kinds, `connectors.email-refresh-dispatch` folded into the module sweep,
and `connectors.google-sync-continuation` continued inside the module sync kind.
The two purge names and proactive scan also have old-to-Rust spelling mappings.
The inventory generator resolves each checklist row back to current source declarations;
it refuses an unmapped host kind instead of silently dropping it.

One row, `wellness:wellness-medication-reminder`, is declared-only in both apps.
`calendar:calendar-cache-evict-event` uses direct eviction in the Rust delete path;
its queue remains declared. These dispositions describe the code, not a completed
moved-instance job run. The accepted incomplete People memory and Commitments extraction
rows likewise cannot be promoted to executed passes by an inventory.

Fixture classes below come from the canonical dispositions: `none` needs no outside
service, `model` needs the local model fixture, `standin` needs a test peer, and `push`
needs the recording push peer. These are setup classes, not assertions that other
classes never make an outbound request. Every outbound execution still needs a receipt
from a private-network peer while external TCP and DNS probes keep failing.

**F21 live result: eight kinds passed with eight detected wrong-result controls.**
After installing the bundled optional modules, the moved synthetic instance reported
all 68 runtime declarations, exactly matching the source inventory. Declaration
coverage does not count as execution coverage. No earlier result is counted as a
new F21 pass; outbound job receipts remain uncollected.

| Checklist kind                             | Runtime counterpart when different                                 | Fixture |
| ------------------------------------------ | ------------------------------------------------------------------ | ------- |
| `backtrack:backtrack.index`                | same                                                               | model   |
| `backtrack:backtrack.upkeep`               | same                                                               | none    |
| `briefings:briefings-run`                  | same                                                               | model   |
| `briefings:briefings-run-now`              | same                                                               | model   |
| `calendar:calendar-cache-evict-event`      | same                                                               | none    |
| `calendar:calendar-day-plan-apply`         | same                                                               | standin |
| `commitments:commitments-email-judgement`  | same                                                               | model   |
| `commitments:commitments-extraction`       | same                                                               | model   |
| `connectors:calendar-monitor`              | same                                                               | standin |
| `connectors:email-monitor`                 | same                                                               | none    |
| `connectors:email-refresh-google`          | same                                                               | standin |
| `connectors:email-refresh-imap`            | same                                                               | standin |
| `connectors:email-refresh-sweep`           | same                                                               | none    |
| `connectors:google-sync`                   | same                                                               | standin |
| `connectors:google-sync-sweep`             | same                                                               | standin |
| `connectors:imap-sync`                     | same                                                               | standin |
| `connectors:outlook-calendar`              | same                                                               | standin |
| `finance:finance.connect-poll`             | same                                                               | standin |
| `finance:finance.sync-run`                 | same                                                               | standin |
| `goals:goals-memory-sync`                  | same                                                               | none    |
| `host:ai-purge-activity-detail`            | `host:ai.purge-activity-detail`                                    | none    |
| `host:ai-purge-audit-log`                  | `host:ai.purge-audit-log`                                          | none    |
| `host:chat.archive-day`                    | same                                                               | none    |
| `host:chat.deliver-reminder`               | same                                                               | push    |
| `host:chat.embed-turn`                     | same                                                               | model   |
| `host:chat.extract-facts`                  | same                                                               | model   |
| `host:chat.heartbeat-beat`                 | same                                                               | model   |
| `host:chat.heartbeat-notify`               | same                                                               | push    |
| `host:chat.heartbeat-sweep`                | same                                                               | none    |
| `host:chat.notify-reminder`                | same                                                               | push    |
| `host:chat.scheduled-read`                 | same                                                               | model   |
| `host:chat.scheduled-read-bookkeeping`     | same                                                               | model   |
| `host:chat.summarize-conversation`         | same                                                               | model   |
| `host:chat.voice-request`                  | same                                                               | model   |
| `host:connectors.email-refresh-account`    | `connectors:email-refresh-google`, `connectors:email-refresh-imap` | standin |
| `host:connectors.email-refresh-dispatch`   | `connectors:email-refresh-sweep`                                   | none    |
| `host:connectors.google-sync-continuation` | `connectors:google-sync`                                           | standin |
| `host:diagnostics.log_purge`               | same                                                               | none    |
| `host:export.build`                        | same                                                               | none    |
| `host:export.cleanup`                      | same                                                               | none    |
| `host:integrations.classifier-prepare`     | same                                                               | model   |
| `host:integrations.classifier-sort`        | same                                                               | model   |
| `host:notifications.digest.compose`        | same                                                               | standin |
| `host:notifications.push.deliver`          | same                                                               | push    |
| `host:notifications.push.summary`          | same                                                               | push    |
| `host:proactive-scan-source`               | `host:proactive.scan-source`                                       | none    |
| `host:system.focus-judgment-purge`         | same                                                               | none    |
| `host:system.upgrade-check`                | same                                                               | standin |
| `host:system.upgrade-notify`               | same                                                               | none    |
| `meals:meals-log-estimate`                 | same                                                               | model   |
| `meals:meals-meal-job`                     | same                                                               | model   |
| `meals:meals-plan-day`                     | same                                                               | model   |
| `meetings:meetings.capture-maintenance`    | same                                                               | standin |
| `meetings:meetings.recording-import`       | same                                                               | standin |
| `meetings:meetings.recording-memory`       | same                                                               | model   |
| `meetings:meetings.recording-notice`       | same                                                               | model   |
| `meetings:meetings.stop-summary`           | same                                                               | model   |
| `memory:memory.reembed-step`               | same                                                               | model   |
| `memory:memory.vault-ingest-nudge`         | same                                                               | model   |
| `memory:memory.vault-ingest-sweep`         | same                                                               | model   |
| `memory:memory.vault-ingest-tick`          | same                                                               | none    |
| `news:news-refresh`                        | same                                                               | standin |
| `news:news-revalidate`                     | same                                                               | standin |
| `notes:notes.sync`                         | same                                                               | model   |
| `notes:notes.sync-tick`                    | same                                                               | none    |
| `people:person-index`                      | same                                                               | none    |
| `people:sync-person-memory`                | same                                                               | none    |
| `tasks:tasks-deferred-status`              | same                                                               | none    |
| `tasks:tasks-recurrence`                   | same                                                               | none    |
| `wellness:wellness-export`                 | same                                                               | none    |
| `wellness:wellness-medication-reminder`    | same                                                               | none    |

## Moved-instance execution

A copied synthetic F14 disk was booted as one sealed guest. The installed F14
build was reused; F21 made no new package build. The external TCP and
DNS probes failed after boot and again after the eight job/control pairs. No
production or real-data source was used. These are real worker executions on the
moved installed instance, not host unit simulations.

| Kind (canonical checklist spelling) | Positive                                                   | Wrong-result control                                       |
| ----------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------------- |
| `tasks:tasks-deferred-status`       | Completed; requested task status present                   | Completed; different real task has wrong status            |
| `tasks:tasks-recurrence`            | Completed; past occurrence advanced                        | Completed; different real series still has a future date   |
| `wellness:wellness-export`          | Completed; downloaded page contains new check-in marker    | Completed; real export of another date window lacks marker |
| `backtrack:backtrack.upkeep`        | Completed; expired segment removed, fresh segment retained | Completed; reading retained segment as expired fails judge |
| `host:ai-purge-audit-log`           | Completed; expired marker removed, fresh marker retained   | Completed; retained marker fails expiry judge              |
| `host:ai-purge-activity-detail`     | Completed; expired marker removed, fresh marker retained   | Completed; retained marker fails expiry judge              |
| `host:diagnostics.log_purge`        | Completed; expired marker removed, fresh marker retained   | Completed; retained marker fails expiry judge              |
| `host:system.focus-judgment-purge`  | Completed; expired marker removed, fresh marker retained   | Completed; retained marker fails expiry judge              |

Each negative reports exactly one redirected real read, a completed job and a
missing expected result. No failed setup or failed job is credited as a control.
The other 60 runtime kinds have no F21 execution/control pair. In particular,
these eight kinds do not establish outbound-effect coverage.

## Drivers and host checks

All task drivers, logs and results stay in the task's private scratch folder,
represented below as `<F21_SCRATCH>`. They are not installed into the product.
The previous desktop and recovery drivers were copied from the F14 and F20
scratch folders; their originals were not edited.

- `kind_inventory.py` reads the manifests, Rust host registrations and canonical
  dispositions into a ledger. Its initial execution reports 68 runtime kinds,
  71 checklist rows, zero executed jobs and zero controls.
- `moved_jobs.py` targets an already moved synthetic instance. It adapts the
  Tasks, Wellness, Backtrack and four host retention checks to the destination's
  database socket, rather than assuming a fresh default instance.
- The Tasks control reads a newly created different real task. Each retention
  control reads the fresh marker that the worker correctly kept, in place of the
  expired marker. Both keep the real worker run and the existing result judge.
- A control counts only when exactly one read was redirected, a completed job
  reached the result judge, and that judge rejected the wrong result. A setup
  error or failed job cannot count as successful control evidence. Negative
  commands still exit 1; no control result is converted to a product pass.

Host validation collected in this task:

| Command                                                           | Result                                              | Limit                                             |
| ----------------------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------- |
| `python3 <F21_SCRATCH>/test_drivers.py`                           | 24 tests pass                                       | Unit simulations; no guest execution              |
| `pnpm test:rust-phase8-rehearsal-unit`                            | 18 tests pass                                       | Existing host rehearsal suite                     |
| `python3 -I rust-spike/cutover/parity/phase8_job_dispositions.py` | Zero source problems; all planted controls detected | Classification/source coverage, not job execution |

## Installed-write reconciliation

A fresh synthetic Docker source was generated, exported and fenced. Its archive
was imported by the copied F14 real importer and activated with the installed Rust
launcher and server. A fresh desktop profile connected to that moved instance,
signed in and created one task through the installed Tasks screen. The task was
then read through the authenticated Tasks route. The desktop and server ran on
one sealed guest; this is not another second-computer proof.

The real instance was frozen after that write. The pinned backup restored and
verified against its saved record list. An independent read-only database copy
of the frozen bytes contained the generated title, and that task's ID appeared
among the branch's added records. The new task remains in the pinned Rust branch
while the owner returns to the old data.

Before freeze, F20's `rust-plant` helper planted one completed job, one running job
and one rotated connector secret in the real moved database. **These job states
are SQL fixtures, not receipts from Rust performing outbound effects.** The
server was stopped before planting them. F21 did not install the F20 stub server.

Observed recovery results from this task:

| Check                      | Result                                                                                                        |
| -------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Prepare                    | One completed job, one owner-held job and one connector needing reconnection; recovery app and worker stopped |
| Wrong acceptance digest    | Refused; both recovery services stayed stopped                                                                |
| Correct digest             | Accepted; the real old app and worker ran, and the app's health route returned 200                            |
| Completed job after return | Stayed completed; no corresponding access reached the local recording peer during the 48-second observation   |
| Uncertain job after return | Stayed created with no start time                                                                             |
| Rotated connector          | Paused for reconnection; no stale refresh reached the peer                                                    |
| Original source            | All original containers stopped; independent source digest unchanged                                          |
| Duplicate-job control      | Reset the completed job on the recovery copy; a real request reached the peer and the no-repeat judge failed  |
| Unheld-work control        | Removed the uncertain job's hold on the recovery copy; it started, reached the peer and failed the hold judge |
| Final external seal        | External TCP and DNS probes still failed                                                                      |

The negative mutations affected only the disposable recovery copy. The peer ran
inside the sealed guest on its private Docker network path. The no-repeat and
hold claims above are bounded to the observation; they do not establish every
outbound handler's migration behavior.

## Not done

- Execute the other 60 runtime kinds and each required legacy scenario on the
  moved synthetic instance, with their own wrong-result controls and outbound receipts.
- Reconciliation after Rust actually completes or interrupts outbound work. The
  installed task write and recovery are real, but the queue facts here were planted.
- Any fresh real-data run; none was requested or created. Synthetic results must
  establish a need before coordinator approval for a new real-data copy is sought.

Driver corrections were checked locally: wait for the installed server's address
file; reuse the authenticated session; use the signed-in moved owner instead of
the first imported user; distinguish a Wellness export ID from its queue run ID.
The startup and export-ID regressions were observed failing with the old driver
behavior and passing after correction. No product code was changed.

The coordinator later cleared one sealed guest with a 12 GB available-memory guard.
The guest clock was synchronized after boot. The inherited service was stopped
before unlocking the headless key store and restarting it. The recovery results above were collected separately from the eight job pairs.

The owned guest was shut down after the final seal check. Both task-owned synthetic
overlays, the copied guest key and target folders were removed; host port reservations
were released. Private drivers, aggregate results and proof remain in the task scratch
folder. No fresh real-data copy was made and no production source was accessed.
