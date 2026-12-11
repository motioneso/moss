# Rust phase 8 F13 Linux parity rerun

## Interim release results

Both distributions passed backup creation and verification, Goals sync, Notes sync, heartbeat beat, voice request, proactive scan and IMAP refresh. Ubuntu-to-Fedora restore and sharing passed. The reverse pairing and debug fixture checks are still pending.

| OS | F6 pass / fail / incomplete | F13 pass / fail / incomplete | Total |
| --- | --- | --- | ---: |
| Ubuntu 24.04.5 | 107 / 8 / 3 | 99 / 2 / 17 | 118 |
| Fedora 45 Cloud | 110 / 6 / 2 | 97 / 2 / 19 | 118 |

The two failing release rows on each OS are `job:news:news-refresh` and `job:news:news-revalidate`. Both rejected the local feed as unreachable during preview. The fixture redirects a test site to a local HTTPS server. The release build omits the `fixture-web` feature that enables this redirect in `rust-spike/module-host/src/public_web.rs`. Separate debug probes are pending. This does not establish whether real feeds work on either OS.

The release mail fixture exercised the mail half of `job:host:connectors.email-refresh-account`. Its Google half requires the debug fixture, so the combined row remains incomplete. Commitments extraction and person-memory sync retain their F6 incomplete dispositions.

See the [F6 report](2026-12-10-phase8-f6-linux-rerun.md) for the baseline.


## Build and counting

The release build used `f118be523be5ce38449b75a6f1b476f8dfdba25c`, local main at build start. Local main subsequently advanced to `6f4839c6d`. These receipts apply to the build-start revision. F6 used `103ba5091`.

Each OS has 118 checklist rows. Counts represent unique rows. An actual release-row failure takes precedence over a later debug pass. The coordinator allowed debug push and recording-notice receipts to qualify their rows. Google, Outlook and Plaid fixture receipts are debug-only observations. The F6 totals used that run's counting rules, so a change of classification alone does not establish a product regression. A driver exit alone supplies no row verdict.

## Package setup

The original DEB and RPM matched across all 2,071 regular files under `/usr`. The first Fedora run stopped before producing a core receipt. Its instance fixture aborted in database initialization. The installed PostgreSQL binaries could not load the ICU 74 libraries used by the Ubuntu build. The task's initial packaging recipe omitted the Linux runtime dependencies copied by the project's PostgreSQL builder.

The corrected RPM uses PostgreSQL 17.11 and pgvector 0.8.7 built on Fedora with the repository's pinned source and build recipe. All 370 files outside PostgreSQL and the regenerated install manifest matched the original stage. The source release server's SHA-256 is `c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64`. The rerun started from a fresh Fedora 45 Cloud guest. Its installed `initdb` and `postgres` both loaded ICU 78 from the package and reported version 17.11.

The Fedora fixture runs with SELinux Enforcing and a guest-only policy allowing the SSH session to bind the parity fixture ports. Ubuntu used 24.04.5 LTS. The debug distribution differs from the release distribution only in `moss-server`. It enables debug assertions and the test feed feature.

## Checks

The full host parity test directory passed 259 tests. The job disposition and schedule checks passed. Both guest packages passed their release update checks.

## Checklist comparison

A single status means the row kept its F6 result. Arrows show changes.

| Checklist row | Ubuntu F6 → F13 | Fedora F6 → F13 |
| --- | --- | --- |
| `signin` | pass | pass |
| `chat-tools` | pass | pass |
| `today-real` | pass | pass |
| `backup-create` | fail → pass | pass |
| `backup-verify` | incomplete → pass | pass |
| `restore-second-vm` | pass | pass → incomplete |
| `phone-sharing` | pass | pass → incomplete |
| `module:backtrack:read` | pass | pass |
| `module:backtrack:write` | pass | pass |
| `module:briefings:read` | pass | pass |
| `module:briefings:write` | pass | pass |
| `module:calendar:read` | pass | pass |
| `module:calendar:write` | pass | pass |
| `module:commitments:read` | pass | pass |
| `module:commitments:write` | pass | pass |
| `module:connectors:read` | pass | pass |
| `module:connectors:write` | pass | pass |
| `module:email:read` | pass | pass |
| `module:email:write` | pass | pass |
| `module:finance:read` | pass | pass |
| `module:finance:write` | pass | pass |
| `module:goals:read` | pass | pass |
| `module:goals:write` | pass | pass |
| `module:meals:read` | pass | pass |
| `module:meals:write` | pass | pass |
| `module:meetings:read` | pass | pass |
| `module:meetings:write` | pass | pass |
| `module:memory:read` | pass | pass |
| `module:memory:write` | pass | pass |
| `module:news:read` | pass | pass |
| `module:news:write` | pass | pass |
| `module:notes:read` | pass | pass |
| `module:notes:write` | pass | pass |
| `module:people:read` | pass | pass |
| `module:people:write` | pass | pass |
| `module:scratchpad:read` | pass | pass |
| `module:scratchpad:write` | pass | pass |
| `module:sports:read` | pass | pass |
| `module:sports:write` | pass | pass |
| `module:tasks:read` | pass | pass |
| `module:tasks:write` | pass | pass |
| `module:weather:read` | pass | pass |
| `module:weather:write` | pass | pass |
| `module:web:read` | pass | pass |
| `module:web:write` | pass | pass |
| `module:wellness:read` | pass | pass |
| `module:wellness:write` | pass | pass |
| `job:backtrack:backtrack.index` | pass | pass |
| `job:backtrack:backtrack.upkeep` | pass | pass |
| `job:briefings:briefings-run` | pass | pass |
| `job:briefings:briefings-run-now` | pass | pass |
| `job:calendar:calendar-cache-evict-event` | pass | pass |
| `job:calendar:calendar-day-plan-apply` | pass → incomplete | pass → incomplete |
| `job:commitments:commitments-email-judgement` | pass | pass |
| `job:commitments:commitments-extraction` | incomplete | incomplete |
| `job:connectors:calendar-monitor` | pass → incomplete | pass → incomplete |
| `job:connectors:email-monitor` | pass | pass |
| `job:connectors:email-refresh-google` | pass → incomplete | pass → incomplete |
| `job:connectors:email-refresh-imap` | fail → pass | fail → pass |
| `job:connectors:email-refresh-sweep` | pass | pass |
| `job:connectors:google-sync` | pass → incomplete | pass → incomplete |
| `job:connectors:google-sync-sweep` | pass → incomplete | pass → incomplete |
| `job:connectors:imap-sync` | pass | pass |
| `job:connectors:outlook-calendar` | pass → incomplete | pass → incomplete |
| `job:finance:finance.connect-poll` | pass → incomplete | pass → incomplete |
| `job:finance:finance.sync-run` | pass → incomplete | pass → incomplete |
| `job:goals:goals-memory-sync` | fail → pass | fail → pass |
| `job:meals:meals-log-estimate` | pass | pass |
| `job:meals:meals-meal-job` | pass | pass |
| `job:meals:meals-plan-day` | pass | pass |
| `job:meetings:meetings.capture-maintenance` | pass | pass |
| `job:meetings:meetings.recording-import` | pass | pass |
| `job:meetings:meetings.recording-memory` | pass | pass |
| `job:meetings:meetings.recording-notice` | pass → incomplete | pass → incomplete |
| `job:meetings:meetings.stop-summary` | pass | pass |
| `job:memory:memory.reembed-step` | pass | pass |
| `job:memory:memory.vault-ingest-nudge` | pass | pass |
| `job:memory:memory.vault-ingest-sweep` | pass | pass |
| `job:memory:memory.vault-ingest-tick` | pass | pass |
| `job:news:news-refresh` | pass → fail | pass → fail |
| `job:news:news-revalidate` | pass → fail | pass → fail |
| `job:notes:notes.sync` | fail → pass | fail → pass |
| `job:notes:notes.sync-tick` | pass | pass |
| `job:people:person-index` | pass | pass |
| `job:people:sync-person-memory` | incomplete | incomplete |
| `job:tasks:tasks-deferred-status` | pass | pass |
| `job:tasks:tasks-recurrence` | pass | pass |
| `job:wellness:wellness-export` | pass | pass |
| `job:wellness:wellness-medication-reminder` | pass | pass |
| `job:host:ai-purge-activity-detail` | pass | pass |
| `job:host:ai-purge-audit-log` | pass | pass |
| `job:host:chat.archive-day` | pass | pass |
| `job:host:chat.deliver-reminder` | fail → incomplete | fail → incomplete |
| `job:host:chat.embed-turn` | pass | pass |
| `job:host:chat.extract-facts` | pass | pass |
| `job:host:chat.heartbeat-beat` | fail → pass | fail → pass |
| `job:host:chat.heartbeat-notify` | pass → incomplete | pass → incomplete |
| `job:host:chat.heartbeat-sweep` | pass | pass |
| `job:host:chat.notify-reminder` | pass | pass |
| `job:host:chat.scheduled-read` | pass | pass |
| `job:host:chat.scheduled-read-bookkeeping` | pass | pass |
| `job:host:chat.summarize-conversation` | pass | pass |
| `job:host:chat.voice-request` | fail → pass | fail → pass |
| `job:host:connectors.email-refresh-account` | pass → incomplete | pass → incomplete |
| `job:host:connectors.email-refresh-dispatch` | pass | pass |
| `job:host:connectors.google-sync-continuation` | pass → incomplete | pass → incomplete |
| `job:host:diagnostics.log_purge` | pass | pass |
| `job:host:export.build` | pass | pass |
| `job:host:export.cleanup` | pass | pass |
| `job:host:integrations.classifier-prepare` | pass | pass |
| `job:host:integrations.classifier-sort` | pass | pass |
| `job:host:notifications.digest.compose` | pass | pass |
| `job:host:notifications.push.deliver` | pass → incomplete | pass → incomplete |
| `job:host:notifications.push.summary` | pass → incomplete | pass → incomplete |
| `job:host:proactive-scan-source` | fail → pass | pass |
| `job:host:system.focus-judgment-purge` | pass | pass |
| `job:host:system.upgrade-check` | pass | pass |
| `job:host:system.upgrade-notify` | pass | pass |
