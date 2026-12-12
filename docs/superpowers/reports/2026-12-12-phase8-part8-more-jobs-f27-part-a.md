# Phase 8 follow-up F27 part A: the 17 open F25 part 1 kinds

Task JS-584. **In progress: no new moved-instance job proof counted yet.**
Runbook row 7 remains **Partly**; this report authorizes no production move.
The scope is exactly the 17 kinds in F25 part 1's Not done table; F27 part B
and F25 part 2 are excluded.

## Preparation and evidence boundary

F25 part 1's private Python runners and parity directory were copied without
editing the originals into `<F27A_SCRATCH>/copied`. Task-owned adapters reuse
`moved_job_controls.py`, `moved_local_jobs.py`, `moved_model_jobs.py` and
`moved_model_controls.py` from `rust-spike/cutover/rehearsal` in `~/Jarv1s`.
All private scripts, logs and results stay in `<F27A_SCRATCH>`.

A fresh overlay of the synthetic F14 moved server disk booted as one sealed
5 GB guest with coordinator approval, the 17 GB boot floor and 12 GB running
guard. Its clock was synchronized and initial external TCP/DNS probes all
failed. The guest was shut down to yield the slot to a two-guest task before
any job checks ran. The coordinator then held boots for box memory pressure.
That boot and the host tests below establish no additional job-kind pass.

The task-owned local peer proxies were checked on the host: real Google and
Outlook requests traverse the proxies, each proxy records method, path, status
and a request-body digest, and Google's command channel plants and reads its
own marker event. The model peer answers health on a reserved port. These are
harness checks, not moved-instance job results or outbound job receipts.

## Source findings to verify against the installed guest

The current source has a queued Calendar eviction handler in
`modules/calendar/src/jobs.rs`; the F25 declared-only wording is too broad.
Its installed execution and a restored-event wrong-result control remain to
be run. Google's `GoogleConfig::test_only_loopback` and the shell's
`test_only_google_token_url` wiring do not require a debug build; Outlook's
loopback `OutlookBinding` also has no debug guard. The older stand-in harness's
build restriction does not establish those paths are unavailable in this
installed release. Live proof is still required for each kind.

## Not done

| Kind | Why unproven / what is needed |
| --- | --- |
| `calendar:calendar-cache-evict-event` | The queued adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `calendar:calendar-day-plan-apply` | The Google/model briefing adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `commitments:commitments-extraction` | Both legacy text providers still return no boundaries, so there is no saved candidate to remove; Ben would need to approve a text-extraction feature specification. |
| `connectors:calendar-monitor` | The Google live-context adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `connectors:email-refresh-google` | The Google mailbox adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `connectors:email-refresh-imap` | The shell refuses the existing mail stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local mail test path. |
| `connectors:email-refresh-sweep` | The pending-refresh dispatch adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `connectors:google-sync` | The Google Calendar adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `connectors:google-sync-sweep` | The failed-account recovery adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `connectors:imap-sync` | The shell refuses the existing mail stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local mail test path. |
| `connectors:outlook-calendar` | The Outlook reader adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `finance:finance.connect-poll` | The shell refuses the existing Plaid stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local bank test path. |
| `finance:finance.sync-run` | The shell refuses the existing Plaid stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local bank test path. |
| `host:chat.deliver-reminder` | The release push sender ignores its local test-peer redirect, so no sealed local push receipt is available through that path; Ben would need to choose a fixture-enabled build or a supported local push test path. |
| `host:chat.heartbeat-beat` | The due-task/model adapter is prepared but has not run on the moved guest; a bounded guest slot is needed, with no Ben decision needed. |
| `host:chat.heartbeat-notify` | The release push sender ignores its local test-peer redirect, so no sealed local push receipt is available through that path; Ben would need to choose a fixture-enabled build or a supported local push test path. |
| `host:chat.notify-reminder` | A saved notification alone cannot establish push delivery and the release sender ignores its local test-peer redirect; Ben would need to choose a fixture-enabled build or a supported local push test path. |

The source evidence for the release restrictions is in
`rust-spike/shell/app/src/modules.rs` (mail and Plaid) and
`rust-spike/host-jobs/src/sender.rs` (push). The empty text providers are
`packages/notes/src/commitment-provider.ts` and
`packages/chat/src/commitment-provider.ts`. These findings do not claim new
live failing controls, nor permission to weaken guards or replace the package.

## Checks

- `pnpm test:rust-phase8-rehearsal-unit`: **58 tests passed**.
- `python3 -I rust-spike/cutover/parity/phase8_job_dispositions.py`:
  **zero source problems; planted source controls detected**.
- Task-owned peer host smoke: **passed**, with peer processes stopped and
  their reserved ports released afterward.
