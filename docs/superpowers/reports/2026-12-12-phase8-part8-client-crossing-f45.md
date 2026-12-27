# F45: document attachment gates and interrupted sent markers

JS-602 follows [F41](2026-12-12-phase8-part8-client-crossing-f41.md),
[F42](2026-12-12-phase8-part8-client-crossing-f38.md#f42-addendum--documents-and-saved-turn-replay-js-599)
and the [F43 ledger](2026-12-12-phase8-row7-ledger-f43.md).
Proof recipe: `rust-phase-8-follow-up-f-7e88` (published with real receipts, screenshots and the scratch crash sources).

All accounts and documents are synthetic. Host gates use their own disposable
PostgreSQL containers through `scripts/run-gate.sh`; production and the live
development database are untouched.

## Real database and compiled browser

The extended `test:rust-chat-attachments-live` gate uploads the real PDF and
DOCX fixtures through the compiled file chooser, alongside F41's text upload
and image-paste handler. Both documents return 201 and show filename/size chips.
A disguised PDF returns 415 and a failed chip; removing it permits the valid
uploads. The attachment-only send saves the `Attached files` label and four
attachment records in PostgreSQL. All four chips survive page reload and
server restart. Each vault blob matches its original bytes and has a sent marker.

A synthetic agent speaks the real agent stream protocol and launches the actual
MCP tool gateway supplied by the runner. It reads both document IDs through
`chat_readAttachment`, using the production owner reader and bounded document
worker. Its reply requires the extracted fixture text from each tool result;
no tool response or HTTP response is intercepted. This exercises the real chat
runner but does not qualify an external model.

The gate stops both the server and runner, removes the runner's transient state,
starts fresh processes and sends a follow-up through the compiled composer.
The new agent receives the saved document manifests and successfully reads both
files. The saved user-message metadata is checked directly in PostgreSQL.

The negative control removes only the saved attachment arrays from the
throwaway database before that follow-up. The same replay assertion fails:
`Document replay: no. PDF read: no. Word read: no.` Restoring the normal fixture
passes. The control does not remove the vault blobs or the first successful reply.
Screenshots and interactive snapshots come from the task's `herdr-browser`,
connected to the actual Chromium window. They show the error chip, successful
chips, saved label and the initial and replayed document-read replies.

Host document SHA-256 values:

| Document | SHA-256                                                            |
| -------- | ------------------------------------------------------------------ |
| PDF      | `b1f4f9b13f87269a03c5e55c2e0e1cbbbedaf4c9cfd0211d54d4887f2430dcfe` |
| DOCX     | `668a3e1e589b7fa518e2db84991a15304054364c356fc1be296c5f8705bbb204` |

The server is freshly built from the repair. The retained F41 release-built UI
has unchanged UI source on this branch. Runner/gateway and network helpers are
copied existing project fixture binaries. This is not a newly rebuilt installer.

## Crash regression and repair

A fixture-only preload library stops the real server immediately before its
first write containing `sentAt`. A database query first confirms the attached
user turn has committed with four attachment references, then the harness sends
SIGKILL. The process is restarted over the same database and vault.

Before the repair, both documents remain readable immediately after restart,
but their metadata still says unsent. The harness advances only their synthetic
creation timestamps beyond the existing 24-hour expiry and performs another
real authenticated upload. Lazy cleanup deletes both document blobs while the
saved database references remain. The assertion fails with exit 1.

The repair checks an expired upload against the signed-in owner's durable chat
references before reclaiming it. A saved reference repairs the sent marker and
keeps the original blob; interrupted temporary metadata is removed. The lookup
uses the normal PostgreSQL `DataContext`. A lookup error returns 503 and retains
the old files. Unreferenced abandoned uploads still expire. The app map records
this recovery and retry behavior.

The same SIGKILL/expiry/upload sequence now passes: both document blobs retain
exact source bytes, both sent markers are repaired, no interrupted temporary
metadata remains in their folders, and a fresh chat turn replays and reads both
saved documents. The expiry step is a synthetic timestamp advance, not a claim
of waiting through a real 24-hour outage. This closes the F38 database-commit to
sent-marker crash window in that stated scope; it does not establish a single
filesystem/database transaction or every possible power-loss point.

## Installed-client crossing

Copied F41's runners into F45 scratch and used checked copies of the F14
server/client disks with their configured management MACs. The sealed guests
used preloaded images, offline export, resynchronized clocks and the memory
guard. Both task-owned guests were shut down after each run.

The retained installed PWA launches standalone before and after the real
clean export/import move in the same browser profile and origin. The worker
changes from version 0 to 1 and an authenticated Rust read succeeds. The move
interrupts a document upload at 114,688 of 2,097,152 bytes with a connection reset
and visible failed chips. Offline upload controls fail for both document types.
Retrying both uploads returns 201; server-vault SHA-256 values match their exact
selected bytes:

| Document                | SHA-256                                                            |
| ----------------------- | ------------------------------------------------------------------ |
| PDF (2 MiB)             | `b54d23baac316a364e13597c9f264940dc19e006ab768065d2b651840656fb20` |
| DOCX (valid padded ZIP) | `c84c34f1ce7bbce2e7bace318fff1512f600a5281b730aedce22128e0e6a7c5b` |

**Still open:** the installed-client send/read/replay assertion times out before
the initial document-read reply, so the complete installed-document row is not
closed. The first run seeded a runner account file that server synchronization
replaces; a second clean run used an explicit synthetic-agent configuration,
but the same initial-reply assertion timed out after 45 seconds. No third guest
cycle was attempted. The exact cause of the second timeout remains unproven.
The document retry hashes and offline controls above passed in that second run;
they do not establish saved replay. Its later draft-loss/restore controls and
Herdr installed-window screenshot stage were not reached.

The synthetic agent configuration uses a fixture wrapper around the retained
real runner binary. This does not qualify normal provider setup, interactive
sign-in or external models. The rebuilt server and unchanged retained compiled
UI are the same artifacts as the passing host gate; the complete installer was
not rebuilt.

## Checks

- `pnpm test:rust-phase8-rehearsal-unit`: 65 passed.
- Rust attachment suite: 24 passed, one existing private worker entry ignored.
- Rust server suite: 121 passed, three existing database-dependent tests ignored.
- App-map integrity: 23 passed.
- Scoped ESLint, direct gate TypeScript check, root TypeScript check, formatting
  and file-size checks are retained in task scratch.
- Normal live gate passes; missing-replay-metadata control fails as expected.
- Crash fixture fails before the repair and passes after it.

## Reproduce the host gate

From `~/Jarv1s`, use an isolated task-owned scratch folder and the compiled
server/web distribution. As in F41, place the existing `moss-network`,
`moss-runner` and `moss-tool-gateway` helpers under `target/debug`.

```sh
export CARGO_TARGET_DIR="$F45_SCRATCH/target"
export RUSTUP_HOME="$HOME/.rustup"
export JARVIS_GATE_DIR="$F45_SCRATCH/gate-state"
export CHAT_ATTACHMENTS_DIST="$F45_SCRATCH/dist"
export CHAT_ATTACHMENTS_OUT="$F45_SCRATCH/live"
export CHAT_ATTACHMENTS_HERDR=1
scripts/run-gate.sh start --gate test:rust-chat-attachments-live --no-sweep
scripts/run-gate.sh wait --follow
```

Set `CHAT_ATTACHMENTS_REPLAY_CONTROL=1` in a fresh gate run to observe the
expected missing-manifest failure. The crash harness and preload source remain
in F45 scratch alongside before/after receipts and screenshots, outside commits.
The library interposes `write`, stops once before a buffer containing `sentAt`,
and signals its private marker file; the harness verifies the committed row,
kills the stopped process, restarts storage and triggers expired-upload cleanup.

## Review limits

The first fresh Claude review found no blockers or majors. Its seven minor
findings remain below the required fix bar:

- Corrupt referenced metadata or mismatched blob size blocks later uploads with 503. Retaining the saved bytes is intentional; disk-corruption repair remains open.
- The saved-reference query follows row security, including shared threads,
  without an additional owner predicate. The UUID must also exist in the caller's
  own vault. An explicit owner predicate remains a possible tightening.
- Each expired folder needs a database round trip under the store mutex. This
  favors preserving data over upload throughput during database trouble.
- A temporary-file removal error can fail the current upload after removing an
  abandoned blob. The next upload retries that cleanup; saved bytes are retained.
- Saved files interrupted before their sent marker count toward the pending cap
  until the existing 24-hour expiry triggers repair.
- The crash shim and harness stay in task scratch as requested by the brief.
  The proof artifact preserves the failing and passing receipts and source.
- The live runner fixture leaves a small number of parent log descriptors open
  until its short-lived process exits. This does not affect the running app.

## Not proven

- Installed-client initial document reads and saved replay: the guest reply assertion timed out; retry bytes and offline controls passed.
- Every filesystem/database crash point, power failure or actual 24-hour outage.
- External models, personal data, other platforms or a rebuilt complete installer.
- Remaining row 7 work, including the separate F44 recovery lane.
