# F69: warn before unfinished chats stay behind

JS-627, 2026-12-12. **Closed: accepted limitation with pre-move warning
(Ben 2026-12-12).** Row 7 stays **Partly**; this is not approval to move production.

## Draft ruling and screen change

Ben's ruling, 2026-12-12:

> warn before the move

The accepted scope is manual preservation, with no draft export/import.
[F62](2026-12-12-phase8-plain-http-draft-f62.md) retains the actual crossing evidence:
unfinished text remains saved at the old HTTP address, while the HTTPS composer
is empty; exact-record planting, removal and restoration controls pass.
F69 does not repeat that move or change draft storage.

The owner's entry is **Move from Docker** on the desktop first-run screen.
The import page now shows this one sentence immediately below its heading,
before its export instructions, file choice and Move action:

> Unsent chat messages stay in the old browser and won't appear here—ask everyone to send or copy them before moving.

The reconciliation result repeats the same warning immediately before
**Activate this Moss**. It uses the existing text style and a semantic note;
no new colors, classes or confirmation mechanism are added.
The desktop app map describes both placements and the manual action.

The [runbook](../plans/2026-12-11-rust-phase8-prod-runbook.md#step-08-preserve-unfinished-chats)
adds Step 0.8 **before G1 and fencing**, while users can still send their text.
The owner tells each user to send or copy unfinished messages from every browser,
profile and device, and waits for their confirmation. Copied text can be pasted
into the new app. The screen alone is not a substitute for that earlier step.

## People index G21 ruling

The coordinator relayed Ben's ruling, 2026-12-12, for JS-617/F60:

> Accept it, the apps match

[F60](2026-12-12-phase8-remaining-scenario-gaps-f60.md#g21--missing-provider-person-indexing)
verified that both apps return without indexing when no person-signal provider
is registered. The ruling accepts that matching no-op. It does not commission a
provider or claim a saved person search row or removal-control pass.

F60 left **G21 as the only gap** among all 71 scenario dispositions. F69 therefore
closes both `people:person-index` and **Each required legacy scenario beyond
runtime aliases** by acceptance. Current scenario dispositions are **68 Proven,
3 Accepted incomplete, 0 Gaps**. Runtime coverage remains **65/68 proven**, plus
**1 accepted matching no-op and 2 incomplete**. The other accepted incompletes
and F57/F59/F60 release/debug, manual-trigger and final-package limits remain.

## Unsigned Windows ship ruling

The coordinator relayed Ben's ruling, 2026-12-12, for JS-623/F40:

> Yes, ship unsigned

The decision followed the clean manual install with protection enabled, Edge's
**Keep anyway** warning and the unexplained F23 detections recorded in
[F40](2026-12-12-phase8-f40-windows-manual-install.md).
F69 closes **Unsigned installer Defender ship finding** as a **Ben ship decision**.
It does not explain or dismiss the historical detections. The separate original
F23 event-history and detection-discrepancy rows are untouched and remain open.
Runbook row 5 records this acceptance; other Windows qualifications remain open.

## Ledger changes

Only the four authorized item rows above, their current summaries and counts
change in [F43](2026-12-12-phase8-row7-ledger-f43.md). Counts were recomputed from
all 177 item rows:

| Area                        | Tracked | Closed | Not needed | Open |
| --------------------------- | ------: | -----: | ---------: | ---: |
| Jobs                        |      68 |     66 |          0 |    2 |
| Recovery and coverage       |      23 |     16 |          3 |    4 |
| Clients and attachments     |      25 |     16 |          0 |    9 |
| Additional proof limits     |      17 |     10 |          1 |    6 |
| Row 7 subtotal              |     133 |    108 |          4 |   21 |
| Windows                     |      38 |     28 |          0 |   10 |
| Ben-only adjacent readiness |       6 |      0 |          0 |    6 |
| Overall                     |     177 |    136 |          4 |   37 |

Four open rows become closed by owner acceptance, not new successful runtime
effects. Runbook rows 5 and 7 carry the updated current totals. Historical
reports retain their dated observations and counts.

## Tests and real-screen proof

Herdr artifact **`rust-phase-8-follow-up-f-b724`**, titled **Rust phase 8 follow-up
F69: warn before the move that unfinished chat drafts stay behind · Proof**, has
the real before/after pictures, phone light/dark Sage captures, browser assertions
and command output. No picture stages a result or mocks an import response.

The local `moss-app` **import-dev** example was built twice from this worktree:
once before the warning and once after it. Its real HTTPS transport and import
flow supplied the screen. Shipped styles were assembled with the repository's
asset builder. The browser accepted the task-local certificate warning for this
proof; certificate trust is not qualified. A fresh task data folder was required
for the second launch because the example refuses to replace an existing local
certificate folder. No VM or database was needed.

The same DOM test failed in all three cases before the change and passed after:
initial file choice, checked Move, and Activate. It executes the shipped screen
scripts with the actual renderer and checks the warning precedes the relevant
enabled action. The live browser separately observed the visible warning before
export and after returning through the first-run **Move from Docker** button.
An initial entry assertion ran before the transport completed; waiting for the
warning corrected that timing. Only the completed observation is counted.

| Check                                           | Result                                                                                                                                  |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Focused Vitest: warning and app-map integrity   | **26 pass**, exit 0; before the change all 3 warning cases failed, exit 1                                                               |
| ESLint, changed JS/TS and new test              | **Pass**, exit 0                                                                                                                        |
| Prettier, changed JS/TS and new test            | **Pass**, exit 0                                                                                                                        |
| `moss-app` library tests, Rust 1.95.0           | **24 pass, 2 ignored** display tests, exit 0                                                                                            |
| `pnpm test:rust-phase8-rehearsal-unit`          | **78 pass**, exit 0                                                                                                                     |
| Clippy, `moss-app --all-targets`, Rust 1.95.0   | **Completes**, exit 0, with existing warnings below                                                                                     |
| Strict Clippy with `-D warnings`                | **Fails**, exit 101: unchanged `ports.rs` and `main.rs` have items after test modules; unchanged `notifier.rs` has a unit-value binding |
| `cargo +1.95.0 fmt -p moss-app -- --check`      | **Fails**, exit 1: existing formatting drift in unchanged `docker_import.rs` and `examples/import-dev.rs`                               |
| Root TypeScript check                           | **Pass**, exit 0, after linking all declared workspace dependency folders                                                               |
| File-size and UI-class checks                   | **Pass**, exit 0                                                                                                                        |
| Ledger arithmetic and authorized-row diff audit | **Pass**: 177/136/4/37; only the four item rows change                                                                                  |

No Rust source changed. The five Rust files named by the broader formatting and
strict-Clippy failures were byte-compared with the original task commit and
match it; hashes are in the artifact. All cargo checks used a task-owned target
under scratch, the full 1.95.0 toolchain, `nice -n 10` and four build jobs, after
the zero-cargo and available-memory checks. Existing declared dependencies were
linked from the main checkout for local checks; no tools or packages were installed.

Not proven: automatic draft recovery; a new complete export/move/activation;
an activation-screen browser screenshot (covered by the DOM test); real-user
data; final installer qualification; a new People indexing effect; the cause of
F23 detections; a clean broader Rust gate baseline; production readiness.

Task servers and browser will be stopped, port released, temporary dependency
links removed and the task cargo target deleted before handoff. Proof files
remain outside the repository in scratch and the published artifact.
