# F81: packaged Linux attachment and parser workers

JS-639, 2026-12-13. **Pass in sealed Linux fixture scope on F77's exact Debian package.**
The cross-platform packaged-worker ledger row stays open: Windows belongs to **JS-638** and
Mac to **Ben**. Neither platform was attempted here. Row 7 stays **Partly**; counts do not change.

## Exact package and running worker

Used [F77's final installer](2026-12-12-phase8-final-installer-f77.md), built from
`b55775175152d6f710dbcb24ff1662336f03ea0a`. No binaries were rebuilt or patched for F81.

- Package: `moss-launcher_7.0.0_amd64.deb`, 53,783,990 bytes.
- Package SHA-256: `e926633fa2e2a01067cd938093ff3bc401fefed67aa6dac32e34f398c9c58d6f`.
- Installed program root: `<GUEST_HOME>/.local/lib/moss/versions/7.0.0/`.
- All **2,068** manifest-listed installed payload files match the package seed, before and after
  the attachment checks. The guest's received package digest matches F77's retained package.

| Program under that root | SHA-256                                                            |
| ----------------------- | ------------------------------------------------------------------ |
| `moss-server`           | `19ba48809c049ab41f619c1f9232fa893ca30a485db942f24d31dc25a1bf5d91` |
| `moss-runner`           | `b2229c2f4e80f130bb8e0cbac803521654f5a375f08fc3b2ca83b43b20ce62e5` |
| `moss-tool-gateway`     | `23dd96031e967ce83de3b265d76b4aa8ff0c4a060d20c21169e7edae14160919` |

The parser is a short-lived copy of **the packaged server**, invoked with
`--attachment-parser sniff-docx`, `pdf` or `docx`; it is not a separate unpackaged helper.
The probe follows the server's thread child lists and reads each observed child's
`/proc/<pid>/exe` path and bytes. Observed admission worker 3506, rejected-admission worker 3510,
deadline worker 3517, PDF worker 5609 and DOCX worker 5971 all resolve to the installed
`moss-server` path and digest above. PDF and DOCX workers were observed during real tool reads
through the server. Live server/runner identities and the fixture agent's live gateway identity
also match the package. This attributes the exercised work to package bytes, rather than merely
hashing a staged binary that might not have run.

## Fresh guest and fixture setup

Copied both F14 disks and its guest key into F81's task-owned scratch using
`cp --reflink=auto --sparse=always`. Both copies passed byte comparison and `qemu-img check`
before boot. Only the copied server guest was booted, with its existing management MAC and a
restricted network. The originals were never booted. Startup clearance recorded zero other
running guests and 32.77 GiB available. A 12 GiB memory guard stayed active; clocks were
synchronized, and outbound probes failed before and after the proof.

Installed F77's package offline with `dpkg`, then seeded its user programs. The copied disk
contains an existing synthetic moved instance, not a new production import. No Docker export
or image pull was needed for this task. The native service, database and runner come from the
package. The generated fixture account is the only account changed by the chat setup; no real
provider was contacted.

Two fixture corrections were needed, with no product change:

- Clearing the previous user program tree also removed the copied instance's inventory record.
  The service correctly refused startup. Restored that one missing record from its existing
  binding after checking the exact program root, version and canonical instance. The original
  binding and package executables were unchanged; startup then passed. This is not upgrade or
  instance-adoption qualification.
- The first chat run completed all four reads, then its byte-check driver assumed the vault
  lived directly under the instance. The installed module configuration supplies its actual
  data root. Corrected the locator to use that root and resumed against the same saved turn;
  all four stored-byte checks and the subsequent restart/replay controls passed.

The local synthetic agent speaks the real runner protocol and calls `chat_readAttachment`
through the packaged MCP gateway. It checks known fixture text and PNG bytes in actual tool
results. It lives in the instance's agent-program folder; no packaged program was replaced.
This qualifies a local fixture model, not external model quality or sign-in.

## Admission and deadline controls

| Real packaged path                                           | Observed result                                                      |
| ------------------------------------------------------------ | -------------------------------------------------------------------- |
| Valid Word fixture admission                                 | HTTP 201; `sniff-docx` worker observed; 0.686 seconds                |
| Compressed Word fixture declaring a 64 MiB XML entry         | HTTP 415; packaged `sniff-docx` worker observed; 0.274 seconds       |
| Suspend a real parser child and leave its parent running     | HTTP 415 after 5.035 seconds; the stopped child is killed and reaped |
| Suspend both the parser child and its parent for 6.2 seconds | Child still present while parent is suspended; total 6.511 seconds   |
| Resume the parent in that deadline control                   | Parent kills/reaps the child and returns HTTP 415                    |
| Repeat valid admission with no suspension                    | HTTP 201; 0.076 seconds                                              |

The deadline control deliberately prevents the **parent** from running its timer. The same
six-second completion assertion passes for the child-only suspension and fails for this
parent-suspension control. It isolates enforcement by the parent; it is not a source-code
removal mutation or an exhaustive hostile-document timing test. Suspending the child alone
proves the parent can terminate and reap parser work that cannot finish by itself.

The acceptance oracle expecting HTTP 201 exits **1** on the rejected Word fixture; the deadline
oracle expecting completion before six seconds exits **1** on the parent-suspension receipt.
Both negative-control failures are retained as real command output. The package's ordinary
valid input and child-only deadline checks pass. Host preflight on the same server bytes also
passed PDF/DOCX extraction and refused the oversized Word fixture before the VM controls.

## Parsing, saved bytes and a fresh model session

Four real uploads returned HTTP 201. The initial model turn reads PDF and DOCX extracted text,
plain text, and the image result through the actual attachment tool. Image and text handling
use the normal server reader; they do not launch a document parser child.

| Fixture    | Bytes | Expected and stored SHA-256                                        |
| ---------- | ----- | ------------------------------------------------------------------ |
| `f81.pdf`  | 595   | `b1f4f9b13f87269a03c5e55c2e0e1cbbbedaf4c9cfd0211d54d4887f2430dcfe` |
| `f81.docx` | 1,874 | `668a3e1e589b7fa518e2db84991a15304054364c356fc1be296c5f8705bbb204` |
| `f81.txt`  | 22    | `d8795c9703e099e95b19165746dcfb4d59d2b4718eed6b327af9e9465775a42a` |
| `f81.png`  | 68    | `6b1048f8a6d40bac0b2954c18fefa40c4ea7a96120fc2e54b7317c0e43c2bbec` |

One saved PostgreSQL user message holds the four attachment manifests. Every corresponding
vault blob equals its uploaded bytes and has a sent marker. After stopping and restarting
the packaged service, server PID changes from 3233 to 5504 and the model agent from 4481 to 5602. The fresh agent receives saved attachment manifests and makes four new gateway reads.
All four content checks pass; the prompt also contains the saved conversation replay block.

For the replay control, remove only the synthetic owner's saved attachment arrays from message
metadata, retaining blobs and prior replies. Stop/start the service again and send a new turn.
The **new** reply reports no replay and no PDF, DOCX, image or text read. The positive replay
oracle exits **1** on that receipt. Restore the saved arrays, restart again and send another
new turn: replay and all four reads pass. The checks use each new turn's reply, not an old
successful answer. No client/UI persistence qualification is inferred from these API checks.

## Checks, evidence and disposition

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- Scoped Prettier and `git diff --check`: **pass**. The source-size checker could not run
  because this worktree lacks its Node dependencies. It excludes docs; no source files changed.
- Packaged parser preflight, real guest admission/deadline checks, four initial tool reads,
  stored-byte comparisons, fresh-session replay, missing-metadata refusal and restored replay:
  **pass**, including the three intentionally failing positive oracles described above.
- Only this report, the packaged-worker ledger row and its runbook qualification wording change.
  No Rust, JavaScript, TypeScript, app-map or product behavior changes.
- The proof recipe contains the actual sanitized command receipts, process identities and
  negative-control output. Drivers and receipts remain in the task-owned F81 scratch folder
  named in the brief, outside `~/Jarv1s`; F77's retained inputs are preserved.

Proof recipe: **`rust-phase-8-follow-up-f-fa9e`**, titled “Rust phase 8 follow-up F81: packaged
attachment and parser workers on the final Linux installer · Proof”. The task guest is stopped;
its copied disks/key, port reservations and guard are removed or stopped. No Cargo target was
created. Available memory never fell below **15.97 GiB**. F14 and F77 inputs are preserved.

The Linux portion is qualified on F77's exact package. The cross-platform row remains open
pending Windows **JS-638** and **Ben's Mac** proof; overall and row-7 ledger counts are unchanged.
Recommended next: attach those two platform results before closing that row.

## Not proven

- Windows or Mac packaging, parser deadlines, admission or replay.
- Real providers, real accounts, personal documents, model quality or external sign-in.
- New UI/browser crossing, physical clipboard behavior, upgrade/adoption or a fresh move.
- Exhaustive hostile inputs, slow-machine timing, or a new confinement guarantee.
- Full static/live gates, production readiness or approval to move production.
