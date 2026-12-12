# Phase 8 part 8: moved first-start readiness and client crossing (F36)

Task JS-594, following [F35](2026-12-12-phase8-part8-client-crossing-f35.md).
The blank first start is a product loading bug. A clean crossing is being checked;
no completed installed-client crossing is claimed yet.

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

## Evidence and checks

Private scripts, response bodies, screenshots and command output are retained
in the task's F36 scratch. The baseline named rehearsal unit gate passes:
59 Python tests, including the navigation wrapper's 12 Node tests.

## Not proven

- The time spent in each individual server installation or compilation step.
- A complete installed-client crossing, saved-draft controls and upload retry.
- Other platforms, plain-HTTP drafts, companion, push or real data.
