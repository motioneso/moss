# F29: digest fixture diagnosis and real outbound reconciliation

JS-587, 2026-12-12. **F27b's no-send was a fixture problem; recovery after one real completed send and one real interrupted send is now proven on a moved synthetic instance.** Real-data reconciliation remains unproven.

## Why F27b completed without a receipt

The host source path is `host-jobs/src/digest_job.rs::digest_compose` → the shell's `ConnectorsDigest::send` → `modules/connectors/src/digest_mail.rs::send` → the Connectors host's Gmail write. The digest must be enabled, have unread, non-deferred notifications beyond its watermark from a module whose notifications are enabled, have an owner email, and have an active Google or IMAP sender. Only `Sent::Sent` advances the watermark. Disabled/empty/no-sender/failed-send paths return successfully to the queue; a completed queue row alone does not prove mail delivery.

A fresh synthetic source reproduced F27b: one completed attempt, zero peer requests and no send watermark. Both owners had enabled digests, active Google accounts with Gmail scopes and sealed credentials, unread Chat notifications and recipient emails. The fixture mapped the public Google API names to loopback. Production `GoogleConfig` uses `Network` with `allow_private = false`; `module-host/src/network.rs` rejects private or reserved DNS results before making an HTTP request. Installing the peer certificate cannot change that check. The fixture needed the existing `test_only_google_token_url` setting, pointing to an HTTP loopback peer on a claimed development port.

The intermediate attempt exposed a second fixture defect: the actual Gmail request path was `/gmail/v1/users/me/messages/send?`, while the peer tested `self.path.endswith('/send')`. It therefore received the request but never decoded its marker and returned its token response. A host reproduction loads the exact copied peer handler and submits that path: the original fails its marker check (exit 1); splitting off the query first passes (exit 0). The final fixture uses that corrected parser. Neither diagnostic attempt counts as outbound reconciliation proof.

These are fixture defects, not evidence that an eligible, correctly configured digest silently loses its send. The existing success/no-watermark behavior on refused or missing senders remains unchanged. No product code or app-map declaration changed.

## Host checks

`pnpm test:rust-phase8-rehearsal-unit` passed all 58 tests. The current Connectors guest crate's native `digest_mail` tests passed all 9 tests using Rust 1.95.0, offline and locked, with a task-owned target folder. No Rust tests were edited. The peer-parser reproduction failed before the fixture correction and passed after it.

## Outbound recovery method

The F27b scratch folder was copied without editing its originals. Task-owned copies reused the committed rehearsal VM/probe and parity helpers, plus F27b's installed-server recovery adapter. Host diagnosis preceded one coordinator-approved, disposable 5 GB guest cloned from the kept F14 synthetic image. Its clock was synchronized after boot, a 12 GB host-memory guard was active, Docker used preloaded images with `PHASE7_DOCKER_OFFLINE=1`, and its external TCP/DNS boot probes failed.

The final run exported and fenced a fresh synthetic Docker source, imported it through the real importer, and started the installed launcher/server. Two owners had distinct source digest jobs and notification markers. The fixture explicitly enqueued pending Rust jobs with their respective imported source-job IDs as idempotency keys; it never planted completed or uncertain outcomes. This proves execution and recovery attribution, not automatic release of imported digest jobs: their import classification remains visible history. Incidental schedules were removed from this disposable copy.

The first real Rust attempt completed once, produced exactly one decoded mail marker at the local peer, and advanced its owner's watermark. Reading the second owner's still-absent watermark made that same completed run's result checker fail. The second send reached the peer, which withheld its response; the server was paused immediately while that job was running after one attempt, its state recorded, then killed after the launcher's Stop marker disabled future starts. The launcher finished stopping successfully. This is an interrupted, peer-received send with uncertain completion, not a second completed send.

## Recovery results

The real exporter commands `freeze-instance` and `verify-branch` passed. `reconcile-prepare` identified exactly one completed source job and one job to hold. Both recovery writers stayed stopped before acceptance; accepting a wrong plan digest failed and left them stopped. Correct acceptance returned the recovery copy to the `recovered` stage and started its app and worker.

| Check                         | Observed result                                                                                                     |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Completed send after return   | Old job remained completed; its peer marker still occurred exactly once.                                            |
| Interrupted send after return | Old job was created with `start_after` in year 2999; its peer marker still occurred exactly once.                   |
| Duplicate-effect control      | Reopening the completed job caused one additional real peer receipt and completion; the receipt-count judge failed. |
| Unheld-work control           | Releasing the held job caused one additional real peer receipt and completion; the receipt-count judge failed.      |
| Original source               | Its saved data digest matched the export baseline and its original containers stayed stopped.                       |

The returned-state baseline was observed for 35 seconds; the subsequent controls waited for actual extra peer receipts, so worker availability was tested rather than inferred from silence. The controls intentionally changed only the recovery copy. A peer receipt is the synthetic outside effect; this does not claim delivery to a real mailbox.

## Evidence and limits

The task's proof artifact contains captured command results, both decoded marker receipt windows, the host parser's before/after failure, and the required pass/fail controls. Scripts, private command logs and fixtures stay in the task's named F29 scratch folder, outside the public repository. Reproduction uses the copied F27b recovery archives and kept F14 synthetic installed image; the committed helpers alone are not a self-contained runner.

The guest used the existing installed package; no new server build or package equivalence to current source is claimed. Only the digest kind's completed/interrupted outbound recovery is covered here. Real provider accounts, real mailbox delivery, automatic imported-job release, production data and the other runbook rows remain outside this proof.

External TCP and DNS probes failed again after the recovery controls: `reached` and all four attempts were false. The original source digest and stopped-container checks also passed again after the controls. The guest was shut down, its task-owned host port released, and its overlay, copied guest key and build target deleted; the waiting tasks and coordinator were notified. No production instance, container, volume or live development database was used. `git diff --check` and the new report's formatting check passed; the runbook table was not reflowed, preserving every other row. No JavaScript or TypeScript was added.
