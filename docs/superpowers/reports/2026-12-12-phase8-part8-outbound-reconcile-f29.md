# F29: digest fixture diagnosis and real outbound reconciliation

JS-587, 2026-12-12. This report records the F27b no-send diagnosis; the outbound recovery proof is being completed separately below.

## Why F27b completed without a receipt

The host source path is `host-jobs/src/digest_job.rs::digest_compose` → the shell's `ConnectorsDigest::send` → `modules/connectors/src/digest_mail.rs::send` → the Connectors host's Gmail write. The digest must be enabled, have unread, non-deferred notifications beyond its watermark from a module whose notifications are enabled, have an owner email, and have an active Google or IMAP sender. Only `Sent::Sent` advances the watermark. Disabled/empty/no-sender/failed-send paths return successfully to the queue; a completed queue row alone does not prove mail delivery.

A fresh synthetic source reproduced F27b: one completed attempt, zero peer requests and no send watermark. Both owners had enabled digests, active Google accounts with Gmail scopes and sealed credentials, unread Chat notifications and recipient emails. The fixture mapped the public Google API names to loopback. Production `GoogleConfig` uses `Network` with `allow_private = false`; `module-host/src/network.rs` rejects private or reserved DNS results before making an HTTP request. Installing the peer certificate cannot change that check. The fixture needed the existing `test_only_google_token_url` setting, pointing to an HTTP loopback peer on a claimed development port.

The intermediate attempt exposed a second fixture defect: the actual Gmail request path was `/gmail/v1/users/me/messages/send?`, while the peer tested `self.path.endswith('/send')`. It therefore received the request but never decoded its marker and returned its token response. A host reproduction loads the exact copied peer handler and submits that path: the original fails its marker check (exit 1); splitting off the query first passes (exit 0). The final fixture uses that corrected parser. Neither diagnostic attempt counts as outbound reconciliation proof.

These are fixture defects, not evidence that an eligible, correctly configured digest silently loses its send. The existing success/no-watermark behavior on refused or missing senders remains unchanged. No product code or app-map declaration changed.

## Host checks

`pnpm test:rust-phase8-rehearsal-unit` passed all 58 tests. The current Connectors guest crate's native `digest_mail` tests passed all 9 tests using Rust 1.95.0, offline and locked, with a task-owned target folder. No Rust tests were edited. The peer-parser reproduction failed before the fixture correction and passed after it.

## Outbound recovery proof

Pending this task's fresh completed/interrupted send run. No completed or uncertain queue result is planted by the outbound fixture.
