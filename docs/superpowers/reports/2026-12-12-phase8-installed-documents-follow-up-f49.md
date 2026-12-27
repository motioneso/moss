# F49: installed document reads and replay

JS-606, 2026-12-12. The failure was in the synthetic runner fixture's sign-in
folder. The assigned installed-document crossing row closes with the fresh crossing
and failing controls recorded below. Row 7 remains **Partly**; this is not approval to move
production.

Proof recipe: `rust-phase-8-follow-up-f-ccd8`.

## Cause and host reproduction

F47's exact 2 MiB PDF and DOCX both pass the retained server's
`--attachment-parser` entry on the host, returning their expected extracted
text. The parser path, worker sandbox limits and five-second budget did not
need changing.

The real runner reproduces the interruption without any document. Give it a
disposable home and F47's sibling `document-signin` folder under that home:
the turn emits the generic agent error, and the runner records `person-home`.
The same check expects a completed turn and exits 1. Change only the sign-in
folder to `runner/accounts/<owner>/signin`, keeping `person_home: false`:
the same check completes and exits 0. The host scratch used by F45 sat outside
the person's home; the installed guest fixture sat beneath it. The existing
runner refuses the latter sibling layout before launching the agent.

The repair adds `document_agent_account` to the shared rehearsal preparation
helper and uses it in the copied installed runner. Two preparation tests first
failed, then passed with the helper. The host attachment gate now also keeps
its sign-in inside the account tree and recreates it after deleting transient
runner state. No production Rust behavior, parser deadline or app-map capability
changed; this is fixture repair.

## Fresh installed crossing

F47's runners were copied into F49 scratch, leaving the originals untouched.
The first independently checked F14 copy pair exposed the known imported
synthetic API provider precedence. Revoking that disposable provider allowed
both installed reads and replay to complete. Its metadata control then found a
harness race: service-start returns before HTTPS is ready. That run was stopped.

A second pair was copied again from F14 and checked before boot. The corrected
fixture revokes only the moved synthetic owner's imported provider before
letting the browser continue, uses the account-owned sign-in, and waits for
HTTP 200 after each service restart. Its restored-replay assertion requires a
new matching reply, so an older saved reply cannot satisfy it.

The final clean crossing completes both initial document reads, saved replay
after stopping and restarting the service and real runner, the missing-metadata
control, and restored replay. The same installed profile and origin launch
standalone before and after the move; the worker changes from version
0 to 1.
The move interrupts the PDF upload after **81,920 of
2,097,152 bytes**. Both document types show failed upload chips and
fail their offline retry controls. Online retries return 201, and stored vault
bytes match the selected files:

| Document | Expected and stored SHA-256                                        |
| -------- | ------------------------------------------------------------------ |
| PDF      | `d5e73245bb551457fcaa6008d2df3c7c752a95a03a03193eefc72a067472f3db` |
| DOCX     | `c84c34f1ce7bbce2e7bace318fff1512f600a5281b730aedce22128e0e6a7c5b` |

The first visible reply is `Document replay: no. PDF read: yes. Word read: yes.`
After a fresh service/runner start, the saved-turn reply is
`Document replay: yes. PDF read: yes. Word read: yes.` Removing only the saved
attachment arrays from the disposable database, retaining the blobs and prior
replies, makes a fresh turn say `Document replay: no. PDF read: no. Word read: no.`
Restoring those arrays and restarting produces a new successful replay reply.
The same run also completes the inherited draft loss/restore checks; no additional
ledger row is closed from those ancillary observations.

The installed window was checked with `herdr-browser` snapshots and screenshots.
The synthetic agent uses the real stream protocol and real MCP gateway; each
positive reply requires the expected text from the production attachment
reader. No tool or HTTP response was replaced. This qualifies the explicit
synthetic-agent setup, not an external model or normal provider sign-in.

The server and compiled UI are the retained F45 artifacts used by F47. Their
guest hashes are checked against the staged copies. No complete installer was
rebuilt. Guests retain their configured management MACs, use preloaded Docker
images and offline export, resynchronize clocks, pass seal checks and keep the
12 GB guard. Production and the live development database were untouched.

## Checks and disposition

- `pnpm test:rust-phase8-rehearsal-unit`: 67 passed.
- Rust runner unit tests (`runner::tests::`): 13 passed, including the existing
  person-home refusal checks. No Rust source was changed.
- The real PostgreSQL/compiled-browser attachment gate passes using its own
  disposable database through `scripts/run-gate.sh`.
- Scoped ESLint, TypeScript, formatting, file-size and diff checks pass.
- Both task-owned guests and the browser transport are stopped, task-owned ports
  released, and target folders removed at handoff.

One row closes: **176 tracked, 107 closed, 69 open** overall; **133 tracked,
96 closed, 37 open** for row 7. The runtime subtotal remains **65/68**. The
ledger changes only the installed-document row and its related counts; the
runbook changes only row 7.

## Not proven

- A rebuilt complete installer, external models or personal documents.
- Every slow-machine timing case or a new confinement guarantee.
- Windows, Mac, notifications, News, rollback or other ledger rows.

All scripts, logs, disk checks and receipts remain in the F49 scratch folder
named in the task brief. The proof recipe contains the real before/after output,
installed screenshots, stored-byte comparisons and the missing-metadata result.
