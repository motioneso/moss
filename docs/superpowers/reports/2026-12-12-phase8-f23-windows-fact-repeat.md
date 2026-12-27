# Phase 8 F23: repeatable Windows fact proof (JS-579)

The failed F19 repeat was a driver collision with the existing owner-wide candidate
deduplication, not a Windows product regression. The Linux release reproduced the
same first-pass/second-fail result before the driver fix. The Windows rerun was
not completed, so this is a partial result and the Windows row is not closed.

## Cause and fix

Each old invocation made a new conversation, but planted the same preference and
received the same model candidate: `self / prefers / oat milk in coffee`. Candidate
signatures do not contain the conversation or episode. After the first promotion,
`extract_facts_inner` returns the already promoted candidate on conflict and skips
it; the new conversation gets an episode, but no fact-source association. The old
TypeScript handler and candidate repository follow the same contract. The fact was
still saved against the first conversation; the repeat's query correctly found none
against the second. No extraction, dedupe, source-link or read behavior was changed.

The checker now plants a distinct synthetic preference for each invocation. The
model fixture carries that exact marker from the current USER statement into the
candidate, rather than taking a marker from ACTIVE MEMORY. The result still must be
one exact active fact joined to that invocation's conversation, visible to its
owner and absent from the second-account read. No saved fact or candidate is deleted
to make the check pass. Unmarked model-fixture prompts keep their original answer.

## Evidence

- Existing Linux release `f118be523be5ce38449b75a6f1b476f8dfdba25c`, copied into
  scratch with its own fresh instance/database: unchanged F19 fixture **pass, fail**.
  Two model calls; one promoted candidate; source counts **1, 0** across the two
  conversation episodes (`host-before`).
- Same Linux build and owner after the driver fix: two positives **pass, pass**;
  `facts-unguarded` **fail** with the saved owner fact exposed; recovery **pass**;
  stopped-model **fail** with no new source-linked fact; recovery **pass**
  (`host-controls`). The older facts remain present throughout.
- Windows setup used a copied F19 command agent and the same installer from GitHub
  packaging run **48843873612**, SHA-256
  `8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127`.
  The agent worked after the task-approved folder exclusion and clock resync, but
  Windows Security recorded behavior detections terminating Python setup and the
  installer's temporary child. Setup returned without an installation or instance
  address file. Moving test tools into the approved folder did not fix setup;
  direct native installer invocation did not either. No broader protection change
  was made. No F23 Windows row result was obtained (`windows-final-setup-diagnostic`).
- Host regression tests were observed failing before the fix: the second positive
  failed, and the supposed unguarded control had no fact to expose. Both pass after
  the fix. A missing-result regression still fails the row despite an earlier fact.
- `python3 -m unittest discover -s rust-spike/cutover/parity`: **299 passed**.
- `python3 -m unittest discover -s rust-spike/cutover/fixtures`: **11 passed**.

## Windows numbers

Unchanged: **88 pass / 1 fail / 29 incomplete of 118**, or **90 / 1 / 29 of 120**
including inherited Windows diagnostics. The driver cause is explained and fixed,
but the historical failed Windows row remains unqualified until its rerun proves
the repeated positives, targeted control and recovery. Accepted incomplete rows
are never counted as passes. Evidence is cumulative across builds, not a fresh
full-suite qualification on one product commit.

## The 29 incomplete F19 rows: list only

These are F19's remaining rows, not new runs or promoted results.

Agent can prove with release adapters and controls (12):

- `module:connectors:write`
- `job:connectors:email-monitor`
- `job:connectors:email-refresh-imap`
- `job:connectors:email-refresh-sweep`
- `job:connectors:imap-sync`
- `job:news:news-refresh`
- `job:news:news-revalidate`
- `job:host:connectors.email-refresh-dispatch`
- `job:host:notifications.digest.compose`
- `job:host:proactive-scan-source`
- `job:host:system.upgrade-check`
- `job:host:system.upgrade-notify`

Agent can prove once a debug MSVC package and Windows adapters exist (15). Standing
rulings allow this debug evidence; these are build/fixture gaps, not new waiver requests:

- `job:calendar:calendar-day-plan-apply`
- `job:connectors:calendar-monitor`
- `job:connectors:email-refresh-google`
- `job:connectors:google-sync`
- `job:connectors:google-sync-sweep`
- `job:connectors:outlook-calendar`
- `job:finance:finance.connect-poll`
- `job:finance:finance.sync-run`
- `job:meetings:meetings.recording-notice`
- `job:host:chat.deliver-reminder`
- `job:host:chat.heartbeat-notify`
- `job:host:connectors.email-refresh-account`
- `job:host:connectors.google-sync-continuation`
- `job:host:notifications.push.deliver`
- `job:host:notifications.push.summary`

Already accepted incomplete (2); no fresh Ben ruling is needed to leave these
incomplete. Making either a pass needs Ben-approved feature scope first:

- `job:commitments:commitments-extraction` — real candidate extraction from Notes/Chat.
- `job:people:sync-person-memory` — a shipped source provider that produces person data.

## Not done / not proven

- Rerun `job:host:chat.extract-facts` on Windows with the fixed driver, including
  repeated positives, an unguarded read that exposes the saved owner fact, and
  recovery. Windows setup was blocked before the row ran; the task is delivered
  partially under the brief's one-session rule.

- The other 29 Windows rows, a fresh full Windows run on one build, physical devices,
  or installer-owned lock timing. None of these was exercised in F23.
- Any new product source-link behavior for a duplicate candidate; legacy behavior
  is preserved. This task fixes proof repeatability.

## Cleanup

The disposable VM was shut down and its task-owned disks removed. The scratch
Linux service and database, guest command server and input bridge were stopped,
and claimed host ports released. No Rust compilation or target folder was needed.
