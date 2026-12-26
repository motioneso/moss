# Phase 8 part 8: installed-client return diagnosis (F28)

Task JS-586, following [F26](2026-12-12-phase8-part8-client-crossing-f26.md).

**Partial: no client crossing is claimed.** The diagnostic cause below was committed
before changing the return driver (`c027cc74c`, `fb90a740c`). The single clean crossing
then stops at the new bounded replacement-worker activation wait, before relaunch.
Row 7 remains **Partly**.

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

Recovery uses the actual task destination under the import UI's private data folder,
and the original client profile. An initial recovery probe incorrectly selected an
inherited base instance; its port collision and authentication failures are excluded
from the task's evidence. The actual task destination is also marked active. Its TLS
certificate and private key were empty after the forced shutdown; the fixture-only
certificates were regenerated using the project's existing OpenSSL command. The moved
account then signed in successfully and enabled Sharing through the authenticated API.
No new source fixture or repeat move was needed.

## Return cause established before driver changes

On the kept profile, the unchanged installed-launch helper completes in 470 ms and
lands on Rust's sign-in screen in standalone mode. The original worker update completes
in 818 ms. The immediate `goto(origin)` that follows does not complete within the
separate 15-second diagnostic bound (`diagnostic-relaunch-diagnosis.json`). DevTools page
enable, frame-tree and runtime requests also exceed separate five-second bounds;
`raw-cdp.json` retains those timeout responses and the worker lifecycle events, while
`raw-cdp.mjs` defines each five-second probe deadline. Chromium reports the old worker
redundant and the replacement version activated.
The server front remains responsive. This is an in-window return/navigation stall, not
a slow PWA launch or absence of the replacement worker.

The source driver repeatedly updates and navigates that same window before reaching
its close/relaunch checkpoint. Its update evaluation has no deadline; each navigation
can spend 45 seconds, up to 30 times, while the host's post-move window is much shorter.
It also requires the authenticated Rust app's `/moss-start.js` before reauthentication:
the real signed-out Rust screen has no such script. The driver therefore waits in the
wrong stage and can exhaust the host bound before attempting relaunch. Its `rust_dom`
observation is likewise taken before sign-in. The exact Chromium internals behind the
unresponsive renderer are not established by these measurements.

A same-profile countercheck closes the stalled window and restarts that browser using
the original persistent profile. Direct installed launch completes in 331 ms, sign-in
returns HTTP 200, and the resulting standalone window has the Rust app script and an
HTTP 200 `/api/me` read. The original profile nonce and saved old draft record remain.
A fresh browser profile is not used for this countercheck. This supports removing the
pre-relaunch navigation loop, waiting for actual worker activation and measuring the
Rust app only after sign-in. It does not establish visible draft continuity.

## Driver correction and host checks

The return driver now asks Chromium to update the existing registration, waits at most
15 seconds for a different activated version of the same worker script, closes the old
installed window and relaunches its installed identity. It no longer navigates that
window during worker replacement or waits for the authenticated app before signing in.
It requires HTTP 200 sign-in and measures the Rust app afterward. Stage observations
are saved before each return step so an early failure identifies the exact gap.

The failed-chip locator requires the observed pending-attachment container, error
class, exact file name and visible `failed` state. The host Chromium regression fails
with the original tooltip-text detector and passes with the replacement; unrelated
names, non-failed metadata, a missing error class and a hidden row are rejected.

Checks from this work:

- `pnpm test:rust-phase8-rehearsal-unit`: 58 tests pass, including the navigation
  sub-suite's eight Node tests. Activation controls reject unchanged, unactivated and
  unrelated workers; an unresponsive update is bounded; relaunch precedes authentication.
- `node --test rust-spike/cutover/rehearsal/client-attachments.test.mjs`: one real host
  Chromium test passes using an already cached executable. The identical test with the
  original selector fails (`false !== true`). No browser was installed.
- `pnpm exec eslint rust-spike/cutover/rehearsal/client-*.mjs`: passes.
- `pnpm check:file-size` and `git diff --check`: pass.

These are rehearsal driver changes, with no product behavior or app-map change.

## Single clean crossing: stopped at a new gap

After the diagnostic pair was shut down, F28 created independent clean copies of the
sealed synthetic base. The published source used preloaded Docker images with
`PHASE7_DOCKER_OFFLINE=1`; no compiler or tool installation ran. Both guest clocks
were reset, and external TCP and DNS probes failed before and after the crossing.
The 12 GB memory guard stayed active. This was one clean attempt, with no rerun.

The old app installed and launched in standalone mode. It saved the synthetic draft,
and the plain-HTTP profile also saved its separate draft before the move. The real
upload route returned HTTP 201 in its baseline check. The retained-old-app offline
control rejected Rust DOM and authenticated reads, both false.

The move began with **163,840 of 2,097,152 bytes** forwarded. Export, import and real
activation completed, and the front switched to the Rust HTTPS upstream. The upload
failed with `net::ERR_CONNECTION_RESET`; the corrected selector found the real failed
chip (`failure_visible: true`) and saved its screenshot. That closes the selector gap,
not upload continuity.

The update request returned, but the driver did not observe a different activated
version at the original worker script within its 15-second deadline. It stopped with
`Replacement worker activation timed out`, with `return_stage: worker-activation`.
It never entered `installed-relaunch`. The retained observations do not distinguish a
late activation from a stalled update or a missing worker event; no stronger cause is
claimed. This differs from the diagnostic pair, where activation was observed and the
subsequent old-window navigation stalled. Increasing the deadline or changing the
activation strategy was not tried after this new failure.

The unchanged host verdict returns:

```json
{ "draft": false, "installed": false, "upload": false }
```

Those are incomplete-proof verdicts. They do not establish that the draft was lost or
that the moved app cannot launch. No post-move sign-in, visible draft observation,
draft remove/restore control, upload retry or upload failing control ran in this clean
attempt. The next work is to inspect worker lifecycle events on this saved pair and
establish the activation/return gap before another clean crossing.

Both guests were shut down after collecting the current observations and final seal
probes. Evidence is in the task's F28 scratch folder and its named proof artifact.

## Not proven

- An uninterrupted clean crossing with app, draft and upload controls.
- Draft survival or measured loss, with its remove/restore control.
- A successful full-file upload retry and matching stored bytes, with a failing control.
- Plain-HTTP draft crossing, companion, push, other platforms or real-data migration.
