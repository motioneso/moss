# Phase 8 part 8: authenticated installed return and client crossing (F35)

Task JS-592, following [F30](2026-12-12-phase8-part8-client-crossing-f30.md).

## Cause recorded before changing the driver

F35 copied F30's stopped pair into its own private scratch without modifying
F30. With coordinator clearance and the required memory floor, it booted the
same synthetic Linux server and client disks, reset both clocks, verified
sealed networking, and reclaimed the installed front port before resuming
only the already activated destination. A 12 GB memory guard remained active.
The installed browser profile, origin and draft record were retained.

The cause is the rehearsal driver's **reload of `/sign-in` after API sign-in**.
It does not enter the authenticated application. The kept-pair experiment
recorded these observations before any repository driver edit:

- API sign-in returns 200. The original profile has the secure session cookie
  scoped to `/`, and browser-side `/api/me` returns 200.
- Reloading `/sign-in` leaves `Sign in · Moss`, no `/moss-start.js`, and a
  successful authenticated read. The same result occurs with the service
  worker bypassed. The document response comes from the network.
- The worker is activated; its served source hash matches the Rust replacement
  `fa83068dfe8f3e6598aa765c4dd9bfa3da58bfee4d368a1848a7ba47061f8081`.
- Navigating that very same standalone window to `/` loads `/moss-start.js`,
  `/app.js` and `/app_bg.wasm`, each HTTP 200 from the network. The app reaches
  `/today`, exposes the real chat button and still returns `/api/me` 200.
  The profile marker matches and the saved draft record remains present.
- Submitting the real sign-in form in that profile also reaches `/today` with
  Rust DOM and authenticated reads. A normal member sign-in succeeds here.

This rules out the proposed cookie/profile-context, cached sign-in-shell and
missing app-script explanations for the reproduced stop. In current source,
`rust-spike/network/src/web.rs` serves `/sign-in` as a public static document;
`assets/access.js` navigates successful form sign-in to `/today`. Calling its
API directly omits that form navigation. No product sign-in defect was demonstrated
by this F30 symptom. The separate fresh-start blank screen below remains an
unresolved possible product startup bug; no product or app-map change is made.

Evidence from this work is in F35 scratch: `f35-kept-auth.json`,
`f35-kept-sign-in.png`, `f35-kept-root.png`, and `f35-kept-pair.log`.
A separate host routing fixture using the repository's real sign-in HTML and
`access.js` reproduced sign 200/read 200/no app script after reload, and app
DOM after root navigation. That fixture verifies the driver assumption; it
is not a real Rust server or a crossing proof.

## Driver correction and host regression

The diagnosis was committed as `544f7dbaf` before driver correction
`fde0c4c1a`. The driver now performs sign-in in the relaunched page, refuses
non-200 replies, then navigates that same page to the origin root and waits
for the loaded application document before measuring Rust DOM and chat.
Worker replacement, standalone launch, same-profile/origin checks and all
crossing verdict requirements remain in place.

The new host Chromium test uses the repository's real sign-in HTML and
`access.js` with an explicitly synthetic HTTP routing fixture. On the same
browser reproduction, the original API-sign-in/reload sequence leaves
sign-in with read 200 and no app script. The corrected helper enters the app;
the real member form still reaches `/today`. Mutating root navigation back
to reload in a scratch copy makes this test fail (`/sign-in` versus `/`).
Dependency-free tests also reject 401, 403 and 500 without app navigation.
These are driver regressions, not product-server or installed-PWA proof.

Checks from this work so far:

- `pnpm test:rust-phase8-rehearsal-unit`: 59 Python tests pass, including the
  navigation wrapper's 12 Node tests.
- `client-sign-in.test.mjs` with the existing cached Chromium and a claimed
  host port: one browser test passes; its reload mutation fails as expected.
- Client-script ESLint, scoped Prettier, `pnpm check:file-size` and
  `git diff --check`: pass. No compiler, package or tool installation was used.

## Single clean crossing: authenticated files, then an empty application

One independent pair was copied from the sealed synthetic base. Both sides
ran in Linux VMs; the offered Mac was not used because the diagnosis needed
the retained Linux installed profile. Both clocks were reset, preloaded
Docker images ran with `PHASE7_DOCKER_OFFLINE=1`, and the 12 GB guard stayed
active. The cached exporter was staged at the explicit target path and
verified executable before source setup. No setup retry or second crossing
was attempted.

The installed old app saved the visible draft in its original profile. Its
baseline attachment route returned 201. The retained-old-app offline control
returned both Rust DOM and authenticated read false. A separate manual inspection through Herdr's browser verified
the old installed window's typed draft and upload chip during this run; these
screenshots are outside the automatic verdict.
The move started with **147,456 of 2,097,152 bytes** forwarded. Real export,
import and activation completed, interrupted the upload with
`net::ERR_CONNECTION_RESET`, and the driver found the real failed chip.

The replacement worker moved from version `0` to `1`: activating at 78,184 ms
and activated at 79,181 ms from observation start. Its served hash matches the
Rust replacement recorded above. The old windows closed and the installed
identity relaunched in standalone mode, keeping the profile and origin.
Same-window sign-in returned 200, root navigation loaded the Rust script tag,
and the browser-side authenticated read succeeded.

**Unresolved possible product startup bug: no opened authenticated app was
proven.** A separate manual Herdr browser inspection showed an empty page at `/`, `document.readyState` complete, the Rust script
tag present and no interactive elements. Network observations showed 200 for
`/moss-start.js`, `/app.js`, `/app_bg.wasm`, `/api/shell`, `/api/me` and repeated
`/api/modules/navigation` reads. The real driver stopped on its 45-second
wait for the `Chat with Moss` button. No visible draft, draft remove/restore
control, UI upload retry or stored-blob comparison was reached. The bounded
proof pause after the moved composer was never reached either.

Current source provides a concrete next diagnostic: `frame.rs` leaves the
shell signal unset while awaiting `api::module_navigation_state()`, which
polls bootstrapping once per second for up to 180 iterations. Its unset shell
renders an empty loading screen. This is consistent with the observed blank
page and repeated navigation reads; this run did **not** capture the response
bodies, prove why bootstrap remained pending, or observe the eventual render.
The next investigation should inspect the kept pair's first-start readiness
and module-install state before changing either UI or driver deadlines. No
product change or longer-wait retry was made here.

## Refuse the empty-shell false positive

The pre-existing installed verdict accepted the clean observations as
`installed: true` because its DOM criterion was only a script tag. That was
insufficient: the screenshot and chat-button timeout show no opened app.
After the single crossing stopped, a host regression using this shape failed
against the old verdict (`True is not false`). The validator now requires
`app_visible: true`, which the driver records only after opening chat and
observing the composer. Missing or false visibility cannot pass. The actual
run observations were not edited or replayed; they lack that evidence.

With the stricter validator, the retained observations return exit 1:

```json
{ "draft": false, "installed": false, "upload": false }
```

These are incomplete-proof results. Worker replacement, standalone relaunch
and authenticated file/read access are proven substeps; the visible app,
draft and successful upload crossing are not. The new false-positive control
passes after the guard; the final named unit gate has 59 Python tests and
12 navigation Node tests passing. Final client ESLint and scoped format
checks pass. No runtime behavior or app-map declarations changed.

Current evidence in F35 scratch: `f35-kept-auth.json`, `observations.json`,
`worker-events.json`, `f35-clean-run.log`, `journey-private.log`, the F35 Herdr
screenshots, `f35-herdr-clean-return.json`, `f35-verdicts.json`, the two failing
host controls and passing check logs. Both diagnostic guests and both clean
run guests were shut down; final outbound seal probes return false. The host
task target and stopped diagnostic copies were removed. The latest stopped
clean disks remain for the next diagnosis; F30's originals were not changed.

## Not proven

- A visible authenticated Rust application on the fresh crossing; the kept
  destination's warmed app did render, but the clean moved copy did not
  render within the existing 45-second chat-button bound.
- Visible draft continuity and its remove/restore control on that crossing.
- Upload retry with matching stored bytes and its post-move failing control.
- The exact first-start bootstrap state or eventual rendering time on the
  fresh moved copy; the response bodies were not collected.
- Plain-HTTP draft crossing, companion, push, other platforms or real data.

## Review dispositions

The first Claude review reported two major and two minor findings. The
startup ambiguity is explicitly labeled unresolved above; the runbook keeps
base table padding and changes only the authorized sentence; task-browser
screenshots are identified as manual observations outside the verdict.

One major finding was rejected with an executable control: the claim that
the named gate stays green if root navigation returns to reload is false.
`client-navigation.test.mjs` rejects reload and requires root navigation.
Running that unit suite with the helper mutated to reload fails its first
test (`reload retains /sign-in`, exit 1). The separate Chromium regression
is intentionally an explicitly invoked host check needing a claimed port,
as reported; no automated Chromium-in-unit-gate claim is made.
