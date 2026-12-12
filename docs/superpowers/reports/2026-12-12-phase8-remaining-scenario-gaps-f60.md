# F60: remaining scenario gaps on the moved installation

JS-617, 2026-12-12. **Interim evidence record: G10, G11, G12, G15, G16, G17 and G20 are Proven in the scopes below. G18, G19 and G21 remain Gap until qualified.** The F43 scenario row stays open; runbook row 7 stays Partly. No production move is authorized.

## Execution and control scope

Copied both F14 synthetic guest disks and its guest key into this task's private scratch using reflink/sparse copies. Both disk checks finished before boot. Only the server copy booted, retaining its configured management MAC, synchronized clock, preloaded images and `PHASE7_DOCKER_OFFLINE=1`. A task-owned memory guard protects the 12 GiB reserve. Production, original guests and the live development database are outside this run.

These results use the retained F14 moved **release** installation and synthetic local peers. The F14 package digest is `b356f2b2e33ad64ab76bdd4c640b519206f1de5a72a24fb69676553bbd2f907b`, source `f118be523be5ce38449b75a6f1b476f8dfdba25c` (F59's retained provenance). This is cumulative scenario evidence, not qualification of a final installer or the current branch's product binary. No Rust build or product behavior change is part of this follow-up.

Reused F59's [`effect_controls`](../../../rust-spike/cutover/rehearsal/moved_job_controls.py#L41), extending the F25/F27/F29/F55 moved adapters and existing `job_rows`, `job_rows_fixtures`, `job_rows_model` and `job_rows_standins` fixtures. Each control first accepts a real completed job and its result, changes one required result, requires the same judge to fail, restores it and requires pass. SQL mutations operate on the disposable moved database. Export controls change the real downloaded artifact in the owner vault; mail controls change the peer's retained decoded message. These are saved-result checker controls, not installed authorization guard removals.

Private `Gxx-result.json` records retain actual run IDs, saved readbacks, predicates, receipt windows and each pass/fail/restored outcome. Private adapters and raw evidence stay outside commits; the final proof recipe will contain sanitized current command output. Triggers are explicit API calls or released jobs. G11 separately exercises a real persisted schedule made due after restart; this does not claim naturally elapsed cadence.

## G10 — heartbeat check-in and notification

**Proven.** One real due-task beat saved exactly one owner check-in and exactly one `chat.heartbeat-notify` job matching both its occurrence ID and message ID. Independent controls remove the check-in and the matching notification job; each changes pass to fail and restores pass. Fresh model-completion receipts identify the beat's observation window. [F55](2026-12-12-phase8-heartbeat-branches-f55.md#fresh-installed-linux-proof) retains source, mute, settled-topic and allowance branch proof. This result is queue publication, not physical push delivery.

## G11 — two-owner sweeps and restart persistence

**Proven.** Two manually released sweeps completed and queued exactly one new beat for each of two due owners. Removing either owner's new beat independently failed the combined judge and restored pass. Beat model results are outside this dispatch predicate.

Deleted the sweep schedule, stopped and restarted the actual installed service, and made no new sign-in call. Startup restored exactly one owner sweep schedule. Making that persisted schedule due produced a new completed sweep. Independent controls remove the restored schedule and that scheduled run; each failed/restored the combined restart judge. This extends the behavior specified by [`job_chat_heartbeat_sweep` and `_sweep_after_restart`](../../../rust-spike/cutover/parity/job_rows_fixtures.py#L576), rather than treating the disposition's shorter wording as sufficient.

## G12 — initial unreachable-model report

**Proven.** Pointed this owner's configured provider at a closed loopback port before creating a new scheduled-read occurrence. Its first attempt completed and saved the reserved assistant message beginning “I read the task, but couldn't produce a reliable report.”, followed by the installed recovery guidance. The predicate uses the existing checker's failure-text prefix, not a truncated exact-body equality. Removing that exact reserved message failed the same completed-run judge; restoring it passed.

The provider address was restored after the attempt. Existing [F52](2026-12-12-phase8-recovery-f52.md#scheduled-read-bounded-installed-recovery-proof) and [F53](2026-12-12-phase8-recovery-f53.md#branches-and-independent-failing-controls) retain replay, second-account and recovery proof; this adds the initially unreachable-model case without repeating those branches.

## G15 — downloaded task and note

**Proven.** Planted a distinct task through Tasks and a distinct Markdown note in the configured owner private vault inside the moved instance. The real export API built a downloadable JSON archive containing the task marker and the note marker decoded from its base64 file content. Retained the download, its export/run IDs and SHA-256. Independently removed each required marker from the actual archive file, downloaded it again through the real route and required failure; restoring the original file restored pass each time. An external linked notes directory is not claimed to be exported.

The existing [`job_export_build`](../../../rust-spike/cutover/parity/job_rows.py#L426) plants a task and focus judgment. F60 deliberately supplies the task-and-note result requested by F57 rather than claiming its older two-row check already covered a note.

## G16 — classifier ready and tool setup notes

**Proven.** Enabling the classifier on a new synthetic connection ran sorting and preparation. The connection detail API read the tool's `classifierState` as `ready`; its saved preparation contained “Turn one light on.”. Both the derived API standing and saved note are required on every read. Switching the classifier off independently failed readiness; clearing the preparation independently failed the setup-note predicate. Each restoration passed. The real sort/preparation run IDs, stored maps, detail and local model receipts are retained.

## G17 — tool-risk predicate resolved

**Proven for connected-tool risk, not message labels.** Legacy [`runClassifierSortJob`](../../../packages/integrations/src/classifier-sort-jobs.ts#L125) reads a connection's discovered tools, calls `runSortingCall` on those tools, and saves the stamped results with `saveClassifierToolSorts` (lines 207–220). [`classifier-sorting.ts`](../../../packages/integrations/src/classifier-sorting.ts#L30) explicitly defines sorting connected tools into groups mapped to risk and readable names. This worker does not read email messages or assign message labels. The correct predicate is a saved current sort for the planted tool with its expected risk.

The moved sort completed, saved `turn_on` with risk `write`, and returned its current sort through the connection detail API. Clearing that connection's saved sort entry failed the same run/result judge; restoring the map passed. G16/G17 share one connection and its sort/preparation chain; this is not two independent sort executions.

## G18 — both notifications in one owner mail

**Gap, execution pending in this interim record.** Requires one decoded peer-received owner mail containing both newly planted notification markers, with independent content-removal checks. F29's completed/interrupted recovery proof remains credited separately; it is not repeated or promoted to a two-item content pass.

## G19 — no-reading and second-account notice boundaries

**Gap, controls pending in this interim record.** Fresh no-reading summaries returned 422 `meeting_output_rejected_schema_invalid` and queued no recording notice; readable recordings produced an owner side/reason notice. The first control adapters attempted invalid copied queue metadata and an identity-changing chat mutation; those SQL refusals are fixture errors, never passing controls. The final run must independently control no-reading jobs/notices, owner notice, second-account notice visibility and owner-run invisibility.

## G20 — both items replaced by re-embedding

**Proven.** Seeded two separate Backtrack items through the real index worker, then marked both vectors as old-model zero vectors. Started re-embedding through Memory and waited for its chain status `done`, total at least two. Both saved item IDs then held non-null, non-zero vectors under `proof-embedding`. Retained both before/after vectors, the index run, re-embed run and fresh embedding receipts.

Four independent controls: remove the first vector; restore its stale vector/model; remove the second vector; restore its stale vector/model. Each failed the same two-item/completed-chain judge, then passed after restoring the newly generated vector/model. No single-item result is promoted to the two-item predicate.

## G21 — missing-provider person indexing

**Gap: legacy no-op verified; search-row predicate has no accepted disposition.** The old [`registerPersonIndexWorker`](../../../packages/people/src/workers.ts#L35) looks up a provider for `source` and immediately returns when none exists, before `collectPersonSignals`, `matchResult`, person/context writes or indexing-state writes. The actual legacy [`people` worker registration](../../../packages/module-registry/src/index.ts#L3281) passes `providers: []`. It therefore never creates an indexed person through this worker without a provider. Rust's [`index`](../../../modules/people/src/jobs.rs#L200) has the same missing-provider early return.

This answers the brief's legacy-code question, but does not invent a search row, a removal control or an owner acceptance. The existing person-memory acceptance does not cover indexing. **What closes G21:** explicitly accept the missing-provider no-op as this scenario's disposition, or commission a shipped `collectPersonSignals` provider and then retain its moved-install saved person search row with a failing removal control. No production provider or fake successful search result was added here.

## Ledger, checks and remaining limits

Interim: seven assigned gaps have result/control proof; G18, G19 and G21 remain open. Final counts and F57/F43 references will be updated from the retained results before readiness. The scenario row and runbook row 7 cannot close while G21 remains Gap. The no-rollback ruling, accepted person-memory/commitments-extraction incompletes and monitor model-write exemption remain unchanged.

- `pnpm test:rust-phase8-rehearsal-unit`: **76 passed**, exit 0.
- No Rust or JavaScript/TypeScript file changed; no new Rust tests or JavaScript lint is applicable.
- Final scoped document, source-link/count audit, formatting, cleanup and review are pending in this interim record.

**Not proven:** G18/G19 pending controls and G21; one final installer; natural timer cadence; real provider/mailbox/device behavior; installed guard removal; other operating systems; production readiness. No parity bug was established and no product behavior changed.
