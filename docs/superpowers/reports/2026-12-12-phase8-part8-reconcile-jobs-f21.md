# Phase 8 part 8: installed-write reconciliation and job inventory (F21)

Task JS-577. **In progress: runbook row 7 remains Partly.** This follows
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

**F21 execution status for every row below: not run.** No earlier F20 or parity
result is counted as a new F21 pass. No receipt has been collected in this task.

| Checklist kind | Runtime counterpart when different | Fixture |
| --- | --- | --- |
| `backtrack:backtrack.index` | same | model |
| `backtrack:backtrack.upkeep` | same | none |
| `briefings:briefings-run` | same | model |
| `briefings:briefings-run-now` | same | model |
| `calendar:calendar-cache-evict-event` | same | none |
| `calendar:calendar-day-plan-apply` | same | standin |
| `commitments:commitments-email-judgement` | same | model |
| `commitments:commitments-extraction` | same | model |
| `connectors:calendar-monitor` | same | standin |
| `connectors:email-monitor` | same | none |
| `connectors:email-refresh-google` | same | standin |
| `connectors:email-refresh-imap` | same | standin |
| `connectors:email-refresh-sweep` | same | none |
| `connectors:google-sync` | same | standin |
| `connectors:google-sync-sweep` | same | standin |
| `connectors:imap-sync` | same | standin |
| `connectors:outlook-calendar` | same | standin |
| `finance:finance.connect-poll` | same | standin |
| `finance:finance.sync-run` | same | standin |
| `goals:goals-memory-sync` | same | none |
| `host:ai-purge-activity-detail` | `host:ai.purge-activity-detail` | none |
| `host:ai-purge-audit-log` | `host:ai.purge-audit-log` | none |
| `host:chat.archive-day` | same | none |
| `host:chat.deliver-reminder` | same | push |
| `host:chat.embed-turn` | same | model |
| `host:chat.extract-facts` | same | model |
| `host:chat.heartbeat-beat` | same | model |
| `host:chat.heartbeat-notify` | same | push |
| `host:chat.heartbeat-sweep` | same | none |
| `host:chat.notify-reminder` | same | push |
| `host:chat.scheduled-read` | same | model |
| `host:chat.scheduled-read-bookkeeping` | same | model |
| `host:chat.summarize-conversation` | same | model |
| `host:chat.voice-request` | same | model |
| `host:connectors.email-refresh-account` | `connectors:email-refresh-google`, `connectors:email-refresh-imap` | standin |
| `host:connectors.email-refresh-dispatch` | `connectors:email-refresh-sweep` | none |
| `host:connectors.google-sync-continuation` | `connectors:google-sync` | standin |
| `host:diagnostics.log_purge` | same | none |
| `host:export.build` | same | none |
| `host:export.cleanup` | same | none |
| `host:integrations.classifier-prepare` | same | model |
| `host:integrations.classifier-sort` | same | model |
| `host:notifications.digest.compose` | same | standin |
| `host:notifications.push.deliver` | same | push |
| `host:notifications.push.summary` | same | push |
| `host:proactive-scan-source` | `host:proactive.scan-source` | none |
| `host:system.focus-judgment-purge` | same | none |
| `host:system.upgrade-check` | same | standin |
| `host:system.upgrade-notify` | same | none |
| `meals:meals-log-estimate` | same | model |
| `meals:meals-meal-job` | same | model |
| `meals:meals-plan-day` | same | model |
| `meetings:meetings.capture-maintenance` | same | standin |
| `meetings:meetings.recording-import` | same | standin |
| `meetings:meetings.recording-memory` | same | model |
| `meetings:meetings.recording-notice` | same | model |
| `meetings:meetings.stop-summary` | same | model |
| `memory:memory.reembed-step` | same | model |
| `memory:memory.vault-ingest-nudge` | same | model |
| `memory:memory.vault-ingest-sweep` | same | model |
| `memory:memory.vault-ingest-tick` | same | none |
| `news:news-refresh` | same | standin |
| `news:news-revalidate` | same | standin |
| `notes:notes.sync` | same | model |
| `notes:notes.sync-tick` | same | none |
| `people:person-index` | same | none |
| `people:sync-person-memory` | same | none |
| `tasks:tasks-deferred-status` | same | none |
| `tasks:tasks-recurrence` | same | none |
| `wellness:wellness-export` | same | none |
| `wellness:wellness-medication-reminder` | same | none |

## Drivers and host checks

All task drivers, logs and results stay in the task's private scratch folder,
represented below as `<F21_SCRATCH>`. They are not installed into the product.
The previous desktop and recovery drivers were copied from the F14 and F20
scratch folders; their originals were not edited.

- `kind_inventory.py` reads the manifests, Rust host registrations and canonical
  dispositions into a ledger. Its initial execution reports 68 runtime kinds,
  71 checklist rows, zero executed jobs and zero controls.
- `moved_jobs.py` targets an already moved synthetic instance. It adapts the
  deferred-status check and four host retention checks to the destination's
  database socket, rather than assuming a fresh default instance.
- The Tasks control reads a newly created different real task. Each retention
  control reads the fresh marker that the worker correctly kept, in place of the
  expired marker. Both keep the real worker run and the existing result judge.
- A control counts only when exactly one read was redirected, a completed job
  reached the result judge, and that judge rejected the wrong result. A setup
  error or failed job cannot count as successful control evidence. Negative
  commands still exit 1; no control result is converted to a product pass.

Host validation collected in this task:

| Command | Result | Limit |
| --- | --- | --- |
| `python3 <F21_SCRATCH>/test_drivers.py` | 8 tests pass | Unit simulations; no guest execution |
| `pnpm test:rust-phase8-rehearsal-unit` | 18 tests pass | Existing host rehearsal suite |
| `python3 -I rust-spike/cutover/parity/phase8_job_dispositions.py` | Zero source problems; all planted controls detected | Classification/source coverage, not job execution |

## Installed-write reconciliation

Not yet run. F20's recovery helper explicitly installs a stub server and plants
Rust-side SQL writes. Its synthetic duplicate and hold controls are useful prior
backend evidence, but cannot establish a desktop app accepting writes. F21 must
use the installed server, drive new writes through the installed desktop, retain
the frozen branch, prepare and accept the recovery copy, and observe duplicate
and unheld-work controls against the recording peer before claiming this gap closed.

## Not done

- Execute each required kind on the moved synthetic instance and fail its own
  wrong-result control, with receipts for outbound kinds and repeated seal probes.
- Installed desktop writes followed by freeze, reconciliation and return to the
  old app, with fresh duplicate-effect and uncertain-work controls.
- Any fresh real-data run; none was requested or created. Synthetic results must
  establish a need before coordinator approval for a new real-data copy is sought.

The coordinator assigned host work while VM slots were occupied. Synthetic overlay
disks were prepared without booting guests. This report will record any later
execution separately; host tests are not substituted for those observations.
