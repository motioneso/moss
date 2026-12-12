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

## F42 addendum — documents and saved-turn replay (JS-599)

F42 supersedes the PDF/DOCX and historical-manifest gaps above. The composer
and attachment routes accept PDF and DOCX with the old MIME types and 10 MiB
document limit; existing image limits stay at 5 MiB. PDF signature and DOCX
ZIP/`word/document.xml` checks precede storage. Extraction is lazy, through the
same owner-scoped attachment reader. Malformed documents return the old explicit
PDF/DOCX extraction-failure note. Paging/search retain UTF-16 offsets and the
existing response limits. Chat can page beyond 15,000 characters: the old
15,000-character cap belongs to module reads, not chat's full-content reader.

The new free parser dependencies are `pdf-extract` 0.12.1, `zip` 7.4.0 and
`quick-xml` 0.42.0. Parsing runs in a short-lived copy of the server, before
configuration, logging or the async runtime starts. Bytes travel only through
private pipes; argv and environment contain no document bytes or account
credentials. Stderr is discarded and Unix core dumps are disabled. The parent
kills and reaps a worker after five seconds. Admission rejects over 4,096 ZIP
entries and Word XML declaring more than 32 MiB; reads also enforce that inflated
limit. PDFs over 200 pages are refused. Extracted text stops at 4 MiB with an
explicit truncation note. Linux workers also cap address space at 512 MiB.
These are additional hostile-input bounds, not a claim of byte-identical text
layout between parser libraries.

Saved user turns now restore attachment manifests when a fresh model session
replays the seed, summary and uncovered turns. Assistant metadata and withheld
meeting bodies do not produce manifests. Replay validates IDs, MIME types, size
and count, defuses untrusted framing, and counts generated manifests in replay
and condensation budgets. Current user text is sanitized before trusted replay
blocks are appended. History itself contains no raw attachment bytes.

The reviewed byte path is upload → actor-scoped `VaultContext` blob → the same
owner reader → bounded document worker → bounded tool result. The worker does
not write a plaintext extraction cache. Saved message metadata and replay prompts
carry IDs, names, MIME types and sizes. Existing summary, embedding and fact-job
enqueues continue to carry identifiers, rather than document bytes. Reading
attachment content is still an explicit tool action; a replay manifest is not
authority to read another owner's vault. Write-tool approval still applies to
conversations containing saved attachments. No new byte-logging path was added.

Proof from this work:

- Before implementation, PDF/DOCX store tests and the composer acceptance test
  failed; renderer and real runner-socket replay tests also failed without
  restored manifests.
- With page, ZIP-expansion and deadline guards removed temporarily, all three
  corresponding safety regressions failed. Guards were restored; the final
  attachment suite passes 23 tests, with only its private subprocess entry
  ignored. Tests cover real PDF/DOCX text, malformed data, a compressed 64 MiB
  Word entry, a 201-page PDF, worker termination, output truncation, and Unicode
  paging/search beyond 15,000 characters.
- The runner-socket regression starts a fresh session over saved metadata,
  observes metadata-only replay, reads owner content on demand, refuses a foreign
  owner's ID and checks that write tools still require approval.
- The built server executable extracts both real synthetic document fixtures via
  its private parser entry, and rejects the huge and disguised Word fixtures
  with empty output and no diagnostics. It opens no server or database.
- Touched Rust packages pass 162 tests: attachments 23, server 121, chat-store
  nine, UI eight and card parity one. Three existing database-dependent server
  tests and the private parser entry remain ignored.
- Rehearsal unit tests pass 59; app-map integrity tests pass 23. Scoped ESLint,
  shared/root TypeScript checks, Prettier, file-size checks and scoped attachment
  Clippy with warnings denied pass.

Not proven by F42: live PostgreSQL persistence/reload, an external model, browser
visual behavior, cross-platform packaged workers or installed-client crossing.
The saved-history socket test uses the in-memory store with production replay
formatting, and the PostgreSQL query change is covered by compilation and source
review. F41 owns crossing proof; its runners were not changed.
