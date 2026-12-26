# Phase 8 part 8: worker return and client crossing (F30)

Task JS-588, following [F28](2026-12-12-phase8-part8-client-crossing-f28.md).

**Partial: no complete client crossing is claimed.** Worker replacement and
installed relaunch now pass on the real move; the additional authorized
attempt stops at the next driver gap, reloading the sign-in route after a
successful API sign-in. Row 7 remains **Partly**.

## Contract and kept-pair diagnosis

The [phase 8 plan](../plans/2026-12-03-rust-phase8-plan.md), the stale-web-app
row and acceptance rows 5 and 8, requires replacement of the old worker, Rust
pages, visible draft continuity and an interrupted upload retry with matching
stored bytes. The [data and install spec](../specs/2026-11-06-rust-port-data-and-install-rules.md),
Compatibility and cutover, requires safe refresh without losing unsent drafts.
Reaching Rust's sign-in alone cannot satisfy that contract. The current Rust
replacement stays registered for push; the plan's older unregister wording is
not what this implementation does.

F30 copied F28's stopped clean disks into its own scratch folder without
modifying the originals. With coordinator clearance, it booted the two sealed
guests, reset both clocks, reclaimed the saved front port first, and resumed
only the existing activated destination. Sharing was enabled through the
authenticated API. The original installed profile was retained.

The installed launch took 1,020 ms and reached Rust's sign-in in standalone
mode. Its saved draft record remained. Raw DevTools worker-version,
registration and error events were recorded. An update request returned in
4 ms. A measured 90,015 ms wait with the old window open and another 29,999 ms
after closing it showed only the already activated replacement version.
Relaunch took 183 ms and again reached sign-in with the draft record present.

A separate raw DevTools worker-target probe read the actual running worker
through `Debugger.getScriptSource`. Its SHA-256 was
`fa83068dfe8f3e6598aa765c4dd9bfa3da58bfee4d368a1848a7ba47061f8081`,
matching both the served worker and the repository's Rust replacement source
byte for byte. F28's pre-move worker hash was
`be0a99724a9fc50911dac7d5a95f89a06e3125c5dbafd2c22dddd1eb2b2742e5`.
The replacement uses the same `/service-worker.js` path. This rules out a
persistent stalled update or a different script on the restored disks.
A cold restart cannot establish when the original activation finished or
whether F28's original event listener received it. That timing remains unknown.

The current replacement's activation promise clears caches, claims clients,
and waits for every window's `navigate` promise. F28 waits for `activated`
before closing the installed window. A host Chromium reproduction served the actual old and replacement worker
sources. The replacement reached `activating` at 3,501 ms and remained there
through the full 20-second open-window wait. Closing the old window released
activation at 21,192 ms; both page and independent blank-page event streams
recorded the transition. This establishes an activation/window ordering trap
with these worker sources, rather than a justification for a longer sleep.
It is consistent with F28's clean-run stop, but the original run's missing
raw events prevent proving that exact sequence retrospectively.

The driver must allow the old windows to close once a different version at
the original script starts activating, then still require actual activation
before relaunch. Its observation channel must survive closing every app
window. A sign-in-only fallback would weaken the acceptance contract.

Evidence in F30 scratch: `worker-diagnosis.json`, `worker-source.json`,
`f30-relaunch.png`, and the final diagnostic guest seal probes. Both diagnostic
guests were shut down after collection. No client crossing is claimed here.

## Driver correction and host checks

Diagnosis was committed in `d9ff24587` before the driver correction in
`7b184321a`. The driver now keeps its DevTools session on an independent blank
page and records raw worker version, registration and error events with elapsed
times. Once a different version at the original worker script is activating
or activated, it closes every old same-origin app window. It still requires a
different **activated** version before installed relaunch and authentication.
The entire update/close/activation sequence has a 60-second deadline; closing
windows also has its own 15-second bound. Unchanged, unrelated, installing and
unactivated workers cannot satisfy the gate.

The real Chromium regression uses the repository's old and replacement worker
sources. On the same browser reproduction, the original ordering times out
with the new worker still activating; releasing the old windows then allows
activation and a fresh page loads the sign-in document. The blank observer
remains open. This is host lifecycle proof, not a VM crossing or an installed
PWA proof by itself.

Checks from this work:

- `pnpm test:rust-phase8-rehearsal-unit`: 58 tests pass, including the navigation
  suite's ten Node tests. New controls cover window release and refusal when
  the worker remains activating after closure.
- `client-worker.test.mjs` with existing Chromium and a claimed test port:
  one browser test passes, with the original timeout and corrected activation
  in the same reproduction.
- `client-attachments.test.mjs` with `CLIENT_TEST_CHROMIUM`: one real Chromium
  test passes. No browser or tool was installed.
- Client-script ESLint, scoped Prettier check, `pnpm check:file-size`, and
  `git diff --check`: pass.

These are rehearsal changes, with no product behavior or app-map change.

## Setup interruption and explicit additional allowance

The first attempt saved the draft and started the move with 81,920 of
2,097,152 bytes forwarded, but stopped before export. F30's orchestration
changed `CARGO_TARGET_DIR` from the cached artifact location to the task
scratch target without staging the cached exporter there. The export helper
also uses that variable to locate `debug/moss-docker-export`, so it raised
`FileNotFoundError`. No import or activation happened in that attempt. This
was a setup mistake, not a client crossing result.

The coordinator explicitly authorized one additional attempt after this
pre-export stop. Before booting it, F30 staged the already-built project
exporter under its task target, verified on the host that it executes and
matches the cached binary byte for byte, and added guest startup verification
before source setup. The exporter's unsupported `--help` returns its expected
`docker_export_refused` response; the startup check expects that refusal.
No compiler, new tool or package installation was used.

## Authorized crossing: worker gap closed, next return gap exposed

Independent copies of the sealed synthetic base were used for the explicitly
authorized additional attempt. Both clocks were reset; preloaded Docker
images ran with `PHASE7_DOCKER_OFFLINE=1`, and the 12 GB guard remained active.
The old app installed and launched in standalone mode, saved its draft, and
returned HTTP 201 for the baseline upload route. The retained-old-app offline
control rejected Rust DOM and authenticated reads, both false.

The move began with **163,840 of 2,097,152 bytes** forwarded. Real export,
import and activation completed. The upload was interrupted with
`net::ERR_CONNECTION_RESET`, and the actual failed chip was found. Herdr's
browser verified the standalone old window, its typed draft and failed chip,
and captured `herdr-old-draft-and-upload.png` during this attempt.

Raw worker events now show version `0` becoming redundant and version `1`
activating at 70,789 ms from observation start, then version `1` activated at
71,784 ms. Both use `/service-worker.js`. The driver closed the old app windows
and relaunched the installed identity. The same profile and origin remained,
standalone mode was true, and the new active worker hash matched the exact
Rust replacement hash recorded above. `worker_replaced` is true. This closes
the worker activation/relaunch gap on the real moved server.

The next stage stops at a separate driver navigation mistake. The installed
window initially lands on `/sign-in`. The driver signs in through the API
(HTTP 200), then reloads that same URL rather than navigating to the app root.
Its `/api/me` read returns HTTP 200, but the page remains `Sign in · Moss`
at `/sign-in`, without `/moss-start.js` or a `Chat with Moss` button. Herdr's
browser snapshot and `herdr-after-sign-in.png` confirm that visible state.
The subsequent chat-button wait expires; the retained stage is
`authenticated-rust`. This does not establish a lost draft or a product
sign-in failure. The next driver correction must enter the authenticated app
after sign-in before measuring its DOM or chat drawer. No correction or
additional crossing was attempted after this new gap.

The unchanged verdict returns:

```json
{ "draft": false, "installed": false, "upload": false }
```

These are incomplete-proof verdicts. The installed-app verdict still requires
Rust DOM and a launched authenticated app, and neither was observed here.
Draft visibility and its remove/restore control, upload retry, stored-byte
comparison and the post-move upload failing control were not reached.

Current evidence is retained in F30 scratch: `observations.json`,
`worker-events.json`, `f30-crossing-run.log`, the two Herdr screenshots, and
final guest seal probes. The setup-only interruption is kept separately in
`setup-attempt/`. Both guests are shut down after collection. F28's original
kept disks, F30's diagnostic copies and its host target are removed. F30's
latest stopped clean disks remain available for the next diagnosis.

## Not proven

- Complete installed-app crossing into the authenticated Rust app, beyond
  successful worker replacement, standalone relaunch and API sign-in/read.
- Visible old draft continuity, with its remove/restore control.
- Successful upload retry with matching stored bytes and its failing control.
- Plain-HTTP draft crossing, companion, push, other platforms or real data.
- The precise timing of F28's original activation before its cold restart.
