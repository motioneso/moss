# Phase 8 part 8: rehearsal on the copy, run 3

Task JS-550. Build under test: `ad0ba8c22`. **Fail: first-start module setup and navigation pass, but Finance and Meals reads return 500 and chat does not reach the local model fixture. Both rollback paths pass.**

| Check                                                  | Run 3                                                                                                                                                       |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Build and stage first-party packages and cutover tools | Pass, 20 packages                                                                                                                                           |
| Rehearsal copy unit checks                             | Pass, 6 tests                                                                                                                                               |
| Fresh copy against part 7’s reference                  | Pass, 249 tables, 2,209,921 rows, 15 roles, 9 mounts, 2 databases                                                                                           |
| Isolated outbound probes                               | Pass, 15 probes (11 timed, 4 untimed), 0 outside destinations reached                                                                                       |
| Declared test account and phone browser on old app     | Pass                                                                                                                                                        |
| Original accented file names and JSON over 16 MiB      | Pass, 13 non-ASCII file names and 1 large JSON file; unchanged inputs                                                                                       |
| Export                                                 | Pass, 3,116,866,166 bytes                                                                                                                                   |
| Real import screen, reconciliation and activation      | Pass                                                                                                                                                        |
| Moved tables and declared path rewrites                | Pass, 248 present, 246 matching, 2 declared changes, 0 unexpected, 0 missing, 0 only moved                                                                  |
| Captured folders                                       | Pass, 100 module files, 5,161 note files and 1,812 vault files match                                                                                        |
| Declared exclusions                                    | 1 other source database and 38,564 files across 2 roots excluded by plan                                                                                    |
| Credential records and old sessions                    | Pass, 2 supported password records, 0 stranded; 91 old cookies refused in 182 requests, 0 legacy bearer sessions available                                  |
| Password authentication controls                       | Pass, synthetic sign-in and identity 200, wrong password 401, revoked cookie under both names 401                                                           |
| First-start module readiness                           | Pass, 13 checks, 4 links across 4 modules; Finance listed                                                                                                   |
| Module reads                                           | Fail, 14 of 16 return 200; Finance and Meals return 500; 0 expected modules missing                                                                         |
| Chat through local model fixture                       | Fail, 0 model fixture receipts; runner reached but returned a generic agent error                                                                           |
| Negative controls                                      | Pass, retained session, changed file and stranded account detected; other roots unchanged                                                                   |
| Carried front configuration                            | Pass, 1 front and 6 origins unchanged through startup                                                                                                       |
| Phone browser after move                               | Pass for HTTPS page and signed-out state; old HTTP-origin draft not carried; 0 workers                                                                      |
| Reboot after move                                      | Pass for HTTPS availability; 0 old containers running                                                                                                       |
| Before-writes rollback                                 | Pass, retirement, stopped old data comparison, release, refusal controls and reboot; 2 old containers, 0 Rust processes, 0 retired services                 |
| After-writes rollback                                  | Pass, 5 changed tables, freeze and pin, 4,437,469,462-byte backup verified with matching records and backup ID; both sides stopped                          |
| Task browser                                           | Pass, real HTTPS sign-in form shown with empty fields; test certificate errors ignored                                                                      |
| Final reference comparison and cleanup                 | Pass, reference hash, size, inode and modification time unchanged; fresh copy, overlays and build folders deleted; VM and browser stopped; 4 ports released |

The chat probe uses the same local model and protocol-agent fixtures as run 2. It does not prove an external agent sign-in. No copied-data, package or front replacement was used. All six stage commands exited zero; the verdict reads their stored results and correctly reports the read and chat failures.

## Timings

Seconds in this table are host wall time, including command overhead. Guest operation fields in the proof measure shorter inner intervals: export 327.0 seconds, module readiness 60.8 seconds and chat 1.5 seconds, versus host totals of 327.4, 61.1 and 1.8 seconds. “Downtime” marks harness cutover or alternative rollback operations. Import substeps are included in the import row; do not add them twice. These measurements do not establish a production outage estimate.

| Step                                             | Seconds | Downtime |
| ------------------------------------------------ | ------: | -------- |
| Fresh copy                                       |    28.6 | no       |
| Boot                                             |    15.8 | no       |
| Copy against reference                           |   113.5 | no       |
| Old stack as one project                         |     0.7 | no       |
| Old app start                                    |    22.0 | no       |
| Test account on the old app                      |     0.8 | no       |
| Phone browser on the old app                     |     3.6 | no       |
| Links in captured folders                        |     4.7 | no       |
| Unchanged file input counts                      |     2.1 | no       |
| Export                                           |   327.4 | yes      |
| Source digest at the fence                       |   267.7 | no       |
| Boot after export                                |    15.6 | no       |
| Import through the screen                        |  1086.2 | yes      |
| Screen: open screen                              |     0.2 | included |
| Screen: choose export                            |     0.9 | included |
| Screen: check export                             |    48.2 | included |
| Screen: move                                     |  1014.3 | included |
| Screen: reconciliation report                    |     1.4 | included |
| Screen: activate                                 |    18.4 | included |
| Moved digests                                    |   150.4 | no       |
| Boot the activated copy                          |     8.0 | no       |
| Moved server start                               |     1.6 | yes      |
| Modules ready after first start                  |    61.1 | yes      |
| Phone browser after the move                     |     3.7 | no       |
| One read per module                              |     6.9 | no       |
| API read per mounted module                      |     2.4 | no       |
| Reboot after the move                            |     8.3 | no       |
| Moved server back after reboot                   |     0.4 | no       |
| Chat with a tool                                 |     1.8 | no       |
| rollback: retire the moved server                |   101.5 | yes      |
| rollback: old data against the fence digest      |   226.6 | no       |
| rollback: release the old app                    |   122.1 | yes      |
| rollback: reboot                                 |     8.0 | no       |
| rollback after writes: freeze and pin the branch |  1057.7 | yes      |
| rollback after writes: verify the pinned branch  |   586.9 | no       |

## Timing qualification

Each of the six timed stages began with zero cargo jobs, zero VMs and at least 12 GiB available. No competing cargo or VM was sampled through export, import, first start or navigation. Available-memory minima by stage were 6.86, 6.34, 14.74, 23.59, 7.53 and 7.32 GiB respectively for source, import, controls, reboot/chat, before-writes rollback and after-writes rollback. These are start-gated measurements, not proof of a continuous 12 GiB reserve.

The coordinator reports a short cargo test and brief Windows VM boot around 11:24–11:26 during before-writes rollback. Two competing-VM samples were observed; the short cargo overlap was not captured by the 15-second sampler. Rollback timings may be affected, so the whole run was not continuously uncontended.

The observed activated-copy boot through module navigation took 71.2 seconds, including the navigation wait. Export-command start through navigation took 1,956.6 seconds including deliberate digest checks, boots and tool transfer. Neither is a completed production outage: the reads and chat still fail. The timing table keeps the run-2 harness downtime labels; the boot-to-navigation figure includes the boot as well. Alternative rollback timings are not added to the forward move.

## Failure checks

An untimed API repro repeats the same result: 16 checked, 14 pass, Finance and Meals 500. The actual database log reports Postgres `42501` (`insufficient_privilege`):

| First failing read per table                                                                                                                                                                                       | Postgres result                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------- |
| `SELECT to_jsonb(row) FROM app.finance_accounts row WHERE true LIMIT 1000 OFFSET 0`                                                                                                                                | `42501`, permission denied for table `finance_accounts` |
| `SELECT to_jsonb(row) FROM app.meals_plan_days row WHERE row."day_date" = (SELECT "day_date" FROM jsonb_populate_record(NULL::app.meals_plan_days,$1)) ORDER BY row."created_at" DESC NULLS LAST LIMIT 1 OFFSET 0` | `42501`, permission denied for table `meals_plan_days`  |
| `SELECT to_jsonb(row) FROM app.meals_kitchens row WHERE true LIMIT 1 OFFSET 0`                                                                                                                                     | `42501`, permission denied for table `meals_kitchens`   |

Only fixed query structure and first-party identifiers are shown; the bound parameter and returned records are excluded. Finance’s first error precedes the Meals errors. These are runtime reads, not the old startup owner-validation failure.

**Observed failure: Postgres refuses these runtime reads with `42501`. Likely source cause (inferred): adoption does not reconcile runtime table grants when existing policies are present.** Source tracing identifies this gap: [legacy owner acceptance](../../../rust-spike/module-host/src/legacy.rs#L48) preserves old install owners; [adoption](../../../rust-spike/module-host/src/migrations.rs#L234) skips the normal module grant emitter for legacy tables and conditionally calls the legacy emitter. That emitter [returns immediately when any existing policy is present](../../../rust-spike/module-host/src/rls.rs#L85), before its [runtime grants](../../../rust-spike/module-host/src/rls.rs#L93). The read path [uses the existing app or worker runtime role for legacy tables](../../../rust-spike/module-host/src/transactional_database.rs#L93); it does not switch to the old install owner. The [typed SELECT compiler](../../../rust-spike/module-host/src/typed_query.rs#L95) generates the failing query shapes.

The database error proves the effective privilege failure. The early-return/grant interaction is inferred from source; individual ACLs and policy targets were not captured. Why Finance and Meals fail while the other 14 reads pass is not yet established. Import dropping or failing to remap grants, and an unexpected effective read role, remain unexcluded alternatives. No repaired behavior is claimed. Per coordinator direction, this task does not change product code. The follow-up must reproduce old install ownership and existing policies, assert runtime reads fail before repair and pass after, and preserve RLS isolation.

The synthetic chat turn logged a generic agent-turn failure emitted by the runner. Runner accounts and the executable protocol fixture exist. The judge’s original “server did not use the runner” wording is disproved by that runner error; runner entry and the absent model receipt are established; the underlying agent failure is not. Shared chat diagnosis belongs to JS-554.

## Not done / not proven

- Successful Finance and Meals reads after a privilege repair; exact ACL and policy-target reconciliation remains for the follow-up.
- A successful chat-to-tool journey or external agent sign-in.
- A successful full move, a continuously uncontended run or a production downtime estimate.
