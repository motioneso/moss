# Phase 8 F39: Windows debug packaging and adapters (JS-597)

The same-commit release/debug MSVC package pair is built and its downloaded
hashes verified. The eight adapters and 14 real peer protocol checks pass on
Windows. The verified fixture archive is staged on the guest; the synthetic
instance is starting. No worker row is promoted yet.

## Native pair and unchanged release output

[Packaging run 49002739684](https://github.com/motioneso/moss/actions/runs/49002739684)
built both installers from **6d626b0853265fecfa1465240a435fb5353ae026** for
`x86_64-pc-windows-msvc`. Its `windows_build` job passed, including its native
regressions. The optional downstream interactive installer gate was later
cancelled to release CI capacity; the whole workflow is not claimed green.

| Item                                                   | Recorded value                                                     |
| ------------------------------------------------------ | ------------------------------------------------------------------ |
| Release run / debug run                                | Both 49002739684                                                   |
| Release installer SHA-256, before and after debug work | `7aa0477bf5484df2050c3bc6db9fbcda6fde7a8b03a42206ddeb878237c120d7` |
| Debug installer SHA-256                                | `23593734fc072d6beb89f8e0e97ae8390bc0c6b263325f05e4ba038cd87ac1e5` |
| Release server SHA-256                                 | `6f5331f71ca4c66a399f9145f20159fce711180e4fed62f804429e873cc7d8b3` |
| Debug server SHA-256                                   | `051f593211c275540d6c9cc6ef66a45ed9073220ae47d854ee495fd0b49aa49e` |
| Debug profile / feature                                | `dev` / `fixture-web`                                              |

The optional `fixture_debug` input defaults false. It builds/uploads the release
first using the unchanged release builder, then copies its validated stage and
replaces only the server and inventory digest. The actual downloaded release
hash equals both preservation hashes; the downloaded debug hash also matches.
Both fixture helpers are retained separately. Host mutation controls additionally
refuse a release file changed during a simulated compiler call; those unit bytes
are not substituted for native artifact evidence.

Later branch changes add adapters, tests, documentation and the optional archive
transport. No native product source or existing release/debug compiler script
changed after the paired source commit. The workflow itself did change for the
archive job; this is not a claim that the entire intervening diff is packaging-free.

## Windows setup and fixture-only archive transport

F37 had finished with its VM. This task copied the clean pre-Moss snapshot and
used file-based PowerShell staging, a real admin credential prompt, and only the
agent-folder Defender exclusion. The clock was resynced after each restore/boot.
Boot checks recorded zero other VMs and more than 35 GiB available. The 12 GiB
guard shut down an idle guest when host memory fell below its threshold; the
next boot repeated the clearance checks. Original setup files and snapshots
were not edited.

The first setup attempt triggered Defender on curl, Python and the installer.
A fresh copy with PowerShell-only downloads and separate file invocation started
with zero detections. Its correct-hash release installer then triggered
**Behavior:Win32/SuspClickFix.G2** on its temporary Inno child, stopped before
`moss-server.exe` existed and never recorded successful installation. Exit zero
was not accepted as proof. Realtime/behavior protection stayed enabled; signature
`1.465.67.0` and the agent-folder-only exclusion were recorded. No broader
exclusion or third-party unpacker was installed.

The opt-in `fixture_archive` workflow path reuses the verified installers without
compilation. It checks source/run provenance, installs the debug package on its
Windows CI runner, validates every installed payload digest and the stable
launcher/runtime DLLs, and produces a hashed ZIP of that canonical layout. The
source installers are rehashed afterward. Machine-specific uninstaller records
are excluded. It cannot qualify installation, registration, shortcuts or uninstall
on the test VM, and the Defender installer finding remains open.

[Archive run 49026889693](https://github.com/motioneso/moss/actions/runs/49026889693)
uses archive code **16beaf152b7831301998ef533dff5a8b2fb1664e** and native pair 49002739684. Its extraction job passed. The ZIP SHA-256 is
`f9f1903b311a3a676749b58e00e5b98b591f0fceb5082cac8da905fdf8c44970`.
Host verification and a separate native Windows read both validate all 2,340
payload files plus the stable launcher/runtime DLLs. The guest server hash
matches the debug pair. No installed payload digest was changed.

## Adapters and real peer checks

Task-owned copies of F27A's Google/Outlook and F31's Plaid/corrected-date TLS mail
peers run on the host, alongside the existing model and push peers. Claimed host
ports forward to eight guest-loopback raw TCP relays; no inbound Windows firewall
rule or product-folder exclusion is needed. Receipt proxies retain only metadata.
Incoming mail is planted with dated IMAP APPEND; this peer records SMTP sends
without delivering them into its inbox.

Native Windows preflight connects all eight relays and observes error 10013 when
a competing listener tries each port. Control, model and push receipt endpoints
answer through the relays. A separate native run passes 14 protocol checks:
Google token/event/control and wrong secret, Outlook helper, Plaid valid/wrong
secret, TLS IMAP APPEND/FETCH and wrong password, TLS SMTP, model embedding,
push POST, matching-key judge and wrong-key judge.

Two failed protocol attempts are excluded. Reading the existing fixture source
showed that Google authorization codes are issued and consumed once. A host
reproduction passes a fresh issued code and rejects its reuse. The corrected
Windows probe and worker runner each issue their own code. This does not change
the product's authentication behavior.

The same relay regression fails before the change with address-in-use and passes
afterward on Linux. Windows competing-bind refusal is now proven; rapid reopening
remains unproven. The prepared worker run keeps one relay session for all rows and
stops the service before closing it. See the [adapter run sheet](../../../rust-spike/cutover/parity/WINDOWS-DEBUG.md).

## Windows results and remaining work

No Windows worker row has run yet. The inherited F37 baseline remains **99 pass /
0 fail / 19 incomplete of 118**, or **101 / 0 / 19 of 120** with inherited diagnostics.
These are cumulative results across builds, not a fresh one-build suite.

All 15 assigned rows remain unproven because a usable owner account is not yet
available for worker execution. The payload itself has been staged and verified
on Windows. They are Google sync, sync sweep,
Google email refresh, calendar monitor, Outlook calendar, Google continuation,
account email refresh, bank connect/poll, bank sync, push delivery, push summary,
heartbeat notification, reminder delivery, meeting recording notice and day-plan
apply. The two additional upgrade check/notify rows also await that instance.
Accepted-commitments and person-memory remain outside these 17 rows.

Each prepared worker proof requires a real completed run, its exact saved effect,
an attributed receipt where outbound, a failing same-predicate wrong-result
control while that run remains completed, and fresh recovery. Day-plan apply uses
F32's explicit reserved pending input batch; it cannot prove automatic briefing
reservation. The signed update feed qualifies metadata check/notice only, never
payload installation.

## Checks and limits

Package contracts: **48 passed**; package guard-removal controls: **24 passed**;
parity: **308 passed**; fixture tests: **11 passed**; workflow checks: **48 passed**.
Host peer smoke checks: **24 passed**, recording proxy checks: **10 passed**, signed
TLS feed checks: **4 passed**. Scoped formatting and whitespace checks pass.
The real Windows checks above are additional transport proof, not worker passes.
Native Windows Node v22.22.2 also passes the four signed-feed transport controls:
trusted TLS, exact-byte Ed25519 verification, changed-byte rejection and wrong-CA
rejection. The archive workflow's Windows job independently passes all 48 package
contracts and the package guard-removal controls.
No local Cargo build, production access or live development database was used.

Scratch scripts, logs, copied peers and receipts remain in the task's assigned
scratch folder, outside commits. VM/process/port cleanup will follow the native
worker run. Windows rows, worker key compatibility, physical hardware, installer
qualification and a fresh complete Windows suite remain unproven.
