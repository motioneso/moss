# Phase 8 follow-up F25 part 1: more moved-instance job checks

Task JS-581. **Partial: 13 of the assigned 30 kinds proven; 17 remain unproven.**
Runbook row 7 remains **Partly**. This report authorizes no production move.
It adds executions to [F21](2026-12-12-phase8-part8-reconcile-jobs-f21.md), without
recounting F21's eight passes or claiming any result from F25 part 2.

## Assignment and environment

The share is the first 30 previously unproven runtime kinds in F21 table order,
from `backtrack:backtrack.index` through `host:chat.summarize-conversation`.
Legacy checklist aliases are deduplicated before counting runtime kinds. This
share excludes `host:chat.voice-request`, every export kind and the other part's
remaining kinds. The table below accounts for all 30 assigned kinds.

F21's private drivers were copied, never edited. A disposable overlay of the
synthetic moved F14 disk reused its installed package, generated account and
signed-in session. Startup waited for `running.json`; database reads followed
the signed-in owner rather than choosing the first imported account. Optional
modules were installed from the bundled catalog. No package was rebuilt, no
real-data copy was made and no production or live dev database was accessed.

The coordinator approved one sealed 5 GB guest with a 17 GB boot floor and a
12 GB running memory guard. The guest clock was synchronized after boot.
The guard later saved and
stopped the owned guest during a repeat that was adding fuller evidence fields;
that interrupted repeat contributes no additional kind. A coordinator-approved
finishing restore resynchronized the clock, stopped resumed task drivers and
peers, collected results and repeated the seal probes: **all still failed**.

## Fresh executions and wrong-result controls

Each pass below has a real completed worker run and its own persisted result.
A control uses the same result predicate after removing/changing that result on
the disposable instance, except Archive, which reads the person's different real
file. It must first pass with the correct result and then fail with the wrong
result. Setup errors, failed jobs and already absent results cannot count as
controls. These are checker-sensitivity controls, not mutated installed handlers.

| Runtime kind                              | Correct result                                                           | Wrong-result control                            | Local peer receipt                      |
| ----------------------------------------- | ------------------------------------------------------------------------ | ----------------------------------------------- | --------------------------------------- |
| `backtrack:backtrack.index`               | New screen passage and embedding saved                                   | Clear that passage's vector                     | Embeddings POST                         |
| `briefings:briefings-run`                 | Due definition's successful run and summary saved                        | Remove that saved briefing run                  | Chat completions POST                   |
| `briefings:briefings-run-now`             | Manual definition's successful run and summary saved                     | Remove that saved briefing run                  | Chat completions POST                   |
| `commitments:commitments-email-judgement` | Cached synthetic thread yields the expected candidate and item judgement | Remove that thread's candidate                  | Chat completions POST                   |
| `connectors:email-monitor`                | Synthetic cached account gets a timestamped monitor outcome              | Remove that account's monitor outcome           | None: cached email context only         |
| `goals:goals-memory-sync`                 | Renamed goal's exact summary, alias and synced version saved             | Replace that entity's summary                   | None                                    |
| `host:chat.archive-day`                   | Both turns written beside an unchanged person-written note               | Read the person's note as the generated archive | None                                    |
| `host:chat.embed-turn`                    | Thread has one chunk from the configured embedding model                 | Remove that thread's chunk                      | Embeddings POST                         |
| `host:chat.extract-facts`                 | Thread has the expected active oat-milk preference                       | Change that fact's object text                  | Chat completions POST                   |
| `host:chat.heartbeat-sweep`               | A new beat for the due owner is queued                                   | Remove that newly queued beat                   | None: dispatch only                     |
| `host:chat.scheduled-read`                | Reserved reply names the task and the attempt ends terminal              | Replace that reply's body                       | Chat completions POST                   |
| `host:chat.scheduled-read-bookkeeping`    | Expired-lease fixture yields a terminal task report                      | Replace that report's body                      | Chat completions POST in fixture window |
| `host:chat.summarize-conversation`        | Fixture summary at revision 1 covers the last message                    | Clear that thread's summary                     | Chat completions POST                   |

Nine kinds have their own observed outbound model request. Receipt windows begin
after provider/embedding setup, so model discovery does not count as an outbound
job receipt. Receipts record request path, model, sequence and body digest, not
message text. A repeat of the first four model rows also used one fresh peer
process and reserved endpoint per row and recorded the worker run ID with its
receipt. The five chat model rows retain their earlier completed pair and receipt
window, but have no recorded worker run ID or per-result receipt detail. Their raw
receipts are associated by observation window, order and count, not a persisted
run-to-request link.

The AI provider was configured through the authenticated provider route using a
synthetic fixture credential; model eligibility was fixture SQL. Embeddings used
the normal settings route. Internal jobs reused the parity queue envelope; API
triggers were used for Briefings and Goals. Inputs such as cached email and chat
turns are SQL fixtures, not claims of real mail ingestion. Email monitor coverage
is its saved cache outcome; sweep coverage is dispatch, not the beat result.
Archive preserves the person's note; this does not prove Notes extraction.
Scheduled-read coverage is a successful report in the ordinary and expired-lease
fixtures. The latter does not assert a second attempt or exactly one report, so it
does not establish that recovery caused the report. It does not cover every lease,
retry or cross-account behavior.

The initial Goals reader split a multiline SQL value into separate output rows,
so its completed job failed the baseline judge and no control was credited.
Encoding that value into one SQL output row fixed the driver; the rerun passed
its exact summary/version check and rejected a changed summary. Host regression
coverage checks the multiline framing. No product code was changed.

Host tests cover shared judges and selected adapters. Direct fake-database tests
for chat summary/embedding, facts, scheduled reads and email monitor remain a
minor review follow-up; their generic result controls are tested, but their full
adapter orchestration is not covered by host tests.

## Not done

| Assigned runtime kind                 | Why unproven / next decision or work                                                                                                                                            |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `calendar:calendar-cache-evict-event` | Declared queue; Rust deletes evict directly. Ben must decide whether a direct-delete result/control is acceptable or queued execution must be implemented.                      |
| `calendar:calendar-day-plan-apply`    | Not attempted; the existing provider stand-in setup was not adapted to this installed instance. No pass or failed control is claimed; a separate bounded fixture run is needed. |
| `commitments:commitments-extraction`  | Both legacy text providers return no candidates. Ben must approve a text-extraction feature spec before a meaningful saved-effect proof exists.                                 |
| `connectors:calendar-monitor`         | Not attempted; the existing provider stand-in setup was not adapted to this installed instance. No pass or failed control is claimed; a separate bounded fixture run is needed. |
| `connectors:email-refresh-google`     | Not attempted; the existing provider stand-in setup was not adapted to this installed instance. No pass or failed control is claimed; a separate bounded fixture run is needed. |
| `connectors:email-refresh-imap`       | Not attempted; the existing local mail transport is debug-only. Ben must choose a fixture-enabled build or a supported local mail test path.                                    |
| `connectors:email-refresh-sweep`      | Not attempted; a queue-only fixture can plant a pending Google mail refresh and check one account refresh job is queued. No mail login or Ben decision is needed.               |
| `connectors:google-sync`              | Not attempted; the existing provider stand-in setup was not adapted to this installed instance. No pass or failed control is claimed; a separate bounded fixture run is needed. |
| `connectors:google-sync-sweep`        | Not attempted; the existing provider stand-in setup was not adapted to this installed instance. No pass or failed control is claimed; a separate bounded fixture run is needed. |
| `connectors:imap-sync`                | Not attempted; the existing local mail transport is debug-only. Ben must choose a fixture-enabled build or a supported local mail test path.                                    |
| `connectors:outlook-calendar`         | Not attempted; the existing provider stand-in setup was not adapted to this installed instance. No pass or failed control is claimed; a separate bounded fixture run is needed. |
| `finance:finance.connect-poll`        | Not attempted; the existing Plaid loopback transport is debug-only. Ben must choose a fixture-enabled build or a supported local bank test path.                                |
| `finance:finance.sync-run`            | Not attempted; the existing Plaid loopback transport is debug-only. Ben must choose a fixture-enabled build or a supported local bank test path.                                |
| `host:chat.deliver-reminder`          | No push receipt collected: the installed release ignores the debug push-peer redirect. Ben must choose a fixture-enabled build or a supported local push test path.             |
| `host:chat.heartbeat-beat`            | Not attempted in this session; needs its own due-item/check-in result, wrong-result control and model receipt. No Ben decision is needed to continue this fixture.              |
| `host:chat.heartbeat-notify`          | No push receipt collected: the installed release ignores the debug push-peer redirect. Ben must choose a fixture-enabled build or a supported local push test path.             |
| `host:chat.notify-reminder`           | A notification-only check would not establish the required push receipt. Ben must choose a fixture-enabled build or a supported local push test path.                           |

The release push restriction is explicit in `rust-spike/host-jobs/src/sender.rs`:
the test peer setting is ignored outside debug builds; the installed binary also
lacked that setting's marker. The existing mail and Plaid stand-in settings are
explicitly refused in release builds in `rust-spike/shell/app/src/modules.rs`.
This run did not weaken those guards, substitute a debug server, compile another
package, use real credentials or treat an unattempted fixture as a product failure.
Google/Outlook fixture work is unfinished, not declared impossible.

## Reusable drivers and checks

Reusable code is under `rust-spike/cutover/rehearsal/` in `~/Jarv1s`:

- `moved_job_controls.py`: source-order assignment and the baseline/effect-removal
  judge, with required receipt presence for outbound effects.
- `moved_model_jobs.py`: existing Backtrack, Briefings and email judgement rows;
  chat summary, embedding, fact and scheduled-read result/control adapters.
- `moved_local_jobs.py`: cached email monitor, goal memory, Archive and heartbeat
  dispatch checks. All require an already authenticated disposable moved instance.

The caller owns the guest, signed-in client, moved SQL adapter and local peer;
these modules do not boot or install an instance. Private orchestration, copied
F21 drivers, logs, raw receipts and `execution-ledger.json` remain in
`<F25_1_SCRATCH>`; none is a product runtime component.

| Check                                                             | Observed result                                                | Limit                                           |
| ----------------------------------------------------------------- | -------------------------------------------------------------- | ----------------------------------------------- |
| `pnpm test:rust-phase8-rehearsal-unit`                            | 35 tests pass                                                  | Simulated host cases, not guest executions      |
| `python3 -I rust-spike/cutover/parity/phase8_job_dispositions.py` | Zero source problems; planted source controls detected         | Inventory/disposition coverage only             |
| Moved guest job checks                                            | 13 correct-result passes and 13 detected wrong-result controls | Only the 13 rows above                          |
| Local peer                                                        | Nine outbound job receipt windows                              | No push, mail, bank or calendar receipt claimed |
| Final external seal                                               | TCP and DNS probes all fail                                    | This sealed synthetic guest only                |

The owned guest was destroyed after the final seal. Its overlay, saved memory
and copied guest key were deleted; the host port was released. No target folders
were created. The coordinator and F25 part 2 were told the finishing slot was free.
