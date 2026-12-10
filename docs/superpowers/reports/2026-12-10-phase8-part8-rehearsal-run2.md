# Phase 8 part 8: rehearsal on the copy, run 2

Task JS-544. Build under test: `146a27f0e`. **Fail: the move imports and activates, but first-start module installation fails.** This is not a completed rehearsal or a production downtime estimate.

## Results

| Check                                                  | Run 2                                                                                                                               |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- | ----------------- |
| Build and stage first-party packages and cutover tools | Pass, 20 packages                                                                                                                   |
| Rehearsal copy unit checks                             | Pass, 6 tests                                                                                                                       |
| Fresh copy                                             | 69.4                                                                                                                                | no, cargo overlap |
| Outbound probes                                        | Pass, no outside destination reached                                                                                                |
| Declared test account and phone browser on old app     | Pass                                                                                                                                |
| Accented file names without renaming                   | Pass, 13 unchanged files                                                                                                            |
| JSON over 16 MiB without setting aside                 | Pass, 1 unchanged file                                                                                                              |
| Export                                                 | Pass, 3,116,865,124 bytes                                                                                                           |
| Real import screen and activation                      | Pass                                                                                                                                |
| Moved tables and declared path rewrites                | Pass, 248 present, 246 matching, 2 declared changes, 0 unexpected, 0 missing                                                        |
| Carried file roots                                     | Pass, 100 module, 5,161 notes and 1,812 vault files; digests equal                                                                  |
| Credential records                                     | Pass, 2 password records in supported format, 0 stranded; declared test account signs in                                            |
| Old sessions                                           | Pass, 91 cookie sessions refused in 182 requests; both old-session tables empty; 0 legacy bearer sessions available                 |
| Session positive and negative controls                 | Pass, original synthetic cookie signature matches; restoring its old row makes it accepted; wrong password refused                  |
| HTTPS front configuration without a stand-in           | Pass, unchanged digest, 1 front among 6 origins                                                                                     |
| First-start module readiness                           | Fail, install error after 766.6 seconds, 0 navigation links                                                                         |
| Module reads on earlier bounded-start attempt          | Fail, 4 catalog entries, 2 expected modules missing, 0 of 6 reads pass; all return 503                                              |
| Chat through local model fixture                       | Fail on earlier partial-start copy, 60.9-second timeout; model receipt file absent; no tool call proven                             |
| Changed-file and stranded-account negative controls    | Pass, both detected; other roots unchanged                                                                                          |
| Phone browser after move                               | Pass for HTTPS page and signed-out state; old HTTP-origin draft not carried                                                         |
| Reboot after move                                      | Pass for HTTPS availability; 0 old containers running                                                                               |
| Before-writes rollback                                 | Pass, retire and release; old data matches fence; 2 old containers, 0 Rust processes and 0 retired services after reboot            |
| After-writes rollback on failed-startup copy           | Pass, retirement and release refused after 3 changed tables; pinned backup verifies; both sides stopped                             |
| Task-browser signed-out page                           | Pass, HTTPS sign-in form with empty fields; test certificate errors ignored                                                         |
| Cleanup and reference preservation                     | Pass, task VM stopped, fresh copy/overlays/build outputs deleted, 4 ports released; reference bytes, metadata and SHA-256 unchanged |

The run used `--no-rename` and `--no-aside`, retained the original front configuration, and applied no module package or data workaround. The local model fixture is the one requested by this task. The front configuration digest before and after startup was `8309aaba8cce5e570523eb8204e471836ae1115cd23f2d56ea7c5cd0b1033829`.

## Timings

Seconds are host wall time. “Downtime” marks the harness's cutover or alternative rollback operations, not a completed outage total. Import substeps are included in the import row and must not be added twice. Preparatory boots, proof checks and retries are separate measurements.

| Step                                             |             Seconds | Downtime                                   |
| ------------------------------------------------ | ------------------: | ------------------------------------------ |
| Fresh copy                                       |                69.4 | no, cargo overlap                          |
| Boot                                             |                25.5 | no                                         |
| Copy against reference                           |               143.9 | no                                         |
| Old stack as one project                         |                 0.9 | no                                         |
| Old app start                                    |                40.7 | no                                         |
| Test account on old app                          |                 1.2 | no                                         |
| Phone browser on old app                         |                 4.8 | no                                         |
| Links in captured folders                        |                 7.1 | no                                         |
| Unchanged file input counts                      |                 4.4 | no                                         |
| Export                                           |               440.4 | yes                                        |
| Source digest at fence                           |               283.4 | no                                         |
| Boot after export                                |                15.5 | no                                         |
| Import through screen                            |              1224.9 | yes, memory pressure                       |
| Import: open / choose / check                    |    0.2 / 1.3 / 60.4 | included                                   |
| Import: move / reconciliation / activate         | 1140.6 / 1.2 / 17.9 | included                                   |
| Moved digests, extended-start attempt            |               158.6 | no                                         |
| Boot activated copy, extended-start attempt      |                 8.0 | no                                         |
| Moved server HTTPS start, extended-start attempt |                 1.5 | yes                                        |
| Module readiness, failed installation            |               766.6 | yes                                        |
| Earlier readiness attempt, timed out             |               902.3 | yes, separate retry                        |
| Boot for independent checks                      |                11.3 | no                                         |
| Phone browser after move                         |                 4.0 | no                                         |
| Browser module reads / API module reads          |           3.8 / 1.1 | no                                         |
| Reboot / HTTPS back                              |           8.6 / 0.7 | no                                         |
| Chat tool attempt, timed out                     |                60.9 | no                                         |
| Before-writes rollback: retire                   |               118.8 | yes, alternative rollback                  |
| Before-writes rollback: old data against fence   |               240.9 | no                                         |
| Before-writes rollback: release                  |               124.2 | yes, alternative rollback                  |
| Before-writes rollback: reboot                   |                 8.3 | no                                         |
| After-writes rollback: freeze and pin            |              1303.0 | yes, alternative rollback; memory pressure |
| After-writes rollback: verify pinned branch      |               940.4 | no, contended                              |

The 900-second readiness attempt expired while still bootstrapping, without a reported install error. A new overlay from the same untouched activated snapshot used a 3,600-second limit; installation reported failure after 766.6 seconds. These are two independent first-start attempts, not cumulative startup time. Session, front, negative-control, module-read, chat and reboot results above belong to the earlier attempt and were not repeated after the extended attempt failed. Before-writes rollback used a separate overlay of the untouched activation snapshot.

The after-writes rollback runs on the failed-startup copy. Retirement refused after 3 tables changed; freezing pinned a 4,436,166,670-byte backup in 1,303.0 seconds. Independent backup verification passed with the same record list and backup identifier; the old app remained fenced and both sides stayed stopped.

## Findings

- **Module startup: fail.** The first reported failure includes “The module data could not be set up.” and “Snapshot owner mismatch”; subsequent recovery attempts report the owner mismatch. The underlying data-setup cause is not established. A snapshot-copy statement was observed active for 709 seconds against a source table with 224,994 rows; this is a measured delay, not proof of the failure's cause.
- **Chat tool journey: fail.** The attempt ran on the earlier partial-start copy, where all 6 module reads failed. The model receipt file was absent, so no receipt or tool call was observed before timeout. The module failure may be related, but the timeout cause is not established.
- **Known plan exclusions remain:** 1 additional source database and 38,564 files in 2 CLI roots were not carried. The moved table/file comparisons cover the plan's carried data.
- **Phone draft:** the old HTTP-origin draft did not appear at the new HTTPS origin.

## Timing qualification

Every measured stage launched with no cargo or other VM and at least 12 GiB available. Cargo overlapped fresh-copy creation in 3 load samples; that non-downtime row is contended. No competing VM was sampled. No cargo was sampled during export, import, first-start waits, before-writes rollback or after-writes freeze. Cargo overlapped after-writes verification in 14 samples; that non-downtime row is contended. Samples were taken every 15 seconds, so short overlaps cannot be excluded. Available memory later fell to 11.73 GiB during import, 6.73 GiB during before-writes rollback verification and 4.81 GiB during after-writes freeze. This was not a continuously uncontended box.

## Not done / not proven

- A usable module set, successful module reads and a completed chat-to-tool journey.
- The underlying module data-setup error and the chat timeout cause.
- A successful move's total downtime; these timings must not size a production outage.
- The external HTTPS front/proxy client journey; configuration preservation and local HTTPS acceptance passed.
- Ben's own sign-in, excluded from run 2 as requested; only the declared test account was used.
- Refusal of a real legacy bearer session: none existed in the copy.
- Run 1’s other unproved flows remain unproved: one job per kind, interrupted upload, companion sign-in, retired-key push, the second-computer native-app flow, reconciliation part 4b and the old-runner ledger check.

## Cleanup proof

The reference disk SHA-256 before and after the run is `49f594dd5803fa2e27ed105a7b933817bd18c176637db8b6425f5ca54aa26493`. Its size and modification metadata are unchanged. The fresh copy, all run-2 overlays and build outputs were deleted; the task browser is closed and all 4 claimed ports are released. Private scripts, logs and results remain only in the task scratch folder.
