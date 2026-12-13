# F73: moved digest schedules resume on server start

JS-631, 2026-12-12. Implements the startup preference-reconciliation option from the
brief. This report extends [F72's diagnosis](2026-12-12-phase8-digest-release-f72.md#digest-import-diagnosis);
it does not repeat that investigation or qualify a production move.

## Design and safety

The production `moss-server` calls `moss_host_jobs::start`. That function now restores
every account's digest schedule before starting the host worker. It reads account IDs
through the existing identity-directory helper, then reads each saved preference in
that account's ordinary RLS context. No new runtime database privileges are added.
A failed account does not stop the other accounts; failed restoration retries in the
background, with a pause growing from two seconds to one minute, without an app open.

This is the smaller safe option because the app already owns a deterministic schedule
ID per account, preference-to-cron/timezone conversion, and an `ensure_schedule` operation
that preserves the next run when the saved time and zone match. Startup and app-open
reconciliation use that same path. Disabled digests have their canonical schedule removed.
A missing schedule starts at the next future slot; it does not catch up missed source jobs.

Individual imported digest jobs and source schedule identities are **never released**
by this design. Never-started jobs remain history with an explicit preference-rebuild
reason; completed jobs with a proven sent or skipped result and matching completion receipts are suppressed. Known digest work is
carried forward as the account's saved recurring preference, rather than a second
import-owned schedule or a replay of old mail commands. Existing send watermarks are
preserved and the handler excludes notifications at or before them.

For an active, failed, retried or previously started source digest,
the importer records `needs-reconciliation` even though individual digest jobs remain
unmapped. In the same import transaction it stores an owner-scoped
`notifications:digest-import-hold` preference. Schedule reconciliation removes that
account's schedule, and the handler independently refuses sending while the marker
exists. A source completion receipt also records `notifications:digest-import-receipt`; if its saved watermark is missing or unreadable, the same schedule/handler hold applies. An ordinary digest preference save cannot remove either separate marker. This
prevents a future recurring run from mailing the same uncertain content under a new
job ID. The old worker saves its handler result in `pgboss.job.output`: `skipped` proves no send was attempted and adds no barrier, while `sent` requires the saved watermark. A `completed` queue state alone is not proof: the handler also returns `failed` without throwing, so failed, absent or unknown results create a hold even when an older watermark exists. A terminal old attempt is suppressed only if a usable saved watermark lies strictly after its recorded completion time. Never-started duplicate jobs use the latest end time of all unknown matching receipts; every such receipt must have an end time. Active/retrying work and missing end times never gain this exception. Using the terminal time rather than the start time also keeps a partial-batch watermark from falsely proving coverage. Matching receipt results use the same rules; any unknown matching result prevents a safe-receipt inference.

Held accounts remain paused until a later reconciliation feature. This change has no resolution screen, and the existing settings response can still show an enabled preference for a held digest. Import reports retain per-queue reconciliation counts; owner-specific held records and reasons remain in `moss_import.pending_jobs` and the separate preference markers. Operators must inspect those records before accepting a move with held work; a normal preference save is not a resolution. No provider outcome is inferred.

## Fresh host fixture

The named gate is `pnpm test:rust-digest-startup`, run through `scripts/run-gate.sh`
with task-owned build folders. The runner builds the real import-mapping fixture and
runs the digest integration tests in a fresh, disposable Postgres server. All owners,
notifications and source queue rows are synthetic; the mail port records calls instead
of contacting a provider. The production queue scheduler, host startup, RLS contexts
and digest handler are real. No browser, VM, live dev database or production service is used.

The original regression was committed before the runtime fix. On unchanged production
startup it failed with **0 schedules, expected 4**, and Cargo exit 101. The two pre-existing
digest tests completed successfully in that run. The final fixture strengthens that
case by exercising the real importer and holding the uncertain owner.

The final fixture passes with **five canonical schedules** (daily, weekly, the completed owner with a usable watermark, a proven empty skipped run and an old failed run covered by a later watermark), **four held accounts** (active uncertain send, sent receipt without a watermark, failed result with an older watermark and missing result with an older watermark), and **three recorded mail calls**, each containing
only its owner's new notification. A disabled owner has no schedule. It checks:

- The real mapper runs twice: thirteen source jobs become thirteen records, then zero new records;
  the source schedule stays unreleased and no source job is handed to the Rust queue.
- Daily and weekly cadence, saved time zone, repeated startup and app reconciliation:
  exactly one schedule per safe owner and unchanged next-run times.
- The scheduler fires the restored schedules; the worker sends the three new digests,
  completes the already-mailed owner's empty run, and preserves its watermark.
- A failed run followed by a successful run and its later saved watermark resumes exactly one schedule; its already-covered notification is not sent again. A never-started duplicate with mixed old failed/sent receipts follows the same coverage check. The existing older-watermark failure and missing-result accounts remain held.
- The holds survive ordinary preference writes. A deliberately queued attempt for the active, failed-result and unknown-result
  owners fail without a mail call, independently of the schedule barrier.
- The negative `F73_DIGEST_CONTROL=drop-import-hold` gate deletes only the synthetic
  uncertain owner's marker. The safety assertion then **fails as expected**, with
  **one schedule where zero is required**, Cargo exit 101. This is an intentionally
  failed control in its own disposable database, not a failing positive test.

The importer decision test also failed before its fix: `VisibleHistory` instead of
`NeedsReconciliation` for an active digest, Cargo exit 101. It now covers active,
retry, started/retried-created, completed sent/skipped/failed/missing-result, receipt-bearing and never-started states.

## Checks before local-main integration

| Check                                                        | Result                                                                                                                                                                             |
| ------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Named fresh-database startup gate                            | **Pass: 2 tests**, gate exit 0; optional unrelated RLS-removal control excluded.                                                                                                   |
| Deliberately removed import hold                             | **Expected fail**, 1 schedule instead of 0; separate gate exit 101.                                                                                                                |
| Host-jobs crate tests                                        | **Pass: 94 library tests**; ordinary DB tests stay ignored, with the digest pair exercised by the named gate.                                                                      |
| Backup crate tests                                           | **Pass: 65 tests**, 2 existing ignored tests; binary/doc harnesses also pass.                                                                                                      |
| Clippy, both touched crates, all targets                     | **Pass with existing warnings**, exit 0 for both. No diagnostic points to the new digest logic or fixture.                                                                         |
| Strict Clippy (`-D warnings`)                                | **Fail on existing code**: host scheduled-read/voice/start-signature/heartbeat warnings; backup stops at two untouched keystore warnings. These are not reported as strict passes. |
| Rust 1.95.0 rustfmt                                          | **Pass**, all six changed Rust files, with child-module traversal disabled to avoid formatting other lanes.                                                                        |
| `pnpm test:rust-phase8-rehearsal-unit`                       | **Pass: 78 tests.**                                                                                                                                                                |
| TypeScript lint, app-map build, new-report/runner formatting | **Pass.**                                                                                                                                                                          |
| Ledger scope and arithmetic                                  | **Pass**: only the assigned requirement row and recovery subtotal change; 177 = 141 closed + 4 not needed + 32 open after local-main integration. Row 7: 133 = 110 + 4 + 19.       |

Existing ledger/runbook table formatting is preserved to keep every other requirement
row byte-for-byte unchanged. No VM, browser or dev server was started. Each gate removes
its disposable database container. Task-owned Cargo target folders are removed before
handoff. Final-package proof and the other ledger rows remain outside this change.
The strict-Clippy failure above is the historical pre-F74 result; the integration checks below supersede it.

## Not proven

- A fresh installed application or VM crossing through the full export/activation UI.
- Real-provider delivery, provider reconciliation, or a new owner-decision interface.
- Cross-attempt send suppression for every outbound handler; the separate ledger row stays open.
- Final installer, Windows/macOS execution, production data or approval to move production.

## Review correction

The first fresh Claude review found that queue completion alone conflated empty skipped runs with failed sends, and that an older watermark could bypass the latter hold. The corrected importer reads the real stored handler result, permits proven skips, and holds failed or unknown results regardless of older watermarks. The expanded real-database fixture covers both cases and matching receipts. The settings/held-work limitation above addresses the review's visibility concern within this task's backend scope.

The second fresh Claude review found that an old failure can already have been covered by a later successful digest. The final correction uses the saved watermark and a known terminal bound to suppress that old uncertainty without dropping the hold for newer or unbounded attempts. The expanded fixture includes this recovered account and a duplicate with mixed receipts. The coordinator authorized one additional fresh Claude review after the two original rounds; its outcome is recorded with the task and proof artifact.

## Integration with local main after F74

The coordinator requested merging local main `f67e8bc27d3f523b2755e3ed7dfe8021da0fe30a` after F74. The merge keeps main's formatting, Clippy fixes, accepted start-over-risk wording and full-gate finding. F74's digest test prefix is preserved verbatim: both its ordinary test and standalone RLS control use the advisory-locked idempotent queue initializer, and the control still requires the gate marker, removes the row rule, proves second-account leakage and restores the rule. The F73 startup fixture now uses that same initializer.

Both host test runners supply the real backup import fixture through one shared build helper. The focused digest runner includes the existing RLS control when `DIGEST_CONTROL=rls`; the full host gate can therefore also execute F73's newly added fixture rather than failing for a missing fixture executable.

The requested strict host-workspace Clippy check exposed warnings outside F74's root/shell workspace checks: redundant cloned slices/temporary vectors in heartbeat tests, error mapping in voice requests, a scheduled-read match and Boolean assertion. The fixes preserve behavior and assertions. Narrow `too_many_arguments` allowances preserve the existing host-start and watchdog function signatures rather than changing their callers during this merge. Both touched crates are checked with `--all-targets -- -D warnings` after integration. Fresh verify-gate results, including `DIGEST_CONTROL=rls`, are retained in the proof artifact; these do not qualify the final installer or every platform.

Main's separate accepted-risk closure remains intact. Adding only the digest closure gives **177 tracked, 141 closed, 4 not needed, 32 open**, and **row 7: 133 tracked, 110 closed, 4 not needed, 19 open**. The table-row audit against merged main changes only automatic digest continuity and the recovery subtotal. A fresh Claude review of this merge is recorded separately from the three earlier rounds.
