# Phase 8 part 8: installed-client composer diagnosis (F26)

Task JS-583, following [F22](2026-12-12-phase8-part8-client-crossing-f22.md) and
[F24](2026-12-12-phase8-part8-client-crossing-f24.md).

**Partial: the composer cause is diagnosed and its fixture/driver corrected. The single
clean run reaches real activation, then stops before the installed client's return is
measured. None of the three client-crossing gaps closes; row 7 remains Partly.**

## Cause established before changing the driver

The diagnostic pair stayed running after the failure. The published old app was installed
and launched in standalone mode, using a generated account in an independent copy of the
synthetic server fixture. The real `/api/ai/capability-route/chat` response was HTTP 200
with `available: false`, `reason: "needs-config"` and `model: null`.

The open drawer first contains a disabled textarea during its chat recheck. When the
no-model answer arrives, it replaces the empty input with “Connect a provider”. The drawer
remains mounted, the route stays `/today`, and no page error or worker-controller change
accompanies the replacement. This is the intended no-provider state, not a drawer-close
or reload bug. The fixture account never configured a chat model.

Evidence retained in task-owned scratch includes the cropped drawer screenshot, DOM dump,
console/navigation/mutation events and `cause-control.json`. The unchanged F24
`fillSavedDraft` helper fails on this actual installed app with `locator.fill: Timeout
5000ms exceeded`: its trace resolves the disabled input, waits for it to become editable,
then records its detachment. A bounded reopen leaves the same open drawer and no textarea.

A fast fill can win the race: the first instrumented fill saved a real browser draft before
the query completed, and the nonempty draft kept its textarea after “Not connected” appeared.
That explains why increasing waits or reopening sometimes appeared to help. It does not
prepare an account with a usable model.

Current main source agrees: `useChatRoute` rechecks on opening; `Composer` replaces an empty
input when `noModelAvailable && !hasUnsentContent`. The existing host drawer suite passes
8 tests, including the no-model replacement and started-draft preservation cases. Worktree
React tests needed the existing web and UI workspace dependencies linked as well as root
dependencies; the first two dependency-resolution attempts ran no tests.

## Driver correction and host control

Installation now configures a synthetic provider/model through the real old-app API when
no chat route exists. Its credential is synthetic and unused; no chat turn is sent. Draft
entry checks the real route before touching the textarea, so a fast fill cannot mask
missing fixture setup. Disabling that model returns `needs-config` and the corrected
helper refuses before filling; enabling it makes the same installed app save a visible,
stable draft. Cropped before/after screenshots and `model-control.json` retain this pair.
No product behavior or app-map declaration changed.

The dependency-free regression reproduces the false positive: the old helper accepts a
fast fill despite a no-model answer, so the new rejection assertion fails. With the
readiness check it passes. Worker digest fetches also bypass the service worker cache;
replacement additionally requires a changed activated Chromium worker version identifier.
A changed origin script alone cannot satisfy that check.

## Single clean crossing

Fresh independent server and client copies were booted after diagnosis. The installed old
app saved the real unsent draft, the separate plain-HTTP profile saved its own draft, and
the old attachment route returned HTTP 201. The old-shell offline control observed neither
the Rust DOM nor an authenticated read. The move was triggered with 180,224 of 2,097,152
upload bytes forwarded, strictly inside the file. Export, fence verification, import check, import move and activation all passed. The old
containers and volumes were then removed and the moved account enabled Sharing.

The upload request recorded `net::ERR_CONNECTION_RESET`. A screenshot shows its real
attachment chip marked “failed”, with the saved text still in the old composer. The
driver's `failure_visible` is false because it looks for the different sentence “Upload
failed. Please try again.”; that selector misses the chip. This is retained as a detector
gap, not a successful retry.

The installed client did not reach the post-move relaunch/draft-control checkpoints within
the host's bound: `RuntimeError: stage marker timed out: client-finished`. Its retained screen still shows the old composer. A separate inspection
profile at the identical front origin signs in with HTTP 200, loads `/moss-start.js`, and
reads `/api/me` with HTTP 200. Herdr browser inspection confirms the Rust composer and its
disabled attachment button. That fresh profile has no crossing claim: it does not prove
that the already-installed identity returned, that the original draft crossed, or that the
worker activated. The moved front serves the replacement worker script as HTTP 200
`text/javascript`; serving it alone does not prove client adoption.

The result CLI exits 1 on the retained observations:

```json
{ "draft": false, "installed": false, "upload": false }
```

These are incomplete crossing verdicts, not measured draft loss or a successful upload
failure/retry journey. The host retains its in-flight byte count separately; the browser
never saves its later `bytes_in_flight` assignment because it stops in the return stage.
No second clean crossing or post-failure driver correction is attempted.

## Scope, validation and remaining work

Both diagnostic and clean pairs use independent synthetic F14 disk copies, with generated
accounts and cached images under `PHASE7_DOCKER_OFFLINE=1`. The coordinator cleared the
slot; each pair started with at most one other guest, at least 20 GB available, server
memory 5 GB and client memory 3 GB. Clocks were reset at boot, outbound TCP/DNS probes
failed, and a separate 12 GB memory guard ran throughout. No compilation, tool installation,
production access or live dev database access was needed. Final sealed probes again failed
outbound access; both task guests are confirmed off, and their disposable disks and port
reservations are removed after shutdown.

Local checks:

- `pnpm test:rust-phase8-rehearsal-unit`: 30 tests pass, including the Node handoff suite
  with its new no-model regression (5 Node tests).
- Existing host drawer route/empty-state suite: 8 tests pass.
- Repository ESLint on all four changed JavaScript modules passes.
- Scoped Prettier on changed code/report/README, file-size and whitespace checks pass.
  The runbook retains its existing table spacing to change only the assigned sentence;
  the automatic whole-table formatter is bypassed for that scope-only documentation commit.
- Real installed no-model control fails with the original helper; model-disabled preflight
  fails with the corrected helper; the model-enabled draft is visible, saved and stable.

Not proven:

- The original installed identity reconnecting to Rust or adopting its replacement worker.
- The original draft in the moved composer, a measured post-move loss, or the remove/restore
  storage control. Text remaining in the still-old composer does not establish crossing.
- Upload resumption or a successful full-file retry with matching stored bytes. The old
  failed chip and the separate Rust profile's disabled attachment action leave that gap open.
- Plain-HTTP draft crossing: its before-move save succeeded, but no after-move scheme/storage
  control completed.
- Companion/push crossing, other platforms, real-data migration or production authorization.

The next work is a bounded diagnostic of the installed window's post-switch worker/update
and navigation stage, including its current failed-chip selector. Another clean move is not
justified by this report alone. Runbook row 7 stays **Partly**; only its F22/F24 sentence changes.
