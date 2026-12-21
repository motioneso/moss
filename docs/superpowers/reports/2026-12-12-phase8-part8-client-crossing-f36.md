# Phase 8 part 8: moved first-start readiness and client crossing (F36)

Task JS-594, following [F35](2026-12-12-phase8-part8-client-crossing-f35.md).
The blank first start is a product loading bug, fixed here. One clean installed
client journey now proves a visible app and the saved draft with its controls.
Interrupted upload retry remains blocked by missing Rust attachment support.

## Host diagnosis before guest work

The task used the existing cached published proof image, an independent Docker
stack and copied project exporter. The generated owner was active, an instance
administrator and the bootstrap owner. Export refused because another running
or restartable container had a writable mount covering the disposable source
storage. The source-fence guard was retained; no unrelated container, volume or
service was changed. The disposable stack was removed and its port released.
One diagnostic retry also hit the retained fence receipt; a new archive path
then exposed the writable-mount refusal. No host import is claimed.

A host Chromium reproduction served the existing packaged Rust UI and a
synthetic module-navigation response of `{"links":[],"bootstrapping":true}`.
At three seconds it had made three navigation calls, had no visible chat
button, had an empty body and had no page errors. This isolates the UI's
waiting behavior. The committed compiled-UI browser regression also fails
against those assets at the five-second chat-button deadline, before the fix.

## Kept destination restart

F35's stopped synthetic server disk was copied into task scratch. Only the
copy was booted, sealed, with its clock reset and a 12 GB memory guard. A
restarted destination returned shell 200, navigation 200 with `bootstrapping`
and catalog 503 at 2.81 seconds. At 4.88 seconds navigation returned Tasks
and Calendar links and catalog returned 200. The moved-module marker was
already absent and the module owner already recorded. Thus the warmed
restart succeeds; this is not a fresh-first-start result. The diagnostic guest
was shut down.

## Fresh first start

An independent clean synthetic base server was exported, imported and activated.
The first authenticated sample at 2.75 seconds had shell 200, navigation 200
with `{"links":[],"bootstrapping":true}`, and catalog 503. Through 74.29 seconds
navigation remained bootstrapping and the catalog remained unavailable. At
76.34 seconds navigation returned Tasks and Calendar and the catalog returned 200. The moved-module marker changed from Notes/Tasks to absent; the module
owner was recorded throughout. Full response bodies were captured on every
sample. The server was doing CPU work near 70 seconds, not waiting for signup.
The guest was shut down.

The cause is the UI's sequential startup: `App` awaited
`module_navigation_state()` before publishing the successful shell response.
That poll can wait 180 seconds. The server truthfully reports bootstrapping
while `module_bootstrap::prepare` installs the shipped default and carried-over
optional modules and then opens the module host. Thus a real first start takes
longer than the driver's 45-second chat wait even though the shell endpoint is
already available. This is a product loading bug, not a sign-in or timeout
fixture fault. The measurement does not attribute the 76 seconds to any one
internal compilation or installation step.

The contained fix publishes the shell immediately, then merges module links
reactively into the existing frame. Chat is not remounted when links arrive.
The driver's 45-second limit and the server's installation policy are unchanged.
The app map records this behavior. The browser regression checks shell/chat
availability during bootstrap, late navigation, the same composer node and its
unsent draft.

## Single clean installed-client journey (partial)

The task copied F35/F30 runners and used an independent F14 clean server/client
disk pair. The diagnostic server disk was reset from the base before this one
journey. Only copies were booted. The native package and importer are the
preloaded fixture versions; only the destination UI JS/Wasm were rebuilt from
`1073d2413`. Their digests were checked against the destination files. This is
not proof of a newly built complete installer package. Docker images and browser
tools were preloaded; outbound probes failed before and after the run, clocks
were reset, and the 12 GB memory guard stayed active. Both guests are off.

The old app was installed and launched standalone, with the draft typed and
saved. Its baseline attachment upload returned 201. The move started with
147,456 of 2,097,152 bytes forwarded; the interrupted request failed with
`net::ERR_CONNECTION_RESET`, and its failure chip was visible. Real export and
fencing, import check, import move and activation passed. On this fresh
destination, shell 200 was captured at 3.36 seconds; module navigation remained
bootstrapping through 75.53 seconds and became ready at 77.61 seconds.

The same origin and profile then replaced the worker (both version and script
digest changed), relaunched the installed standalone window, signed in with
200, read authenticated Rust data and served Rust files. The visible-app guard
passed under the unchanged 45-second chat-button bound. The task browser
attached to that actual installed Chromium window, captured its interactive
snapshot and screenshot, and saw the saved draft in the composer. This proves
the shell and chat are visible; it does not claim every Today widget loaded.

The draft was visible after the move. Removing its saved storage made that
check false; restoring the original storage made it true again. Thus the saved
draft has its requested remove/restore controls, not merely a storage-key probe.

Upload retry could not run: the visible Rust `Attach files` control is disabled
by the current `chat.rs` implementation, and the driver's explicit POST probe
returned 405. `retry_ui` and `retry_success` are false. No stored-byte digest or
offline retry control was obtained. The expected digest of the interrupted
2 MiB synthetic payload was
`5256ec18f11624025905d057d6befb03d77b243511ac5f77ed5e0221ce6d84b5`;
it is not evidence of stored bytes after a retry. This separate attachment-port
gap is left explicit rather than bypassed through a synthetic upload endpoint.

## Evidence and checks

Private scripts, full response bodies, screenshots and command output are retained
in the task's F36 scratch. The proof artifact is `rust-phase-8-follow-up-f-83f6`.
Key evidence is `f36-fresh-responses.json`, `f36-crossing-responses.json`,
`observations.json`, `crossing-ui-digests.json` and `herdr-moved-app.png`. The baseline named rehearsal unit gate passes:
59 Python tests, including the navigation wrapper's 12 Node tests. The Rust UI
crate passes six unit tests and its card-parity test. App-map integrity passes
23 tests; scoped ESLint, formatting, shared-package typecheck and file-size
checks pass. An optional Clippy run was stopped immediately after a shell
wrapper failed to stop at the shared cargo guard; it is not counted as passing.

## Not proven

- The time spent in each individual server installation or compilation step.
- Interrupted upload retry, matching stored bytes and the offline failing control:
  Rust needs its attachment UI and upload route, followed by the same interrupted
  payload journey and stored-byte/control checks.
- Other platforms, plain-HTTP drafts, companion, push or real data.

## Reproducing the host regression

The separate `test:rust-phase8-first-start-ui` browser gate needs a compiled Rust
web directory and an existing Chromium executable. It deliberately stays
outside the dependency-free rehearsal unit gate. Set `CLIENT_TEST_WEB` to the
packaged web directory (index, CSS and matching bindgen JS/Wasm), claim
`CLIENT_TEST_PORT` with `devports claim`, and run from `~/Jarv1s`:

```sh
CLIENT_TEST_WEB="$F36_SCRATCH/fixed-web" \
CLIENT_TEST_PORT="$reserved_port" \
CLIENT_TEST_CHROMIUM=/usr/bin/google-chrome \
pnpm test:rust-phase8-first-start-ui
```

The same command against the old packaged web directory fails the five-second
chat-button check. F36 retains `host-regression-before.log` (one failed test)
and `host-regression-after.log` (one passed test, composer identity and draft
preserved). The proof artifact includes their actual output and screenshots.

## Review notes

Round 1 reviewed `1073d2413` with fresh Claude eyes: no blocker or major finding.
The report now documents the separate browser gate and its red/green logs;
the redundant fixture-state assertion was replaced with a check that the late
module link is absent before readiness. The below-bar loading fallback remains:
a module deep link opened during bootstrap briefly shows its existing module
settings fallback until the module link arrives. This fix concerns shell/chat
availability and does not claim module pages are ready before installation.
