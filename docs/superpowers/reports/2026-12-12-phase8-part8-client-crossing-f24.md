# Phase 8 part 8: installed-client crossing follow-up (F24)

Task JS-580, continuing [F22](2026-12-12-phase8-part8-client-crossing-f22.md).
**Partial: neither clean attempt reached the move. None of the three client crossings is
proven, and runbook row 7 remains Partly. The two-attempt limit is exhausted.**

## Scope and safety

The server and client were independent copies of the F14 synthetic guests, with generated
accounts. F22's drivers were copied into task-owned `js-f24/` scratch; its originals were
not edited. Existing published Docker images, Moss binaries, Node, Playwright and Chromium
were reused. No compile, tool installation, production access or live dev database access
was needed.

The coordinator cleared two guests once no more than one other guest was running and at
least 20 GB was available. Immediately before the first start, one other guest was running
and 25 GB was available. Both attempts kept the 12 GB memory guard. The server and client
used 5 GB and 3 GB respectively. Their restricted-network outbound probes failed before
and after each attempt. Their clocks were resynchronized at boot. The scratch directory
retained an execute-only traversal ACL for the VM account.

The server used preloaded images with `PHASE7_DOCKER_OFFLINE=1`. Each attempt started from
fresh disk copies. Both task guests were shut down after each attempt; both copied disks
were deleted and all four host port reservations released at the end. There are no task
build targets to remove.

## Navigation regression: reproduced and fixed on the host

F22's last failure evaluated the installed app window while its first navigation could
still be replacing the initial document. A real Chromium host fixture reproduced
`page.evaluate: Execution context was destroyed, most likely because of a navigation`
with the old `DOMContentLoaded`-only wait. The same fixture passed when evaluation waited
for the expected app origin, the load event and a complete document.

The reusable `client-navigation.mjs` arms the new-window listener before `PWA.launch` and
waits for that app document. Both clean VM attempts then launched the installed old app in
standalone mode and read its old worker hash without the previous execution-context error.
This proves progress past that driver failure; it does not prove a post-move reconnection.

## Two bounded clean attempts

| Attempt | Retained observation                                                                                    | Where it stopped                                                                                             |
| ------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| 1       | Published old server ready; PWA installation and standalone launch succeeded; old worker hash recorded. | Filling the real composer timed out after its textarea detached. No saved-draft checkpoint arrived.          |
| 2       | Fresh disks; the same installation, standalone launch and worker observation succeeded.                 | After the bounded reopen, filling timed out waiting for the old textarea. No saved-draft checkpoint arrived. |

After attempt 1, a real Chromium host fixture replaced the composer during focus. The old
single-fill path failed the live-input assertion. A bounded reopen helper passed by
checking both the real input value and the saved browser draft record. Its host tests also
refuse a composer that never saves. This recovery **did not resolve the actual old-app
failure in attempt 2**. The retained browser log ends with `locator.fill: Timeout 5000ms
exceeded`, waiting for the message textarea. The cause of that old-app drawer disappearance
is not established by these observations.

The host waits for the saved-draft and in-flight-upload checkpoints before touching the
move trigger. Neither attempt reached those checkpoints, so neither exported, imported or
activated this new source. No third VM attempt was made. There is no new journey screenshot
of a saved draft or a post-move screen to count as proof.

## Reusable code and result checks

The drivers now live under `rust-spike/cutover/rehearsal/`:

- `client-install.mjs` installs the old PWA and creates a browser-profile marker.
- `client-crossing.mjs` measures the installed launch, reads back that marker, types through
  the real composer and selects the real upload file. It preserves incremental observations.
- `client-navigation.mjs` contains the navigation wait and bounded composer reopen.
- `client_crossing.py` preserves F22's fresh certificate data, keyring preparation, source
  retention, port reclamation and Docker project-label checks, and exposes a result CLI.

The private orchestration calls those preparation helpers. Browser certificate errors are
not ignored wholesale: the disposable front uses a fixture key exception. This is not proof
of distributing trusted certificates to clients. The HTTPS front would keep the browser
origin fixed while switching from the old HTTP upstream to the moved HTTPS upstream; that
switch was not reached here.

The result CLI requires the live failing controls as well as positive observations. App
continuity requires a real standalone launch after the move, the same profile and origin,
Rust content, authenticated reading and an active-worker observation with a changed script
hash. A worker-script fetch can still be answered by that worker's cache; this minor review
limitation must be addressed before treating a future digest change as worker-update proof.
No worker-update pass is claimed here. Draft continuity requires
visible text, a failed removed-storage control and restored visible text. Upload success
requires an interrupted request, visible failure, a failed offline control, a full-file UI
retry and matching stored bytes supplied by the host verifier. A small route probe or a
completed observation marker cannot substitute for these checks.

Running the CLI on each attempt's actual retained observations exits 1 and returns:

```json
{ "draft": false, "installed": false, "upload": false }
```

These are missing-evidence verdicts, not measured product-crossing failures.

## Host validation

- `pnpm test:rust-phase8-rehearsal-unit`: 30 tests pass, including the Node navigation and
  composer handoff checks invoked by the Python gate.
- Real Chromium navigation control: old wait fails with execution-context destruction;
  corrected wait passes.
- Real Chromium composer-replacement control: the old live-input assertion fails;
  bounded reopen plus saved-record verification passes on that fixture only.
- Repository ESLint on all added `client-*.mjs` files passes.
- Scoped Prettier and the repository file-size check pass.

Raw drivers, logs, observations and host controls remain in task scratch. The report and
runbook contain no private endpoints, credentials or real user data. No product behavior
or app-map declaration changed.

## Not proven

- The old installed app reconnecting to Rust or replacing its worker after the move.
- A real saved draft appearing in the moved composer, or a measured post-move draft loss.
- An interrupted upload resuming, or visibly failing with a usable full-file retry and
  matching stored bytes. The current Rust source disables attachments, as F22 observed;
  F24 did not reach a post-move browser or retry route to measure that limitation.
- Plain-HTTP draft behavior: neither attempt reached that observation stage. The scheme
  change limitation remains the [Run 1](2026-12-10-phase8-part8-rehearsal-run1.md) observation;
  F24 adds no plain-HTTP draft-loss claim.
- A solution to the actual old-app composer disappearance. The next work must diagnose
  that drawer lifecycle before another VM move attempt.
- Companion/push crossing, other platforms, real-data migration or approval to move production.
