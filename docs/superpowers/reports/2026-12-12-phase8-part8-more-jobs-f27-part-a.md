# Phase 8 follow-up F27 part A: the 17 open F25 part 1 kinds

Task JS-584. **8 additional kinds proven; 9 remain unproven.** Runbook row 7
remains **Partly**; this report authorizes no production move. The scope is exactly
the 17 kinds in F25 part 1’s Not done table; F27 part B is excluded.

## What ran

One task-owned 5 GB overlay of the F14 moved synthetic installation ran the
installed 7.0.0 package. It was initially shut down to yield to the coordinator’s
paired task, then resumed only after that pair was off, with 34 GB available,
the 17 GB boot floor and a live 12 GB guard. The guest clock was synchronized
after boot. Initial and final external TCP/DNS probes all failed.

F25 part 1’s private Python runners and parity directory were copied byte for
byte into `<F27A_SCRATCH>/copied`; originals were not edited. The task adapters
load the committed `moved_job_controls.py`, `moved_local_jobs.py`,
`moved_model_jobs.py` and `moved_model_controls.py` helpers from
`rust-spike/cutover/rehearsal` in `~/Jarv1s`. All scripts, logs and results stay
in `<F27A_SCRATCH>`. The new controls call `effect_pair` from
`moved_job_controls.py`; the other three helpers remain unmodified imports and
references because their existing row adapters cover F25’s already closed kinds.
Model connection names include a fresh UUID per owner;
multiline diagnostic SQL values are hex encoded before the moved reader splits
lines. No production instance or live development database was used.

Every pass below requires a completed installed-worker run plus its persisted
result. The same judge then re-reads the same predicate after a real mutation on
the disposable copy and fails. Every outbound pass has receipts from the local
peer within its observation window; setup/discovery traffic is excluded.
Both sweeps are observed through the descendant sync’s saved result; the email
refresh sweep also judges its exact dispatch. Their receipts come from descendant
work, not a request made directly by a sweep. Automatic sync schedules were
quieted and markers were unique to each check.

The initial app startup collided with a peer after reboot cleared guest port
reservations. Stopping the peers and reserving the app port first recovered
startup without changing the installed package. Peers used claimed development
ports. The model, Google and Outlook peers recorded real requests; the HTTP
proxies kept method, path, status and body digest, not authorization headers.

## New proof

| Kind                                  | Saved result                                                                     | Own wrong-result control                                               | Local receipt count | Completed run                          |
| ------------------------------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ------------------- | -------------------------------------- |
| `calendar:calendar-cache-evict-event` | Removed the planted cached event.                                                | Restore that same event; count changes from 0 to 1.                    | Local only          | `1438c3b4-23bc-44d2-9d80-98e678ca4349` |
| `connectors:calendar-monitor`         | Saved this account’s fresh ok monitor result after a live calendar read.         | Delete that preference; count changes from 1 to 0.                     | 1                   | `e95286e7-5a31-4714-a040-f8a16fa0d4c2` |
| `connectors:email-refresh-google`     | Imported the peer’s unique message subject.                                      | Delete that message; count changes from 1 to 0.                        | 2                   | `78cc3780-464b-45cb-b9db-cef3feed06ca` |
| `connectors:email-refresh-sweep`      | Dispatched the exact refresh/account job and imported the peer’s unique message. | Delete that dispatch; the same combined predicate changes from 1 to 0. | 4                   | `12240c09-50b8-494e-8bbe-9a14567caef4` |
| `connectors:google-sync`              | Imported the peer’s unique calendar event.                                       | Delete that event; count changes from 1 to 0.                          | 4                   | `164c0786-4255-4e07-9e28-21856c73605a` |
| `connectors:google-sync-sweep`        | Imported the peer’s unique event after the sweep ran for the failed account.     | Delete that event; count changes from 1 to 0.                          | 5                   | `f03eca78-cb18-498b-b9a7-62061d6828ed` |
| `connectors:outlook-calendar`         | Imported the peer’s unique Outlook event.                                        | Delete that event; count changes from 1 to 0.                          | 37                  | `ed3bfa0c-e8c6-4776-aaf7-d1e16ccce6dc` |
| `host:chat.heartbeat-beat`            | Saved the model-assisted check-in naming the planted due task.                   | Replace that body; marker count changes from 1 to 0.                   | 1                   | `8cbd1e93-40a2-48e3-8617-5da2c07483cb` |

Heartbeat coverage is the due-task, model-assisted message path; it does not
prove push delivery, every source, mutes, or every allowance branch. Calendar
monitor coverage is a successful empty action plan with a fresh saved monitor
result, not automated model-created calendar changes. Email-refresh sweep’s
predicate names its exact refresh/account idempotency key, so continuation jobs
cannot satisfy it by accident. Calendar eviction is a real queued handler in
`modules/calendar/src/jobs.rs`, not a declaration-only row.

Google’s release-capable loopback configuration and Outlook’s loopback binding
were exercised on the installed package; F25’s broader stand-in build limitation
does not apply to these new passes.

## Not done

| Kind                                 | Why unproven / what Ben would need to decide                                                                                                                                                                        |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `calendar:calendar-day-plan-apply`   | The first completed apply left its item pending with no peer write, and the Google-only retry timed out without reserving a plan; Ben would need to choose a focused apply diagnosis before this kind can count.    |
| `commitments:commitments-extraction` | Both legacy text providers still return no boundaries, so there is no saved candidate to remove; Ben would need to approve a text-extraction feature specification.                                                 |
| `connectors:email-refresh-imap`      | The shell refuses the existing mail stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local mail test path.                                                       |
| `connectors:imap-sync`               | The shell refuses the existing mail stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local mail test path.                                                       |
| `finance:finance.connect-poll`       | The shell refuses the existing Plaid stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local bank test path.                                                      |
| `finance:finance.sync-run`           | The shell refuses the existing Plaid stand-in setting in release builds; Ben would need to choose a fixture-enabled build or a supported local bank test path.                                                      |
| `host:chat.deliver-reminder`         | The release push sender ignores its local test-peer redirect, so no sealed local push receipt is available through that path; Ben would need to choose a fixture-enabled build or a supported local push test path. |
| `host:chat.heartbeat-notify`         | The release push sender ignores its local test-peer redirect, so no sealed local push receipt is available through that path; Ben would need to choose a fixture-enabled build or a supported local push test path. |
| `host:chat.notify-reminder`          | A saved notification alone cannot establish push delivery and the release sender ignores its local test-peer redirect; Ben would need to choose a fixture-enabled build or a supported local push test path.        |

Mail and Plaid restrictions are source findings in
`rust-spike/shell/app/src/modules.rs`, whose local redirects require debug
assertions. Push’s `test_peer` in `rust-spike/host-jobs/src/sender.rs` returns
no redirect in a release build. The legacy providers in
`packages/notes/src/commitment-provider.ts` and
`packages/chat/src/commitment-provider.ts` return no extraction boundaries.
These are not new live passes or live failing controls; no guard was weakened
and the installed package was not replaced.

## Checks and retained evidence

- `pnpm test:rust-phase8-rehearsal-unit`: **58 tests passed**.
- `python3 -I rust-spike/cutover/parity/phase8_job_dispositions.py`:
  **zero source problems; planted source controls detected**.
- Task peer host smoke: **passed**, followed by stopping host peers and releasing
  their claimed ports; host requests are not counted as moved-job receipts.
- `<F27A_SCRATCH>/results/<kind>.json`: each completed run, positive judge,
  failed wrong-result judge, exact predicate, post-control read and receipts.
- `<F27A_SCRATCH>/result-summary.txt`, `jobs-final-probe.json` and
  `cleanup.log`: real result summary, final seal and owned-resource cleanup.
- The guest and peers were stopped, the task overlay and copied SSH key removed,
  and the host port released. No cargo build or target directory was created.

For the retained scratch, `python3 <F27A_SCRATCH>/summarize.py` prints the
collected evidence without inferring additional passes. The named task proof
artifact preserves the real command outputs and per-kind controls. There is
no screenshot claim for this backend-only proof, no second-computer claim and
no change to the production readiness decision.
