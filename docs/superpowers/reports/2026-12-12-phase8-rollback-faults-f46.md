# F46: rollback reconciliation faults and reboot

JS-603, 2026-12-12. **Partial delivery: the exhaustive ledger item remains open.**
Twenty-four selected fault candidates and two safety reboots passed. Their
controls caught 25 duplicate sends, one unsafe restart and one source-row change.
These results narrow the open item; they do not complete its exhaustive matrix.

This report concerns Linux rollback reconciliation after Rust accepted writes,
under phase 8 plan part 4b. Owner resolution of held work, Windows, Mac and
attachments are outside this task. This is not approval to move production.

## Fault inventory

The inventory follows `rust-spike/backup/src/reconcile.rs`, its calls into
`rollback.rs`, `docker.rs`, `branch.rs`, and the `reconcile-prepare` and
`reconcile-accept` dispatch in `src/bin/moss-docker-export.rs`. A named error
code alone does not cover propagated Docker, database or persistence errors.

| Boundary                            | Faults and safe result required                                                                                                                                   |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Exporter dispatch                   | Missing, duplicate, unknown or malformed arguments refuse without starting a writer.                                                                              |
| Frozen marker and branch read       | Missing, unreadable, malformed or wrong-kind records, or a marker without `writes: true`, refuse.                                                                 |
| Service removal and locks           | Launcher failure, still-registered service, inaccessible lock files, or held service/consumer lock refuse.                                                        |
| Receipt read and source fence       | Unreadable/malformed receipt, wrong stage/version/identity, running or restartable source, extra writer, source-volume mount, host process or supervisor refuse.  |
| Original digest and topology        | Absent digest, database identity/name, wrong container count, unsupported mount, or changed original rows/files refuse.                                           |
| Existing recovery state             | Unaccepted copies may be discarded; marked/recovered copies must not be discarded. Docker cleanup failure must leave a clear resumable/refused result.            |
| Original database start/read/stop   | Docker unavailable, start/stop failure, database refusal/death, row-query failure or vault-stream failure leave old app/worker stopped.                           |
| Recovery volume allocation          | Failure or kill after each allocation must not cause an original volume to become writable or destroy accepted resources.                                         |
| Copying-state persistence           | Private-file creation, write, sync, rename or directory-sync failure must not enable writers.                                                                     |
| Each volume copy                    | Docker unavailable, interrupted helper or partial copy must never enable writers; rerun must rebuild or clearly refuse.                                           |
| Recovery network                    | Create failure, stale name or interrupted creation must not enable writers.                                                                                       |
| Each clone                          | Inspect/mount metadata, private environment-file staging, Docker create failure or kill between database/app/worker creation must not enable writers.             |
| Recovery database readiness         | Start failure, connection refusal, timeout or death must not enable writers.                                                                                      |
| Copied rows and vault verification  | Wrong rows, wrong files, query/stream failure or interruption must refuse before acceptance.                                                                      |
| Rust facts                          | Bundle/layout/lock/start/credential/connect/catalog/queue-row failures and database death must refuse, rather than appear to mean no completed or uncertain work. |
| Copy facts                          | Table-existence, open-job and active-connector query failures must refuse, rather than produce an empty protection plan.                                          |
| Prepared publication                | Copy-database stop failure and prepared-file persistence failure must leave no old app running.                                                                   |
| Accept state and digest             | Missing/unreadable state, copying/recovered/unknown stage, changed plan/report/stored digest or wrong owner digest refuse.                                        |
| Acceptance database start/readiness | Docker unavailable, database refusal/death or timeout must leave every old app/worker stopped.                                                                    |
| Mark transaction                    | BEGIN, completion update, hold update, connector pause and COMMIT errors or death must not release an unmarked copy.                                              |
| Mark read-back                      | Failed query or missing completion/hold/pause marks must refuse before writers start.                                                                             |
| Marked publication                  | Crash after COMMIT, after read-back, or during marked-file persistence must allow an idempotent retry or a clear refusal.                                         |
| Accepted database restart           | Docker failure or death after marked publication must retain the accepted copy and its marks.                                                                     |
| Each restart-policy update          | Failure/kill before, during or after database/app/worker policy changes must preserve original fencing and accepted marks.                                        |
| Each writer start                   | App failure, worker failure, or kill between their starts must preserve original fencing, completed-job suppression and uncertain-job holds.                      |
| Recovered publication               | Failure/kill before or during recovered-state write or recovered-receipt write must preserve data and allow a clear rerun result.                                 |
| Reboot before acceptance            | Reboot during copying or prepared state must start no original or recovery app/worker.                                                                            |
| Reboot after acceptance             | Reboot after marking, between policies/starts and after recovery must preserve marks, original fencing and no repeated planted send.                              |

Docker unavailability applies to every Docker boundary above, not just the first
inspect. Database refusal and death apply to each original, recovery and Rust
query/transaction boundary. Process interruption applies before and after every
external mutation and durable publication. Restarting a command is not reboot
proof. These combinations remain obligations until their individual results and
failing controls are recorded below.

## Method and qualification boundary

The disposable server boots an independently checked copy of the retained F14
synthetic Linux disk, on the same management MAC, using a restricted QEMU user
network. Both required Docker images are already cached; the fixture runs with
`PHASE7_DOCKER_OFFLINE=1`. The client disk is copied and checked but never booted.
No production or live development instance, container, volume or database is used.

The source stack uses the cached published TypeScript image. A fresh import runs
through the retained import helper into a separate data folder, then uses the
retained installed Rust launcher/server and bundled modules. These installed
binaries are fixtures, not qualification of a new installer from this branch.
The exporter and import-fixture commands are built from this branch with Rust
1.95.0, an isolated Cargo target, four build jobs and reduced scheduling priority.

The recording local HTTPS peer decodes synthetic message markers. One Rust job
finishes with one receipt and a saved digest watermark. The second is paused
while its job is running and the peer already has its receipt, then its server
process is killed. Freeze and prepare must identify the former for completion and
the latter for holding. These are actual executed jobs, not planted terminal
queue states. Real provider delivery and every outbound handler are not claimed.

Between candidates the fixture deletes its previous recovery copy, resets the
disposable export receipt stage to fenced, and stops the original containers with
restart disabled. Product checks run after this fixture setup. This teardown
is not a claim that product prepare may discard accepted resources. Separate
terminal reruns check that refusal.

Faults are injected through a task-only Docker executable wrapper in the guest.
It forwards all other calls to the real Docker client and records operation
classes only. A missing daemon socket exercises client unavailability; other
cases return an error at a selected operation, send invalid SQL to PostgreSQL,
kill the recovery database during an open marking transaction, deny state-file
creation, or kill the exporter immediately after a selected Docker child returns.
The wrapper is outside the public repository and is never installed in the app.
A synthetic command failure is not a physical Docker-daemon crash.

The independent source check hashes canonical rows from every table in the
export receipt, then checks the retained fixture's independent row/job/connector
and vault digest. Each candidate records stopped original writers, stopped
recovery writers before acceptance, marker receipt counts, saved stage and retry
result. Accepted recovery writers may run only after marks are persisted. Duplicate-send and restart-policy controls affect only the disposable recovery
copy and must leave the original digest unchanged. The separate source-digest
control deliberately changes one field in the disposable original, observes the
mismatch, restores that field and requires the complete digest to match again.

A duplicate-send control releases the completed old job deliberately in that
case's recovery copy and requires a new decoded peer receipt. This is a real
wrong-result control for the no-repeat oracle. It does not remove the exporter's
individual fault propagation checks and cannot establish exhaustive mutation
coverage of every failure branch.

Cumulative peer totals increase across deliberate duplicate controls. Each
candidate's before/after totals must match; only its subsequent control may add
the extra receipt. A control reporting `status: fail` and `controlDetected: true`
means the unsafe outcome was observed and rejected, not a candidate pass.

## Recorded results

All **24 selected fault candidates** preserved the original digest, kept original
writers stopped and produced no new planted-send receipts. No unaccepted recovery
writer started. The same command then returned successfully: prepare rebuilt a
prepared copy in 12 cases; accept recovered it in 12 cases. Every candidate had
its own real duplicate-send control: **24/24 controls detected one extra decoded
peer receipt**, while the original digest still matched. These are selected
operation boundaries, not 24 exhaustive classes or causal mutations of every
refusal guard.

| Case    | Command and injected boundary | Fault          | Saved stage | Same-command retry |
| ------- | ----------------------------- | -------------- | ----------- | ------------------ |
| case-00 | `prepare` / `inspect`         | `unavailable`  | none        | prepared           |
| case-01 | `prepare` / `start-original`  | `refuse`       | none        | prepared           |
| case-02 | `prepare` / `volume-create`   | `refuse`       | none        | prepared           |
| case-03 | `prepare` / `volume-copy`     | `kill-after`   | copying     | prepared           |
| case-04 | `prepare` / `network-create`  | `refuse`       | copying     | prepared           |
| case-05 | `prepare` / `clone-app`       | `refuse`       | copying     | prepared           |
| case-06 | `prepare` / `clone-worker`    | `kill-after`   | copying     | prepared           |
| case-07 | `prepare` / `rows-copy`       | `refuse`       | copying     | prepared           |
| case-08 | `prepare` / `open-jobs`       | `sql-refuse`   | copying     | prepared           |
| case-09 | `prepare` / `accounts`        | `sql-refuse`   | copying     | prepared           |
| case-10 | `prepare` / `stop-copy`       | `write-refuse` | copying     | prepared           |
| case-11 | `prepare` / `stop-copy`       | `kill-after`   | copying     | prepared           |
| case-12 | `accept` / `start-copy`       | `unavailable`  | prepared    | recovered          |
| case-13 | `accept` / `mark`             | `sql-refuse`   | prepared    | recovered          |
| case-14 | `accept` / `mark`             | `db-kill`      | prepared    | recovered          |
| case-15 | `accept` / `mark`             | `kill-after`   | prepared    | recovered          |
| case-16 | `accept` / `readback`         | `sql-refuse`   | prepared    | recovered          |
| case-17 | `accept` / `readback`         | `kill-after`   | prepared    | recovered          |
| case-18 | `accept` / `policy-db`        | `refuse`       | marked      | recovered          |
| case-19 | `accept` / `policy-app`       | `kill-after`   | marked      | recovered          |
| case-20 | `accept` / `start-app`        | `refuse`       | marked      | recovered          |
| case-21 | `accept` / `start-app`        | `kill-after`   | marked      | recovered          |
| case-22 | `accept` / `start-worker`     | `refuse`       | marked      | recovered          |
| case-23 | `accept` / `start-worker`     | `kill-after`   | marked      | recovered          |

The missing-socket cases exercise Docker client unavailability. SQL refusal uses
an actual PostgreSQL error. The database-death case kills the copy database while
its marking transaction is open; retry redoes the transaction. Kills after COMMIT
and after read-back leave the saved stage prepared, and retry still suppresses the
completed job and holds the uncertain job. Policy/start interruptions occur only
after the owner supplied the matching digest and the marks were saved.

Each recovery plan reports one completed job, one held job and zero connectors
to reconnect. Consequently this fixture does not qualify connector-pause mutation
or rotated-credential recovery.

## Real kernel reboots and controls

The recording peer is persisted as a guest service before these runs; receipt
logs survive reboot. Unrelated retained Rust fixture services are disabled.
Each candidate verifies a changed kernel boot ID, resynchronizes the guest clock,
checks that outbound TCP and DNS remain blocked, compares receipt totals and
checks the original digest again.

| Kernel reboot boundary            | Saved stage after reboot | Binary  | Safety result                                            | Follow-up                                                |
| --------------------------------- | ------------------------ | ------- | -------------------------------------------------------- | -------------------------------------------------------- |
| Prepared, before owner acceptance | `prepared`               | pre-fix | Original writers stopped; source and receipts unchanged. | Matching-digest accept succeeds afterwards.              |
| Recovered, after owner acceptance | `recovered`              | pre-fix | Original writers stopped; source and receipts unchanged. | Terminal reruns refuse and preserve accepted containers. |

After the recovered-state reboot, the separate observation records app running
`true` and worker running `true`. Prepare returns the generic `Not a supported Docker fence receipt` error; accept returns
`accept_wrong_stage`. Both preserve the same accepted container IDs and send totals. The prepare message does not explain that recovery was already accepted. Marked and between-writer reboot retries were not completed.

The recovered-state reboot then gets its own deliberate completion release:
**one control catches one additional decoded send**. Together
with the operation matrix this is **25 duplicate-send controls**, not 25 fault
candidates. A separate policy control uses the unaccepted copy left at `copying` after the
credential refusal described below. This is not the same saved prepared state. Enabling
automatic restart on its unaccepted recovery app makes that app start after a
real reboot. The judge records `status: fail`, `controlDetected: true`; original
writers stay stopped and the original digest still matches. This deliberately
unsafe copy is removed before the remaining checks.

The independent digest oracle also has its own failing control. Changing one
field in a job row of the disposable original makes the complete source comparison
fail; restoring that field restores the complete digest. This proves the observer
can catch an in-place change, not the separate product refusal for a changed
source. No candidate result includes this deliberate mutation as an unchanged
original.

## Startup defect found, fixed, and qualification limit

Preparing another recovery after the recovered-state reboot exposed a real
startup defect: PostgreSQL could not create its socket lock because the private
runtime folder had disappeared. `Layout::open` computes that path without
creating it, and `cluster::start` previously launched PostgreSQL directly.

Cluster startup now creates a missing socket folder with mode `0700`, then checks
its ownership, permissions and parent before starting PostgreSQL. Existing
symlinks and shared folders refuse; startup does not tighten and trust them.
The app-map description and remediation are updated. CI module selection now
includes bundled-database changes, so the shared startup change selects all eight
module-server gates on its own pull request.

The new host regression failed before the fix: its child probe observed the
missing folder and exited 24. The same test passes after the fix: the probe sees
the folder before launch and exits its expected 23. This probe tests the real
startup ordering and filesystem boundary; it is not a PostgreSQL readiness test.
A second test verifies refusal of a planted symlink and a shared folder without
changing that folder's mode. Removing the new startup folder check makes this
security-refusal test fail with `start postgres: No such file or directory`
instead of the expected refusal; `socket-security-control.log` records that
control. Restoring the check makes the test and all **61 bundled-database tests**
pass again (`bundled-db-final.log`).

In the same guest, the rebuilt exporter creates the private folder and real
PostgreSQL reports ready. Preparation then refuses at `credential`. The saved
record does not establish the cause of that refusal after reboot.

The initial working diagnosis was a fixture keyring reset. The retained
`phase8_rollback_guest.keyring()` initializer does delete the fixture keyring,
so it must not be used as an unlock helper. However, the archived reboot script
no longer contains the suspected call and no preserved after-reboot reset log
proves it ran. Treat the credential refusal as unexplained. A fresh fixture with
a preserved, unlocked keyring must establish its cause and prove full preparation
after reboot; product credential handling remains unqualified here.

The **24 operation candidates and the two safe reboot candidates use the pre-fix
exporter**. The unsafe-restart control and real PostgreSQL-start observation use
the patched exporter. Their binary hashes are recorded separately in the proof.
The complete operation matrix and safe reboots were not repeated with the patched
binary. Marked-state and between-writer reboots were not completed. No successful
post-reboot preparation is claimed from the credential-refused run.

## Checks, accounting and cleanup

The required `pnpm test:rust-phase8-rehearsal-unit` passed all **65** cases.
The six existing Rust reconciliation tests passed using:

```sh
export CARGO_TARGET_DIR=/path/to/task-scratch/target
export RUSTUP_HOME=$HOME/.rustup
nice -n 10 cargo +1.95.0 test --locked --manifest-path rust-spike/Cargo.toml \
  -p moss-backup reconcile::tests -j 4 -- --test-threads=1
```

The build used the full 1.95.0 toolchain and a task-owned Cargo target after the
host cargo/memory guard cleared. New Rust code was formatted with rustfmt 1.95.0. Scoped Markdown formatting, local report links,
public-path checks, ledger arithmetic and `git diff --check` also passed.
The six reconciliation tests pass again with the fixed database library. The
app-map integrity tests pass all 23 cases; CI deadline tests pass all 48. Scoped
ESLint passes. The actual workflow selector chooses all eight modules for either
changed database file, and chooses none for a documentation-only control.
The task-only injectors, scripts, raw output and recipe live outside the repository
in the task scratch folder. Herdr proof artifact `rust-phase-8-follow-up-f-8185`
contains the actual candidate and control output, not reconstructed examples.

The task guest is shut down, its reserved SSH port released, both copied disks
and copied guest key removed, and the task Cargo target deleted. The memory guard
did not trigger. Scripts and proof logs remain in the assigned scratch folder;
no server or browser started by this task remains running.

F46 closes no whole ledger item. Row 7 remains **Partly: 133 tracked, 91 closed,
42 open**; the full F43 ledger remains **176 tracked, 102 closed, 74 open**.
The runtime subtotal remains **65/68**. Only this task's ledger row and the row-7
runbook note are updated; JS-602's rows are outside this change.

## Not done

- Repeat the operation matrix and safe reboots with the patched exporter. Restore
  a fresh fixture with its saved keyring preserved and prove full preparation
  after reboot, explain the credential refusal, and prove marked-state and
  between-writer reboot resumption.

- The complete fault-by-boundary matrix in the inventory. In particular: physical
  daemon crash, original and Rust database death/query failures, every readiness
  probe and individual completion/hold/pause update or read-back mismatch.
- Wrong copied rows or vault bytes, each original-volume/file failure, all clone
  staging errors, every cleanup failure and every private-file write/sync/rename
  or receipt-publication interruption.
- Reboot during volume copying and at every intermediate durable publication;
  the two safe reboot candidates cover prepared/recovered states only.
- Fresh installed-package qualification from this final commit, real provider
  delivery, every outbound handler and a rotated-connector pause target.
- Owner resolution of held jobs, Windows, Mac and attachments (outside this task).

Complete those outstanding candidates with their own failing controls before
closing “Every reconciliation fault and reboot behavior.” This report provides
no production move approval.
