# Phase 8 part 8: installed-client return diagnosis (F28)

Task JS-586, following [F26](2026-12-12-phase8-part8-client-crossing-f26.md).

**Diagnostic checkpoint: no client crossing is claimed.** The return driver remains
unchanged while the saved diagnostic pair is investigated. Row 7 remains **Partly**.

## Failed-chip cause established before driver changes

Herdr browser inspection of the installed published app found the selected file inside
`[aria-label="Pending attachments"]`, with class `chatd-attach__chip is-error`. Its
`.chatd-attach__name` contains the file name and `.chatd-attach__meta` visibly says
`failed`. The sentence `Upload failed. Please try again.` is the chip's `title`, not its
visible text. F26's exact-text locator consequently misses the real error state.

A host Chromium reproduction uses the observed chip markup, retaining its classes,
name, state, tooltip and remove button while omitting unrelated SVG decoration. The
original exact-text detector returns false. A candidate scoped to the failed chip,
exact file name and visible `failed` state returns true. It rejects another file name
and rejects the same chip after its error class is removed. This is host selector
proof, not a successful post-move upload retry.

## Kept-pair interruption

F26's disposable disks had already been deleted. F28 copied its retained scripts and
results without modifying them, then created one diagnostic pair from the same sealed
synthetic base. The original driver was instrumented with stage markers without
changing its return semantics. It saved the draft, started the real upload and triggered
the move with 131,072 of 2,097,152 bytes forwarded.

The box's 12 GB guard shut both guests down during import. On the same saved disks,
the imported destination is marked `active` and the old source containers are gone,
but the host never reached its after-activation marker. Several recent scratch writes,
including the recovery-words file and destination marker, are empty after the forced
shutdown. A saved-archive resume refuses `app_import_wrong_key` because no words remain.
That refusal is a diagnostic interruption, not evidence about client continuity.

Recovery therefore uses the existing active destination and original client profile;
it does not create another source fixture or repeat the move. The restored destination
also has a port collision with the fixture front, so its backend port is restored to
the saved source port before measuring the original profile's relaunch.

## Not proven at this checkpoint

- The cause of F26's return timeout, or the original profile's post-activation relaunch.
- Adoption of the replacement worker, an authenticated Rust read, or app continuity.
- Draft survival or measured loss, with its remove/restore control.
- A successful full-file upload retry and matching stored bytes, with a failing control.
- Plain-HTTP draft crossing, companion, push, other platforms or real-data migration.
