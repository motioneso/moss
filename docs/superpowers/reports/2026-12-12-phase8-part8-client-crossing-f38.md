# F38: Rust chat attachments — partial port and host proof

JS-596. The image/text/JSON upload path is implemented; the installed-client
crossing is **not proven**. This is a partial result under the brief's priority
for the port plus host tests, not closure of runbook row 7.

## What changed

The Rust chat has an enabled paperclip, the existing attachment chip classes,
image paste, uploading/error states, Remove-and-reselect retry, five-file cap,
and attachment-only sends. Failed sends retain pending chips and restore the
saved text draft. The app map describes supported types, errors and retry.

Authenticated `POST /api/chat/attachments` uses the old octet-stream/header
protocol. Images are limited to 5 MiB, text/JSON to 10 MiB. Only complete requests
publish metadata. Bytes and sibling metadata use the existing owner's
`vault/private/<owner>/attachments/<UUID>/{blob,meta.json}` layout through
`VaultContext`; client filenames never form paths. Twenty unsent files are
allowed; uploads lazily remove abandoned unsent files after 24 hours. Sent files
are retained. No new third-party parser was installed.

The host resolves IDs in the acting owner's vault before saving a turn. Saved
messages carry display metadata, while the runner receives only a manifest.
The reserved attachment reader returns bounded searchable text or image media
through the MCP gateway. Image base64 does not become a text prompt. Existing
job enqueue paths receive IDs as before. Conversations containing attachment
metadata require approval for write tools, including after a host restart.

## Proof from this work

All command output is retained under the task's designated scratch directory;
only synthetic owner IDs and generated file bytes were used. No production or
live development database, VM, installed client, or external model was used.

- **Fail first:** the six original attachment tests failed against stubbed
  storage/routes (404/405); after implementation all six passed. The initial
  expanded suite passed eleven tests; the review follow-up adds search coverage.
- **Owner control:** another actor cannot fetch metadata, attach the ID, or read
  the content. Replacing the vault actor with the owner's ID makes the same test
  fail with `(true, true, true)` versus `(false, false, false)`. The check was
  restored and the full suite passes. This exercises actor ownership rather
  than treating an administrator role as permission to read private bytes.
- **Interrupted retry:** a body stream fails after its first chunk. The real
  Axum route publishes no attachment. Retrying the same generated 2 MiB file
  stores exactly the source bytes; its error-body control fails without adding
  an attachment. This is a host route test, not a moved-client crossing.
- **Model hand-off:** a runner-socket test rejects another actor's attachment,
  accepts an attachment-only owner turn, observes a metadata-only initial prompt,
  reads the file through the host tool on demand, and saves display chips.
  Gateway tests check image media conversion and that invalid media never falls
  back to encoded text.
- **Other host checks:** expiry/pending limits, type/magic/size rejection,
  manifest framing, escaped text budgets, Unicode paging, search, and composer
  send eligibility all pass.

## Review follow-up

A subsequent review found quadratic search work: every match counted UTF-16
units from the start of the file. The 10 MiB repeated-text case, searching for
`a` at offset 9,000,000, now has a deterministic scan-work regression. It was
observed failing against the old loop before the fix. The work budget counts
source bytes passed to UTF-16 search counting, with the cursor conversion
charged as a whole-file upper bound; it does not use a wall-clock threshold.
The corrected reader converts the cursor once, searches the remaining suffix,
and advances its UTF-16 count over disjoint spans for at most seven matches.
Unicode cursor alignment, case-insensitive matching, end-of-file and pagination
have additional coverage.

Optional attachment setup now follows the other optional capabilities: missing
or malformed module settings and a vault that cannot open disable attachments
without aborting server startup. A synthetic setup test covers both failures
and successful setup. Attachments can still be unavailable in this mode; no
new availability flag or disabled-button behavior is claimed.

The sent timestamp is now written only after the message save succeeds. The
injected-save-failure regression was observed failing with the old ordering;
it checks that the upload remains unsent and the turn claim is released. The
existing successful runner test also checks that saved uploads become sent.
This is host fault coverage, not a real database transaction or crash-atomicity
proof across the database and vault. Updated rerun evidence is in the task's
proof artifact.

Follow-up rerun: shell/contract/UI suites pass 173 tests (13 attachment,
118 server, 33 contract, eight UI and one card-parity), with the same three
existing server database tests ignored. Vault passes 19 tests (one existing
ignored database test), agents 59, chat-store nine, rehearsal 59 and app-map 23.
Scoped lint, shared typecheck, file-size and formatting checks also pass. No
live database, browser or VM proof was added by these corrections.

## Initial submission checks

- `pnpm test:rust-phase8-rehearsal-unit`: 59 passed.
- `pnpm exec vitest run tests/unit/app-map-integrity.test.ts`: 23 passed.
- Shell workspace tests for `moss-chat-attachments`, `moss-server`,
  `moss-shell-contract`, and `moss-shell-ui`: 169 passed; three existing
  database-dependent server tests ignored. Includes approval-card parity.
- Vault tests: 19 passed; one existing database-dependent test ignored.
- Agents tests: 59 passed across unit and integration suites.
- Chat-store tests: nine passed; these are unit tests, not a database gate.
- Scoped TypeScript lint, shared-package typecheck, Prettier, file-size check,
  and Rust 1.95 formatting pass.

## Not done / Not proven

- PDF and DOCX parity: Rust has no declared parser for the old Node extraction
  behavior. They are explicitly rejected instead of accepting unreadable files.
- Two-guest installed-client crossing, interrupted 2 MiB upload before the move,
  retry after it, stored-byte comparison and offline failing control. F36's
  disabled-button/405 gap has host implementation coverage here; its crossing
  proof remains open. Original F36/F35 runners and disks were not edited or booted.
- Browser proof of the compiled composer, image paste, and visual parity.
- A real server/database persistence and reload gate, or external model/tool
  integration. The socket test uses the in-memory store and a synthetic runner.
- Restoring attachment manifests to a fresh model session from older saved turns;
  display metadata is loaded, but the existing text-only history replay does not
  yet reconstruct these manifests. Attach the file again when a new model session
  needs it.
- Cross-platform packaged artifacts, full static suite, and live database gates.

Recommended next: complete document parsing and history replay, run a real
server/browser gate, then reuse copied F36/F35 runners for the clean crossing.
Do not mark row 7 complete from this host result.
