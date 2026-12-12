# Phase 8 part 8: moved first-start readiness and client crossing (F36)

Task JS-594, following [F35](2026-12-12-phase8-part8-client-crossing-f35.md).
Work in progress; no completed crossing is claimed.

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
waiting behavior; it does not establish why a real first start remains pending.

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

An independent synthetic base server copy is being exported, imported and
activated with response-body recording from server startup. The installed
client crossing has not yet been attempted in this work.

## Evidence and checks

Private scripts, response bodies, screenshots and command output are retained
in the task's F36 scratch. The baseline named rehearsal unit gate passes:
59 Python tests, including the navigation wrapper's 12 Node tests.

## Not proven

- The exact fresh-first-start cause and eventual rendering time.
- A complete installed-client crossing, saved-draft controls and upload retry.
- Other platforms, plain-HTTP drafts, companion, push or real data.
