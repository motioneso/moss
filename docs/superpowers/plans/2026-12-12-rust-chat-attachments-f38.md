# F38: port chat attachments before the upload crossing

Task JS-596. This carries existing behavior into the Rust app; the old composer and
its shared CSS are the visual reference. No redesign is proposed.

## Source behavior inspected

- `apps/web/src/chat/attachments.ts` and `composer.tsx`: five files per turn;
  PNG/JPEG/WebP/GIF up to 5 MiB; PDF, DOCX, `text/*` and JSON up to 10 MiB.
  Chips show uploading, failed or the file size and have a Remove button. Send
  waits for uploads. Retry removes a failed chip and selects the same file again;
  the input resets so the same selection fires another change. Image paste works.
  Pending files are not saved across a reload; the saved text draft is separate.
- `packages/chat/src/attachments-routes.ts`: authenticated POST
  `/api/chat/attachments`, octet-stream body, `x-jarvis-mime-type` and a
  percent-encoded `x-jarvis-file-name`. Success is 201 with `{attachment: ...}`.
- `attachments-service.ts`: actual bytes go through the owner's VaultContext into
  `attachments/<server UUID>/blob`, with sibling `meta.json`. No attachment-byte
  database row or queue message is written. The service validates binary magic,
  sanitizes display names, permits 20 unsent uploads and lazily expires them after
  24 hours; sent attachments are retained. DOCX ZIPs must contain
  `word/document.xml`. PDF text extraction uses pdf-parse; DOCX uses mammoth.
- `live-routes.ts`, `live/attachments-manifest.ts`, `attachment-tool.ts`: the
  server resolves IDs in the acting owner's vault before accepting the turn.
  Private chat refuses attachments. The model gets a metadata manifest and reads
  content on demand with `chat.readAttachment`: images as image media, documents
  as extracted text with paging/search. Display metadata, not bytes, accompanies
  the saved user message. Filenames do not become storage paths.

## Rust implementation

1. Keep the same POST protocol. Open the configured instance's `vault/private`
   with `vault::Vaults`; every operation obtains `VaultContext::for_access` from
   authenticated AccessContext. Use the existing UUID/blob/meta layout, so carried
   attachment files remain readable. Do not add a raw filesystem vault path.
2. Bound the whole request and validate before writing. Publish metadata only
   after the complete blob exists. Retain the old pending count/expiry rules and
   serialize uploads around that check. Read and attach operations must both fail
   for another actor, including an administrator. Prove that test fails when the
   owner selection is deliberately bypassed in a scratch-only control.
3. Add IDs to the Rust send contract and display metadata to saved messages.
   Resolve before sending, persist metadata with the question, append only the
   server's manifest to runner text, and expose a host read tool using the same
   owner vault. Preserve write approvals after attachment content enters a chat.
   No bytes in job payloads, diagnostic logs or the initial model prompt. Images
   must reach the model as media, rather than base64 text in a prompt.
4. Enable the existing paperclip, reuse the old chip classes and validation
   limits, support removal/reselection and image paste, block send during upload,
   permit attachment-only turns and keep pending files after a refused send.
   Do not promise reload-persistent pending bytes that the old app never had.
5. Start with failing host tests, then exercise route validation, exact stored
   bytes, owner-only read/attach, model manifest/content, interruption/retry and
   UI state. Update the app map in the implementation commit.

## Explicit session limit

The Rust server currently has neither PDF/DOCX extraction nor a declared Rust
parser dependency. The existing parsers are Node packages. Do not install a new
parser or silently accept documents that cannot be read. This session prioritizes
an independently usable image/text/JSON port and host tests; PDF/DOCX must remain
explicitly unavailable until the parser and packaging path are carried over.
Report any remaining parity gaps rather than declaring the whole port complete.

After host tests pass, copy F36/F35 runners into task scratch, never edit their
originals. If capacity and session scope permit, use copied clean disks for one
installed-client crossing: interrupt a 2 MiB upload before the move, retry through
the Rust UI afterward, compare stored bytes, and observe the offline failure
control. Otherwise leave that crossing explicitly Not proven. Update the F36
follow-up report and row 7 of the production runbook. Run the named rehearsal
unit gate, touched Rust tests and app-map tests. Commit, review with fresh Claude
eyes, fix major findings, publish real proof, push/open the PR and mark ready;
merging remains the person's decision.
