# Phase 8 F39: Windows debug packaging and adapters (JS-597)

All **15 assigned Windows debug rows and both additional update rows pass** on the
same-commit native MSVC fixture package. Each has its own failing wrong-result control
and a fresh completed recovery run. The 15 assigned rows qualify under the standing
debug rulings. The two update rows have debug evidence only and remain incomplete
under F23’s release-build requirement. The cumulative checklist is **114 pass /
0 fail / 4 incomplete of 118**, or **116 / 0 / 4 of 120** with inherited diagnostics.
Installer qualification remains open.

## Native pair and unchanged release output

[Packaging run 49002739684](https://github.com/motioneso/moss/actions/runs/49002739684)
built both installers from **6d626b0853265fecfa1465240a435fb5353ae026** for
`x86_64-pc-windows-msvc`. Its `windows_build` job passed, including its native
regressions. The optional downstream interactive installer gate was later cancelled to
release CI capacity; the whole workflow is not claimed green.

| Item                                                   | Recorded value                                                     |
| ------------------------------------------------------ | ------------------------------------------------------------------ |
| Release run / debug run                                | Both 49002739684                                                   |
| Release installer SHA-256, before and after debug work | `7aa0477bf5484df2050c3bc6db9fbcda6fde7a8b03a42206ddeb878237c120d7` |
| Debug installer SHA-256                                | `23593734fc072d6beb89f8e0e97ae8390bc0c6b263325f05e4ba038cd87ac1e5` |
| Release server SHA-256                                 | `6f5331f71ca4c66a399f9145f20159fce711180e4fed62f804429e873cc7d8b3` |
| Debug server SHA-256                                   | `051f593211c275540d6c9cc6ef66a45ed9073220ae47d854ee495fd0b49aa49e` |
| Debug profile / feature                                | `dev` / `fixture-web`                                              |

The optional `fixture_debug` input defaults false. It builds/uploads the release first
using the unchanged release builder, then copies its validated stage and replaces only
the server and inventory digest. The actual downloaded release hash equals both
preservation hashes; the downloaded debug hash also matches. Both fixture helpers are
retained separately. Host mutation controls additionally refuse a release file changed
during a simulated compiler call; those unit bytes are not substituted for native
artifact evidence.

Later branch changes add adapters, tests, documentation and the optional archive
transport. No native product source or existing release/debug compiler script changed
after the paired source commit. The workflow itself did change for the archive job; this
is not a claim that the entire intervening diff is packaging-free.

## Windows setup and fixture-only archive transport

F37 had finished with its VM. This task copied the clean pre-Moss snapshot and used
file-based PowerShell staging, a real admin credential prompt, and only the agent-folder
Defender exclusion. The final proof guest’s clock was resynced after starting from the
copied snapshot. Every boot met the authorized limit of at most two other VMs and at
least 17 GiB available; the final clean boot recorded zero other VMs and about 37 GiB
available. The 12 GiB guard shut down an idle guest when host memory fell below its
threshold; the next boot repeated the clearance checks. Original setup files and
snapshots were not edited.

The first setup attempt triggered Defender on curl, Python and the installer. A fresh
copy with PowerShell-only downloads and separate file invocation started with zero
detections. Its correct-hash release installer then triggered
**Behavior:Win32/SuspClickFix.G2** on its temporary Inno child, stopped before
`moss-server.exe` existed and never recorded successful installation. Exit zero was not
accepted as proof. Realtime/behavior protection stayed enabled; signature `1.465.67.0`
and the agent-folder-only exclusion were recorded. No broader exclusion or third-party
unpacker was installed.

The opt-in `fixture_archive` workflow path reuses the verified installers without
compilation. It checks source/run provenance, installs the debug package on its Windows
CI runner, validates every versioned manifest payload digest and the stable launcher/runtime
DLLs, and produces a hashed ZIP of that canonical layout. The source installers are
rehashed afterward. The root `current` marker is checked for the debug version;
`package.json` and `uninstall-cleanup.ps1` are copied without independent digest checks.
Machine-specific uninstaller records are excluded. It cannot qualify
installation, registration, shortcuts or uninstall on the test VM, and the Defender
installer finding remains open.

[Archive run 49026889693](https://github.com/motioneso/moss/actions/runs/49026889693)
uses archive code **16beaf152b7831301998ef533dff5a8b2fb1664e** and native pair 49002739684. Its extraction job passed. The ZIP SHA-256 is
`f9f1903b311a3a676749b58e00e5b98b591f0fceb5082cac8da905fdf8c44970`. Host verification
and a separate native Windows read both validate all 2,340 payload files plus the stable
launcher/runtime DLLs. The guest server hash matches the debug pair. No installed
payload digest was changed.

## Adapters and real peer checks

Task-owned copies of F27A's Google/Outlook and F31's Plaid/TLS mail peers run on the
host, alongside the existing model and push peers. Claimed host ports forward to eight
guest-loopback raw TCP relays; no inbound Windows firewall rule or product-folder
exclusion is needed. Receipt proxies retain only metadata. Incoming mail is planted with
dated IMAP APPEND; this peer records SMTP sends without delivering them into its inbox.

Native Windows preflight connects all eight relays and observes error 10013 when a
competing listener tries each port. Control, model and push receipt endpoints answer
through the relays. A separate native run passes 14 protocol checks: Google
token/event/control and wrong secret, Outlook helper, Plaid valid/wrong secret, TLS IMAP
APPEND/FETCH and wrong password, TLS SMTP, model embedding, push POST, matching-key
judge and wrong-key judge.

Two failed protocol attempts are excluded. Reading the existing fixture source showed
that Google authorization codes are issued and consumed once. A host reproduction passes
a fresh issued code and rejects its reuse. The corrected Windows probe and worker runner
each issue their own code. This does not change the product's authentication behavior.

The same relay regression fails before the change with address-in-use and passes
afterward on Linux. Windows competing-bind refusal is now proven; rapid reopening
remains unproven. The worker run kept one relay session for each batch and stopped the
service before closing it. See the [adapter run
sheet](../../../rust-spike/cutover/parity/WINDOWS-DEBUG.md).

## Native Windows qualifications

The following rows each have a real completed queue run, the exact saved effect, an
attributed receipt where outbound, a failing same-predicate control while the original
run remains completed, and a different completed recovery run. Full run IDs, receipt
counts and command output are retained in the task’s proof artifact.

| Row                                        | Own wrong-result control                            | Positive / fresh recovery run prefixes |
| ------------------------------------------ | --------------------------------------------------- | -------------------------------------- |
| `connectors:google-sync`                   | Delete this run’s mirrored event                    | `430384e4-f01` / `e32d6c3f-134`        |
| `connectors:google-sync-sweep`             | Delete this run’s mirrored event                    | `b83e1212-35a` / `01fb1d9e-5f5`        |
| `connectors:email-refresh-google`          | Delete this run’s saved email                       | `ab4e3fa2-916` / `f4040d0c-992`        |
| `connectors:calendar-monitor`              | Delete the saved monitor status                     | `945041bd-dcb` / `07dacc2e-d42`        |
| `connectors:outlook-calendar`              | Delete this run’s mirrored event                    | `c2ce42c5-5f7` / `0dea1fcf-c6e`        |
| `host:connectors.google-sync-continuation` | Delete one of 25 saved page markers                 | `890eebd9-c34` / `e621a664-cd2`        |
| `host:connectors.email-refresh-account`    | Delete the IMAP marker from the two-provider result | `52a900f5-eb6` / `ab2927e5-209`        |
| `finance:finance.connect-poll`             | Replace this connection’s transaction marker        | `30eae32f-2d1` / `3548953f-adf`        |
| `finance:finance.sync-run`                 | Replace this connection’s transaction marker        | `28e71c6e-89e` / `a548324c-e5b`        |
| `host:notifications.push.deliver`          | Change the persisted delivery key                   | `a71c989e-77d` / `86111b7f-71e`        |
| `host:notifications.push.summary`          | Change the persisted delivery key                   | `5e5917d6-c10` / `0bfddc75-bdb`        |
| `host:chat.heartbeat-notify`               | Change the persisted delivery key                   | `3bda29c6-6f2` / `7b402a95-c5e`        |
| `host:chat.deliver-reminder`               | Change the persisted delivery key                   | `c8b38159-972` / `b4aecfb6-aa4`        |
| `meetings:meetings.recording-notice`       | Delete this meeting’s saved notice                  | `da4f7749-9d1` / `a6e7d875-bc6`        |
| `calendar:calendar-day-plan-apply`         | Change the actual applied item to pending           | `e99968aa-539` / `d0d77bce-f26`        |
| `host:system.upgrade-check`                | Delete the saved signed-feed release                | `b117b4ac-b25` / `2131f599-86b`        |
| `host:system.upgrade-notify`               | Delete the saved update notice                      | `121ab96e-3de` / `1eb6609e-c21`        |

The continuation row saves all 25 unique messages across at least three completed page
runs in both passes. The legacy account-refresh checklist alias is exercised by the two
actual module provider queues, IMAP and Google; both complete with positive upsert
counts and both markers saved. Push delivery proves that the native worker decrypts the
planted keys. The update notice also suppresses duplicates. The signed update feed
qualifies metadata check/notice only, never payload installation.

Day-plan apply uses F32’s explicit reserved pending inputs; only the queued worker
creates the result and provider event. It does not prove automatic briefing reservation.
A separate API recovery of an earlier failed batch was diagnostic and is excluded from
these qualifications.

### Failed attempts and fixture corrections

The first batch passed 13 of 17 debug observations; four failed attempts were retained. Waiting for
all previous Google chunks to become idle, rather than only the first completed Calendar
chunk, fixed the sweep/continuation observation race. Each case now uses fresh markers
and a command-reader barrier after planting mail.

The initial mail binary was F31’s old root `fake-mail`, whose APPEND stamps March 2.
Recent-mail refresh correctly saved zero IMAP messages. The same host date reproduction
failed there and passed after copying F31’s existing `out/fake-mail-current-date`: today
finds the new marker; tomorrow does not. Other peers and their credentials were
retained. A later observation timed out after the first completed Google page; the final
adapter waits up to 300 seconds for its own refresh ID’s terminal state and retains each
provider’s final completed run. Automatic mail schedules are quieted before the observed
refresh.

The apply fixture first hit a cleanup foreign key, then a failed queued handler with no
saved item or peer write. Investigation read the retained batch through the public API;
explicit recovery applied it, which is not counted as a worker pass. A native SQL marker
reproduction then exposed CP1252 decoding of UTF-8 output: Calendar’s curly apostrophe
changed its manifest hash, so the host refused the queued version. Explicit UTF-8 client
output and decoding fix the proof driver, with the same reproduction failing before and
passing after on Windows. The final runs wait for service readiness and use distinct UTC
plan days with their event times inside those days, including recovery. Earlier failed
results are not overwritten in the retained attempt archive.

The remaining **four incomplete rows** are the two update rows pending release-build
proof or an explicit debug-evidence ruling, plus accepted-commitments and person-memory
accepted incomplete outside this task. Debug observations for all 17 pass, but only
the 15 assigned rows change the qualified totals. Totals are cumulative across builds;
F39 did not repeat the entire 118-row suite.

The combined-mail record’s nested `kind` field says Google refresh because the scratch
driver reused its loop variable. Its top-level kind, refresh ID, two actual provider
run IDs, saved-mail checks and receipts identify the combined refresh correctly.
Original guest records are retained unchanged; the scratch driver variable is corrected.

## Checks and limits

Package contracts: **48 passed**; package guard-removal controls: **24 passed**; parity:
**309 passed**; fixture tests: **11 passed**; workflow checks: **48 passed**. Host peer
smoke checks: **24 passed**, recording proxy checks: **10 passed**, signed TLS feed
checks: **4 passed**. Scoped formatting and whitespace checks pass. The native worker
qualifications above are additional to these host and transport checks. Native Windows
Node v22.22.2 also passes the four signed-feed transport controls: trusted TLS,
exact-byte Ed25519 verification, changed-byte rejection and wrong-CA rejection. The
archive workflow's Windows job independently passes all 48 package contracts and the
package guard-removal controls. No local Cargo build, production access or live
development database was used.

Scratch scripts, logs, copied peers and receipts remain in the task’s assigned scratch
folder, outside commits. The task VM and its copied disks, peer servers, memory guard
and claimed ports were removed or stopped after proof collection. No target folders
remain.

Not proven: release-build qualification of the two update rows; physical hardware; rapid reopening of exclusive Windows relay ports;
automatic briefing reservation; update payload installation; test-VM installer,
registration, shortcuts or uninstall; a fresh complete Windows suite. The final clean
snapshot began with zero Defender detections, enabled protections and only the approved
agent-folder exclusion. Later diagnostic Python activity produced additional inactive G2
detections; this is not a claim of a detection-free session. Product files stayed
outside the exclusion and protections stayed enabled.
