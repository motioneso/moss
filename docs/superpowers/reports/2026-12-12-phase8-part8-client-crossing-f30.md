# Phase 8 part 8: worker return and client crossing (F30)

Task JS-588, following [F28](2026-12-12-phase8-part8-client-crossing-f28.md).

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
