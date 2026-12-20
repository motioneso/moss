# F25 part 2: moved synthetic job evidence (partial)

JS-582, 2026-12-12. **19 of this lane’s 30 kinds are proven with a separate failing wrong-result control. Eleven kinds and reconciliation after real outbound work remain unproven.** This is the brief’s permitted one-session partial result, not completion of row 7.

## Method and limits

The [F21 inventory](2026-12-12-phase8-part8-reconcile-jobs-f21.md) supplies the order and canonical kinds. This lane owns its final 30 unproven kinds; the first 30 belong to F25 part 1 and were not exercised here. The existing F21 drivers were copied into task scratch and adapted there without editing the originals.

Runs used a disposable copy of the F14 moved synthetic instance and its installed server, signed-in owner, and session. The driver waited for `running.json`. Export resource IDs remained separate from queue run IDs. No production instance or live development database was used. A restricted 5 GB guest ran local synthetic model and speech peers; receipts record requests at those peers. A memory guard saved the guest when the host reached its floor; after the coordinated restore, its clock was synchronized and the seal reprobed.

Each model control first observed a completed job with its saved effect, removed that effect through the existing parity control, then reread the real result and failed. Export controls redirected a read to a different real export; cleanup kept the initial existence read intact. Recording import uploaded real synthetic audio, then its control read a different real meeting’s transcript. Capture maintenance compared an expired grant with a live grant and rejected the wrong revocation reason after the worker completed. These are result-checker controls, not product-handler modifications.

## Proven pairs

All rows below have a positive exit 0 and their own negative exit 1 with `controlDetected: true`. Sixteen rows also have fresh local outbound receipts in both runs. Export and stored capture maintenance have no outbound receipt requirement for the bounded effect tested.

| Kind                                    | Saved effect checked                                      | Peer   | Evidence dataset       |
| --------------------------------------- | --------------------------------------------------------- | ------ | ---------------------- |
| `host:chat.voice-request`               | Reply saved by synthetic agent runner                     | Model  | `models-extra.json`    |
| `host:export.build`                     | Real downloadable export contains marker                  | None   | `exports.json`         |
| `host:export.cleanup`                   | Expired real export file removed                          | None   | `exports.json`         |
| `host:integrations.classifier-prepare`  | Prepared classifier result                                | Model  | `schedules.json`       |
| `host:integrations.classifier-sort`     | Saved classification                                      | Model  | `models-verified.json` |
| `meals:meals-log-estimate`              | Saved food estimate                                       | Model  | `models-verified.json` |
| `meals:meals-meal-job`                  | Saved meal change                                         | Model  | `models-verified.json` |
| `meals:meals-plan-day`                  | Saved day plan                                            | Model  | `models-verified.json` |
| `meetings:meetings.capture-maintenance` | Stored expired capture grant revoked with expected reason | None   | `local.json`           |
| `meetings:meetings.recording-import`    | Imported transcript contains speech marker                | Speech | `speech.json`          |
| `meetings:meetings.recording-memory`    | Saved recording memory                                    | Model  | `models-extra.json`    |
| `meetings:meetings.recording-notice`    | Saved chat notice with expected side and reason           | Model  | `models-extra.json`    |
| `meetings:meetings.stop-summary`        | Saved meeting summary                                     | Model  | `models-verified.json` |
| `memory:memory.reembed-step`            | Saved embedding                                           | Model  | `models-extra.json`    |
| `memory:memory.vault-ingest-nudge`      | Saved vault embedding                                     | Model  | `models-verified.json` |
| `memory:memory.vault-ingest-sweep`      | Saved vault embedding                                     | Model  | `models-verified.json` |
| `memory:memory.vault-ingest-tick`       | Tick caused sweep and saved embedding                     | Model  | `schedules.json`       |
| `notes:notes.sync`                      | Fresh note indexed with saved vector                      | Model  | `schedules.json`       |
| `notes:notes.sync-tick`                 | Tick caused fresh note indexing with saved vector         | Model  | `schedules.json`       |

Voice used a synthetic agent and stored handoff metadata; it does not prove physical microphone or companion crossing. Capture maintenance proves stored revocation only. Recording notice does not establish all account-isolation or privacy scenarios. Notes and Memory tick checks waited for actual parent/child work and saved vectors, rather than planting completed queue facts.

## Not done

| Kind                                    | Why / next step                                                                                                                                             |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `host:notifications.digest.compose`     | Not run: the SMTP peer was not configured; a separate owned-only setup is needed to avoid triggering the other lane’s IMAP kinds.                           |
| `host:notifications.push.deliver`       | Not run: installed push peer setup and outbound receipts remain to be exercised.                                                                            |
| `host:notifications.push.summary`       | Not run: installed push summary setup and outbound receipts remain to be exercised.                                                                         |
| `host:proactive-scan-source`            | Not run: all-source fixtures, including Email, were not completed within this session.                                                                      |
| `host:system.upgrade-check`             | Not run: the signed update-feed fixture was not staged on this guest.                                                                                       |
| `host:system.upgrade-notify`            | Not run: the signed update notification fixture was not staged on this guest.                                                                               |
| `news:news-refresh`                     | Not run: the HTTPS feed peer and guest trust setup remain to be exercised.                                                                                  |
| `news:news-revalidate`                  | Not run: the HTTPS feed peer and guest trust setup remain to be exercised.                                                                                  |
| `people:person-index`                   | The shipped source-provider path produces no saved person effect to prove; Ben must decide whether provider implementation belongs in a later feature task. |
| `people:sync-person-memory`             | The worker deliberately performs no memory write, so Ben must decide whether to accept the declared no-op or commission actual memory synchronization.      |
| `wellness:wellness-medication-reminder` | The declaration has no implemented reminder dispatch, so Ben must decide whether to remove it or specify and implement reminders.                           |

Reconciliation after actual completed or interrupted outbound work was not run. In particular, no duplicate-outbound-effect or unheld-work recovery control is claimed. F21’s planted queue-state controls do not close this requirement. Real-data reconciliation, physical device crossing, real provider accounts, and a newly built package are also not proven.

## Checks and evidence

- `pnpm test:rust-phase8-rehearsal-unit`: 29 tests passed, including fresh receipt isolation, wrong endpoint rejection, worker/setup failure rejection, real-resource read redirection, and import-cache bypass.
- External TCP and DNS probes failed before work, after restore, and after the final job pair. The final probe returned `reached: false` and all four attempts false.
- `git diff --check` passed. No JavaScript or TypeScript was added. No cargo compilation was needed.
- The guest was shut down and its port released after the final probe. Disposable disk, saved memory, and guest key were removed; scripts, logs, and result datasets remain in task scratch outside the public repository.

Reusable adapters and host tests are under `rust-spike/cutover/rehearsal`. They require an authenticated moved-instance client and explicit guest adapters; they do not start servers or provision credentials. Count model coverage only when `pairMemberProven` is true, and count a negative only when `controlDetected` is true.

The task proof artifact contains real result summaries, peer receipts, host-test output, and final seal output from this work. Earlier incomplete classifier-prepare attempts are excluded; its final pair is in `schedules.json`. Artifact and raw evidence files are intentionally outside commits.

Task-specific live runners and guest/setup adapters are intentionally not committed;
obtain `run_models.py`, `run_models_extra.py`, `run_schedules.py`, `run_exports.py`,
`run_local.py`, `run_speech.py`, and their supporting adapters from the JS-582
scratch folder named in the task brief. The committed result controls are not a
self-contained runner, and exact reproduction also needs the synthetic base image.
Speech receipt freshness is established by slicing the cumulative peer list around
each run; the saved speech metadata has no sequence number for independent replay.
The older F21 row 7 count is historical and intentionally preserved per the brief;
combining both F25 parts’ counts remains a final integration step.
