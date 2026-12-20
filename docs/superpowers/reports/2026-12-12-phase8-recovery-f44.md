# F44: bounded recovery proofs and remaining move gaps

JS-601, 2026-12-12. **Partial delivery: all five assigned ledger items remain open.**
Eight new host tests narrow two gaps; none satisfies a whole ledger row's installed-instance
or exhaustive coverage requirement. Row 7 stays **Partly**, with **133 tracked, 91 closed,
42 open**. Across the ledger: **176 tracked, 102 closed, 74 open**. The runtime job
subtotal remains **65 of 68**, with three incomplete. This is not approval to move production.

## Dispositions

| Assigned item                                                     | F44 result and one-line reason it remains open                                                                                                     |
| ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Owner completes held work after recovery                          | Open: the current recovery interface holds jobs but provides no held-job completion command or screen; no real owner resolution was exercised.     |
| Every outbound handler through reconciliation                     | Open: no fresh moved-instance handler receipt pairs were collected beyond F29's digest proof.                                                      |
| Every reconciliation fault and reboot behavior                    | Open: six host tests cover selected early refusals; Docker/database faults, crash boundaries and reboot still need disposable-instance controls.   |
| Scheduled-read recovery, every lease/retry and cross-account case | Open: existing database test cases were inventoried, but their causal recovery and isolation mutations were not executed in F44.                   |
| Wellness reminder long-outage recovery                            | Open: native tests advance a fake host clock by two weeks; the installed scheduler and saved database recovery after an outage were not exercised. |

No runtime behavior changed and no real product bug was found by these new tests. Changes
are tests, this report and the five assigned ledger rows/count annotation plus runbook row 7.
The app map therefore requires no change. Windows, Mac and attachment rows are untouched.

## Cheapest check: held-work resolution

`rust-spike/backup/src/reconcile.rs::accept` sets uncertain old jobs to `created` with
`start_after` in year 2999 and retention through year 3000. That prevents automatic release;
it does not complete the owner's work. The exporter's command dispatch exposes prepare and
accept but no held-job resolution operation. `rust-spike/backup/DOCKER-EXPORT.md`,
**Rollback reconciliation (part 4b)**, explicitly says the IDs are in the private state file
and no screen lists them yet.

F29's direct SQL release is a deliberate unheld-work control, not an owner completion path.
Closing this row still needs an actual supported resolution workflow, its saved result and
a control that withholds or breaks that result. F44 neither invents a workflow nor counts
another SQL update as that proof.

## New host reconciliation proofs

Six tests in `rust-spike/backup/src/reconcile_tests.rs` execute the current Rust code with
synthetic records and temporary folders. No Docker daemon, database or service is started.

| Case                                            | Good-code assertion                                                       | Deliberate fault observed failing                     |
| ----------------------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------- |
| Missing retired marker                          | `reconcile_not_frozen`                                                    | Return success before checking the marker.            |
| Wrong marker kind, false or absent writes flag  | `reconcile_not_frozen`, even with a valid branch record                   | Bypass marker validation.                             |
| Frozen marker without branch                    | `reconcile_no_branch`                                                     | Substitute an empty branch when the record is absent. |
| Bind, tmpfs or unknown mount                    | `reconcile_bind_mount`; a named volume remains accepted                   | Bypass the mount-kind refusal.                        |
| Wrong number of non-database containers         | `reconcile_shape`; the supported three-container receipt remains accepted | Bypass the container-count refusal.                   |
| Public prepare and accept on an unfrozen folder | Both return `reconcile_not_frozen` before recovery work                   | Remove accept's frozen-instance check.                |

Each test failed with its own fault and passed after restoring the source. These are local
refusal proofs, not proof of real Docker copy safety, accepted-plan integrity, service
fencing or recovery effects. Mutation builds were serialized and source restored after each.

## Reconciliation fault inventory

The current `reconcile.rs` directly names these twelve refusal codes. This is a code audit,
not twelve new execution passes. Prior F20/F29 observations retain only their reported scope.

| Fault                        | F44 or retained evidence                           | Still required                                                                         |
| ---------------------------- | -------------------------------------------------- | -------------------------------------------------------------------------------------- |
| `reconcile_not_frozen`       | New host marker cases and public entrypoint test.  | Installed command refusal and stopped-writer observation.                              |
| `reconcile_no_branch`        | New host missing-branch case.                      | Installed command refusal and stopped-writer observation.                              |
| `reconcile_bind_mount`       | New host unsupported-mount cases.                  | Disposable Docker receipt with an actual bind mount; no clone created.                 |
| `reconcile_shape`            | New host wrong-count cases.                        | Disposable unsupported Docker topology; no clone created.                              |
| `reconcile_no_digest`        | Enumerated only.                                   | Missing original digest refuses before copying.                                        |
| `reconcile_already_accepted` | Enumerated only.                                   | Prepare refuses both marked and recovered state without discarding accepted resources. |
| `reconcile_data_changed`     | Enumerated only in F44.                            | Changed source row/file refuses; original database stops again.                        |
| `reconcile_copy_differs`     | Enumerated only.                                   | Separate wrong copied-row and wrong copied-vault controls.                             |
| `accept_not_prepared`        | Enumerated only.                                   | Missing or unreadable state refuses before writers start.                              |
| `accept_wrong_stage`         | Enumerated only.                                   | Copying/recovered/unknown stages refuse.                                               |
| `accept_digest_mismatch`     | F20/F29 wrong-digest refusal, not a fresh F44 run. | Modified plan/report/stored digest cases, each with stopped-writer checks.             |
| `accept_mark_failed`         | Enumerated only.                                   | Suppress each completion/hold/pause mark; read-back must refuse.                       |

There are additional propagated failures without a dedicated refusal code: malformed private
records; service-registration and instance-lock refusal in `stop_and_lock`; source fence
failure; Docker inspect/start/stop/volume copy/network/container creation; database readiness,
query and Rust-fact failures; private environment/state-file persistence; mark transaction
failure; restart-policy changes; and partial app/worker start. They are not covered merely
because a named-code inventory exists.

The reboot/crash matrix still needs actual interruption during copying, after mark commit
before the marked-state write, after marked-state write, between writer starts and before
recovered-state persistence. Check restart policies, persisted marks, retry behavior,
source data digest and the single-writer rule after each. A process restart or source-code
inspection is not a VM reboot proof. F44 did not run either.

## Scheduled-read proof plan retained open

`rust-spike/host-jobs/tests/scheduled_read.rs` already defines database cases for expired
lease recovery, live-lease waiting and stale wake generations, exhausted recovery, transient
read retry, lost follow-up redispatch, wrong-account admission/recovery/bookkeeping, stale
and expired renewal tokens, and a late first attempt after the recovery attempt finishes.
Finding those tests is not evidence they ran in F44.

The next disposable database run must show no report before recovery, the recovery job's
identity and attempt count, then exactly one saved terminal report after the recovery runs.
Separate cuts must expose early dispatch under a live lease, stale wake redispatch,
wrong-account admission, stale-token renewal and late-attempt posting. Deadline/destination,
repeating-change/failure and terminal-exhaustion cases also remain in the matrix. Native
source/model ports still do not prove real provider behavior or installed UI rendering.

## New Wellness long-outage proofs

Two new tests in `modules/wellness/tests/reminders.rs` create an opted-in daily medication
through its native route at 17:59 on November 11 and make no calls until November 25 at
18:05. This exceeds the schedule helper's four-date lookahead.

The first observes one owner notification whose event key identifies the original November
11 pending slot, the matching `lastSentFor`, and a pending November 26 slot. A repeated fire
at the recovery instant creates no second notice; the November 26 fire creates the next one.
The current behavior handles the saved pending slot and advances to the next future slot;
it does not replay every dose missed during the outage. Whether that is the desired user
policy is not decided by this host proof.

The second observes no notification for the fake foreign actor, a failed owner notification
leaving the watermark absent, then one notification after retry and no duplicate on repeat.
Fake owner filtering and fake notification storage are not PostgreSQL RLS or transaction
rollback proof.

For the first test, discarding the saved pending slot on every reconcile fails the expected
old-slot notice. For the second, swallowing the notification error fails the retryability
assertion. Restoring each protection passes its test. A full moved or disposable installed
instance, actual maintenance/delayed jobs and persisted notifications still need the same
outage and wrong-result controls before closing the Wellness ledger row.

## Checks and Not done

- Rehearsal unit tests: 65 passed.
- Required parity command: 108 core tests and 20 Mac-runner host tests passed; no Mac guest was run.
- All parity unit files: 298 passed.
- New reconciliation tests: six passed; six deliberate faults failed, then restored tests passed.
- Wellness reminder suite: 12 passed; two deliberate faults failed, then restored tests passed.
- Scoped Rust formatting, new-report/ledger formatting, changed-file sizes, ledger counts/links and diff checks passed.
- Runbook formatting retains the pre-existing table padding to avoid changing other rows; full-file Prettier still flags that padding.
- The repository file-size command could not load the uninstalled worktree dependency `kysely`; a scoped line-count check passed instead.

Scripts, logs, result JSON and the proof recipe remain in the task's designated F44 scratch
folder outside the public repository. No server, browser or VM was started; no production
or live development database, container or volume was used. Task-owned Cargo targets were
removed after checks. Review and the local checks are the gate; GitHub CI is not claimed.

**Not done:** all five complete ledger closures, every outbound handler's own completion
and interruption receipts/duplicate/hold controls, a supported owner held-work completion,
the remaining reconciliation failures and reboot matrix, database-backed scheduled-read
mutation runs, installed Wellness outage proof, real providers/data and final-package
qualification. Finish the outstanding disposable-instance proofs before reconsidering a
production move; this report does not authorize it.
