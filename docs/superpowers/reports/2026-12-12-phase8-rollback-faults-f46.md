# F46: rollback reconciliation faults and reboot

JS-603, 2026-12-12. Work in progress: the exhaustive ledger item remains open.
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
result. Accepted recovery writers may run only after marks are persisted. Any
negative control affects only the disposable recovery copy; it must leave the
original digest unchanged too.

A duplicate-send control releases the completed old job deliberately in that
case's recovery copy and requires a new decoded peer receipt. This is a real
wrong-result control for the no-repeat oracle. It does not remove the exporter's
individual fault propagation checks and cannot establish exhaustive mutation
coverage of every failure branch.

Cumulative peer totals increase across deliberate duplicate controls. Each
candidate's before/after totals must match; only its subsequent control may add
the extra receipt. A control reporting `status: fail` and `controlDetected: true`
means the unsafe outcome was observed and rejected, not a candidate pass.
