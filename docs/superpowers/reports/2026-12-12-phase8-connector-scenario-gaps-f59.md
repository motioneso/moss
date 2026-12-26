# F59: connector scenario gaps on the moved installation

JS-616, 2026-12-12. **G01–G09, G13 and G14 are Proven in the scopes below.**
F57 now totals **59 Proven, 2 Accepted incomplete, 10 Gap = 71**. Its scenario
ledger row remains open and runbook row 7 remains Partly. The other ten gaps,
accepted incompletes and no-rollback ruling retain their existing dispositions.

## Execution and control scope

Copied both F14 synthetic guest disks and the guest key into this task's private
scratch, with reflink/sparse copying and completed disk checks before boot. Only
the server copy booted, with its configured management MAC, synchronized clock,
preloaded images and `PHASE7_DOCKER_OFFLINE=1`. External TCP/DNS probes failed at
boot and again after the last proof. The 12 GiB reserve guard never interrupted
the run. Production, the original guests and the live development database were
not used. The copied guest, peer processes and service have been stopped; copied
disks/key and task target folders removed, and the claimed host port released.

G01–G05, G07 and G14 ran the retained F14 moved **release** installation.
G06, G08, G09 and G13 then used F31's retained **same-source debug server**, on
that same moved database, to permit its sealed mail/bank fixtures. Verified the
debug binary SHA against F31's retained binary record; its source and the F14
package's source are both `f118be523be5ce38449b75a6f1b476f8dfdba25c`. The F14 package
matches F13's package digest
`b356f2b2e33ad64ab76bdd4c640b519206f1de5a72a24fb69676553bbd2f907b`.
These are cumulative fixture scopes, **not qualification of the final release
installer**. No Rust rebuild or product behavior change was made.

Extended the existing [moved-job control helper](../../../rust-spike/cutover/rehearsal/moved_job_controls.py)
with `effect_controls`: run the same completed-job/result judge, change one real
saved result, require failure, restore it, require the baseline again, then try
the next control. It stops on an unproven control and restores attempted mutations
even when a read raises. Five added unit tests cover independent mutations,
missing evidence, ineffective mutation, failed restoration, read errors and
invalid control names. No completed job result or HTTP response is fabricated.
Direct-delete equivalence uses the existing no-job judge; the foreign apply
worker's expected failure remains a failure, never a claimed completed run.

Private adapters extend F27/F31/F32/F54's `job_rows_standins`, `job_rows`,
`guest_setup_writes`, `chat_row` and moved-instance fixture helpers. Their current
`Gxx-result.json` files retain run IDs, actual saved reads, receipt metadata,
queries and each pass/fail/restored result. Adapters and raw evidence stay in the
JS-616 scratch folder; a sanitized command-output recipe is the task's proof.
These are **saved-result checker controls**, not removal of installed security
or provider-write guards. Triggers are explicit API calls or releases of real
installed jobs; natural timer cadence is not claimed.

## G01 — direct calendar delete

**Proven.** Used real owner chat turns invoking `calendar_deleteEvent` after
planting/syncing a visible provider event. The provider received exactly one
DELETE/204; the event disappeared from both provider and saved calendar. A second
real chat turn targeting an unseen second-owner saved event made no provider
request, and all of that owner's saved event rows stayed identical. The calendar
API exposed neither deleted nor foreign event. Existing
`job_calendar_cache_evict` reported **0 jobs, 0 schedules**, as required by the
accepted direct-call equivalence; this is not another queued-handler pass.

Three independent controls each changed pass to fail and restored pass: put the
visible cached event back; remove the unseen event; plant a genuine delayed
pending eviction job. The latter tests unused-queue sensitivity without inventing
a completed run. Retained visible/unseen chat thread and event IDs identify the
real calls in `G01-result.json`.

## G02 — apply with writeback off and a foreign batch

**Proven.** Reused F32's reserved-input setup on a new owner/day. With planning on
and writeback off, real run `8d5eb5a0-0f29-468c-862a-a2d5823afd51`
completed; the operation API read back a failed item with `access-denied`.
Provider write receipts were **0** and the full provider event list was unchanged.
The existing successful-provider-write side remains supported by F32/F54.
Independent controls changed the saved outcome to pending, then the denial
reason to a wrong value; each failed the same judge and restored pass.

Created a real second-owner plan/block/operation, enabled writeback, and released
that foreign batch to the first owner's installed worker. Run
`51e60d5d-ef4e-4560-9c9b-039457568e8d` **failed (handler)**; the owner API returned
**404**, no operation items appeared, provider writes were **0**, and provider
events were unchanged. A separate control planted an applied item under the
actual foreign operation: the combined denial/no-item/no-write judge failed;
removal restored pass. That control uses the completed denial run plus the
separately asserted failed foreign run; it does not relabel the latter completed.
It controls the saved no-item result, not an installed authorization guard.

## G03 — monitor under each owner, with unchanged events

**Proven.** Owner run `d51b40b9-a14e-4139-8876-0c91cd8bfea9` saved timestamped
`ok` health; revoked second-owner run `4a4fecb5-89ea-42c8-80f7-f14a8a93b1a3`
saved timestamped `gap` health under that owner's ID. Both completed with
`planned=0`, `created=0`. Full saved event rows, including IDs, owner/account
fields and timestamps, matched before/after for **6 owner and 5 second-owner
rows**, alongside the authenticated calendar readbacks.

Four independent failing/restored controls: delete owner health; delete the
revoked owner's gap; change one owner event; change one revoked-owner event.
Model-created calendar changes are not required by the existing owner ruling.

## G04 — email monitor predicate resolved

**Proven for saved monitor health, not a message-seen flag.** The legacy
[`runEmailMonitor`](../../../packages/connectors/src/monitor-jobs.ts#L314)
reads saved email context, handles an account gap, projects actions and calls
[`persistMonitorStatus`](../../../packages/connectors/src/monitor-jobs.ts#L87),
which saves `connector.<account>.monitor_status` with status and `lastRunAt`.
Neither operation writes a message-seen marker. Its separate
[`projectEmailActions`](../../../packages/connectors/src/monitor-jobs.ts#L150)
path can create Tasks for actionable mail; this proof does not claim that path.
The scenario's disputed seen-versus-health predicate requires a saved health
outcome. The disposition now says so explicitly instead of inferring a seen flag
from a timestamp. The Rust [email branch](../../../modules/connectors/src/monitors.rs#L74)
also reads cached context and saves health.

Moved release run `8363129a-165e-4201-9441-cc2dda3c0ef1` completed and saved
`status=degraded`, `planned=0`, `created=0`,
`lastRunAt=2026-12-12T23:05:32.337Z` for its cached account. Deleting that exact
saved health record failed the judge; restoring it passed. Action projection,
message flag changes and model writes are outside this narrow scenario proof.

## G05 — Google email refresh predicate resolved

**Proven for refreshed mail, not unconditional token replacement.** Legacy
[`runGoogleEmailRefresh`](../../../packages/connectors/src/email-refresh-jobs.ts#L254)
starts `email-current-day`, runs chunks and returns upsert/error counts; its
[worker](../../../packages/connectors/src/email-refresh-jobs.ts#L204) records the
per-account refresh outcome. It delegates token acquisition to
[`getFreshAccessToken`](../../../packages/connectors/src/google-connection.ts#L113),
which returns the existing token when it has more than 60 seconds remaining and
refresh is not forced. Replacing the token is therefore not the invariant of this
scenario. The disposition now requires a successful refresh, positive count and
new saved message. No secret or token value was inspected or retained. The explicit owner-request path was exercised; the sweep-dispatched path was not exercised here.

Real refresh `78a7beb8-174f-47e7-a3a6-e201d7b11892`, run
`f5f37e64-a517-4e63-9d71-ae471a592e8c`, completed with request/account status
`succeeded`, `emailUpserted=1`, and the new unique subject visible through Email.
Three independent controls changed status to failed, count to zero, or removed
the imported message. Every control failed and restoration passed.

## G06 — successful IMAP refresh status

**Proven in same-source debug scope.** The single combined request recorded under
G13 completed IMAP run `e497b86d-b997-4f13-a1d0-199f85332a29` with account status
`succeeded`, `emailUpserted=1` and its new unique subject in the Email API. The
fixture retained TLS traffic receipts. Independently changing that account's
status, zeroing its upsert count and deleting its message each failed the
combined result judge and restored pass. This supplies the explicit successful
status and status-result control absent from F31; it is not a separate trigger
from G13 and does not qualify release-only mail endpoint discovery.

## G07 — one sync saves calendar and mail

**Proven.** One manual Google sync, completed root run
`bdb7ba86-023a-4ef5-b52c-0e2ef4c08332`, saved a newly planted calendar marker and
mail marker under the account. Both authenticated module APIs and the saved rows
contained the markers; the account finished `success` and provider receipts were
retained. Removing only the calendar half failed; restoring it passed. Removing
only the mail half then failed; restoring it passed. One stream cannot satisfy
the paired predicate.

## G08 — every sweep branch and account boundary

**Proven in same-source debug scope.** Reused the full existing
`job_google_sweep` scenario, releasing actual installed per-account sweep jobs:

| Branch                                     | Completed sweep run                    | Retained result                                                                                      |
| ------------------------------------------ | -------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Healthy skip                               | `0aca210e-f034-4be0-9629-9f50f6d0ec51` | Active/success; zero new account sync jobs                                                           |
| Prior auth-error skip                      | `d459d91c-773d-438a-833d-295c0f9a34a3` | Failed/auth-error; zero new account sync jobs                                                        |
| Recover failed owner; refuse revoked owner | `2967cd2e-70b0-497a-9233-7941b9e23f0a` | Owner success/new event; revoked owner failed/auth-error, saved events preserved and no gained event |

Retained the exact recovered-account calendar dispatch
`b3d8fab6-46b8-4d99-9449-326ab7ab7301` with its actor/account, phase `calendar`,
cursor `0` and completed state. The original scenario compares pre-existing
saved event titles on both sides of recovery/revocation. The extended final
checker additionally retains and compares full saved row arrays (**8 owner,
7 revoked-owner rows**) between independent controls, and each authenticated
account reader cannot see the other owner's account or the recovered event.

Healthy and prior-auth-error branches each have two controls: wrong saved state,
and an unexpected real delayed pending sync job. Final eight controls separately
break recovered status, revoked failed status, revoked auth-error, recovered
event, exact dispatch, owner event preservation, revoked event preservation and
revoked no-gain. All twelve saved-result controls fail and restore pass. A
thirteenth control redirects the two account reads to the opposite already
signed-in real clients: actual wrong-account reads fail the same judge; restoring
the clients passes. This is reader/checker sensitivity, not proof with RLS or
installed ownership guards removed. No natural half-hour wait is claimed.

## G09 — bank connection state and linked accounts

**Proven in same-source debug scope.** Reused F31's actual connect/start, stand-in
completion and installed poll release. Completed run
`fec4680d-430f-4ab1-9678-15b24a0da8de` left item `item-0` **connected**, linked
accounts **`acc-0-1`, `acc-0-2`**, and the saved transaction marker in Finance.
Retained the authenticated account response and bank request metadata. The
receipt window includes link-token setup; that setup is not attributed to the
poll. Poll requests and saved effects, not the setup count, support this result.

Three controls failed and restored pass: change the link to error; temporarily
detach its linked accounts without deleting transaction dependencies; change the
transaction marker. This adds the explicit connected/link-account predicates
missing from F31's narrower transaction result.

## G13 — one refresh request covers both providers

**Proven in same-source debug scope.** One request
`b783acf9-4da8-4105-a932-bc8303af907b` finished **succeeded**, with both account
statuses **succeeded**. IMAP run `e497b86d-b997-4f13-a1d0-199f85332a29` upserted
**1**; Google run `62b5b970-f792-43da-93c6-a167939a4082` upserted **53**. Each
provider had a freshly planted unique subject visible through Email. The Google
count includes revisited saved mail; it does not mean 53 newly created messages.
Both workers completed and both provider receipt streams were retained.

Six controls independently break each provider's status, positive count and saved
message. Each makes the same combined judge fail and then pass after restoration.
The IMAP execution is shared with G06; this is not two runtime trigger passes.

## G14 — moved continuation and a missing middle page

**Proven.** One manual Google sync imported **25 distinct new subjects with 25
saved IDs**. Retained all IDs/external IDs/subjects plus **11 completed chunk IDs**
and their phases/cursors, including a normal calendar retry and mail chunk
cursors `0`, `10`, `20` (also current-day chunks through `50`, because earlier
fixtures left existing mail). This is not a claim of exactly three total jobs.

Deleting only the ten messages in the middle page made the same all-25 saved-row
and Email-readback judge fail; restoration passed. `G14-result.json` retains the
full chunk and saved-ID lists. This manual trigger proves continuation results,
not a naturally elapsed schedule or a correct historical checkpoint. F16's
accepted earlier scheduled progression retains its original scope.

## Ledger, checks and remaining limits

Only F57's assigned eleven scenario rows/gap entries and current totals change.
F43's scenario row remains open; its aggregate counts are unchanged:
**176 tracked, 112 closed, 4 not needed, 60 open** overall, and **133 tracked,
101 closed, 4 not needed, 28 open** in row 7. Runbook row 7 changes only to carry
the updated scenario evidence. Runtime-kind coverage remains **65/68**.

- `pnpm test:rust-phase8-rehearsal-unit`: **76 passed**, exit 0, including five new helper tests.
- Disposition/source consistency and its existing failing controls pass.
- Evidence audit checks all eleven results, each failing/restored control, 71 unique scenario rows, the new 59/2/10 totals, unchanged other gaps and ledger counts, and the scoped row edits.
- Scoped report/JSON formatting and `git diff --check` pass. No JavaScript/TypeScript or Rust file changed, so no lint or Rust test was needed.
- One proof recipe retains sanitized real command output; raw private fixtures/results are outside commits. Guest, peer, port and copied-disk cleanup is recorded separately.

**Not proven:** G10–G12 and G15–G21; a final release installer; real Google,
IMAP or bank service behavior; actionable email-to-Tasks projection; natural
cadence/history checkpoint; installed security guard-removal or provider-write
fault injection; other operating systems; production readiness. No new parity
bug was established and no product behavior was changed. The move stays forward;
person-memory and commitments-extraction remain accepted incomplete.
