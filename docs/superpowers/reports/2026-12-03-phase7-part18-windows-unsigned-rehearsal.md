# Phase 7 part 18: Windows unsigned rehearsal

Task: JS-459. Gate: `phase7_kill_gate_windows (unsigned rehearsal)`.

**In progress. No Windows kill-gate pass is claimed.** This is the unsigned rehearsal, separate
from the signed Windows exit gate. SmartScreen warnings are expected and will be recorded.
The governing checklist is the Phase 7 plan, row 18 and its kill-gate section (D5 and D7).

## Package and machine provenance

- Unchanged `Moss-7.0.0-setup.exe` from JS-447 / PR #4539's final successful
  Windows package run, Actions run `47038709771`.
- Package source commit: `65918fea195449edbe3d4a11c2d7e39875573a33`, merged as `c738bfa93`.
- The package source tree omits bootstrap and module changes present at the task base. Its
  results describe the recorded package source commit, not the complete current main branch.
- Installer size: 46,008,418 bytes.
- Installer SHA-256: `7287cc9e348bb10f556f62bdd15889f0b235f0ebc06b9f050e8299fdb75754ad`.
- The PE certificate table is empty (host inspection). Edge Defender SmartScreen reported an
  uncommon download and **Publisher: Unknown**; the explicit Keep anyway action allowed the run.
- The previously advertised Windows VM was absent from the designated scratch storage and
  libvirt inventory at takeover. Two separate QEMU/KVM VMs are being provisioned: the first with 6 GiB RAM and
  four virtual CPUs, the second with 4 GiB RAM and two virtual CPUs. Each has UEFI, TPM 2.0
  and its own 90 GiB sparse disk. Both use independent Windows installations with clean snapshots taken before Moss was installed.
- Media: Windows 11 Enterprise evaluation, x86-64, downloaded from Microsoft's
  [evaluation download page](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise).
  ISO size: 8,225,329,152 bytes.
- ISO SHA-256: `bc3f24086ebadc94489066b5ad78089e2cf5c3491e90e790bb81a2b199c10e38`.

Both provisioning checkpoints were successfully restored. The first VM completed Windows setup,
created a separate local test account verified to belong only to the standard Users group, and
signed into that account. After a graceful shutdown, its clean pre-Moss disk snapshot was saved
with matching UEFI and TPM state. The VM was reset to that snapshot for the first run. The second
independent installation also completed setup and standard-user sign-in; its clean snapshot was
saved with matching UEFI and TPM state. Both VMs were reset from their clean baselines for the
shipped-package runs. Future corrected-package replays use 8 GiB per VM,
within the approved limit. Disposable test
credentials stay in private scratch storage.

The VM configuration separates each guest's internet adapter from the private virtual network
used for the second-machine check. Both Windows installations have their own clean pre-Moss
snapshot and matching firmware/TPM state. Host staging commands prepare public test fixtures;
Moss acceptance steps use the guest's graphical console. The first shipped-package VM has a
completed installation recording, while the second shipped-package recording covers its browser
warning. The first corrected installation also has a complete recording and a short excerpt.

## Results

| Check                                                           | Result                                                                                                                       |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Browser download, unsigned warning, per-user install            | Pass on both shipped-package VMs and the first corrected replay                                                              |
| This computer, owner, sign-in, Today                            | First corrected replay creates the owner and opens Today; real modules fail with catalog-view 503                            |
| Setup disk-encryption state                                     | First corrected replay reports Unknown                                                                                       |
| Verified backup and first-run restore on a second fresh machine | Bundled replay marks the backup Verified; fresh second VM shows Your Moss is ready after Restore; planted-item check pending |
| Failing N+1 migration; old version and data retained            | Bundled replay returns to old server internally but desktop progress remains stuck; final message and planted data pending   |
| Real sign-out/sign-in and reboot logon task                     | Pass: one server starts with no desktop app                                                                                  |
| Stop until Start                                                | Pass: remains stopped through sign-out/sign-in, then Start returns to Running                                                |
| Sharing refused/approved                                        | Pass: refused elevation keeps Off with an error; approved elevation shows On / Allowed                                       |
| Second-machine access                                           | Pass on identity-fixed interim server: fingerprint confirmation and owner sign-in reach Today; Off cuts access               |
| Off and uninstall cleanup                                       | Pass: Moss-owned rule removed; unrelated rules remain; uninstall stops server and database                                   |

The staged installer was downloaded through Edge on the reset first VM. Its uncommon-download
warning was captured, including Defender SmartScreen's unknown-publisher message. After Keep
anyway, the graphical installer completed in the standard user's Programs folder without an
elevation prompt. An operator input race initially placed a browser URL in the destination field;
the installer rejected it. The verified default destination was restored before installation.

## First-run failure and fixes in progress

Selecting **This computer** in the shipped package showed **The database did not start. Its log
is in the server’s folder.** The database log nevertheless recorded a `ready` event: initialization
106,536 ms, startup 7,380 ms and migrations 136,761 ms, totaling 250,677 ms. The launcher’s
180-second readiness ceiling expired first, then cleanup requested that the database stop.
This run has not reached the owner, recovery key or disk-encryption screen.

A separate clean run on the second VM did not reproduce that timeout. Its real database log
reported initialization 21,528 ms, startup 411 ms and migrations 9,890 ms: 31,829 ms total.
The same shipped installer completed through the GUI. A metadata-only check found
`installedUpdater: false`. The native Windows password prompt initially appeared behind Moss;
it was brought forward, and the disposable account password was entered privately. Further
accessibility diagnostics did not establish a usable next screen. No recovery export or
confirmation, owner account, Today, or disk-encryption result is claimed from that run.
The differing startup timings are observations from these runs, not a performance comparison.

The first database creation now has a ten-minute ceiling; ordinary database restarts retain their
three-minute ceiling. Error events and child exit still fail immediately. A regression covering the
observed 251-second cold start failed with the old allowance and passed with the new one.
This is local policy verification; a corrected fresh-VM replay is still required.

Inspection also found that the Windows build and staging lists omitted `moss-update.exe`, which
the desktop update flow requires. Two new package tests reproduced the omission before the fix.
The pipeline now builds, stages and requires that executable. All 40 package contract tests pass,
and the existing guard-removal controls pass. This does not yet establish installed update or
rollback behavior.

## First corrected-package replay

The first corrected installer was built from `c88f2021dfaf3463356cb869dca63bc99146700f`
by Actions run `47097819539`. Its Windows build, Windows contracts and repository contracts passed;
all operating-system contract jobs subsequently passed.
Installer size: 48,136,694 bytes. SHA-256:
`b533cc30a4fd75f6a8d2af0538067a66ae1e0e688ffbc4448067cf8648a90c32`.

The second VM was reset again with its clean disk, firmware and TPM state, then assigned
8 GiB and four virtual CPUs. Edge's unknown-publisher warning and the complete graphical
installation were recorded. The installed updater is now present. **This computer** reached
recovery setup after database initialization 20,509 ms, startup 363 ms and migrations 5,660 ms
(26,532 ms total). Setup displayed disk encryption **Unknown**. The native firewall prompt was
cancelled; Sharing subsequently showed **Off / Not asked yet**. The Windows password prompt
was behind Edge; closing Edge exposed it, and OS reauthentication succeeded.

The recovery file was saved through the native Save As dialog. No recovery words were captured
in screenshots or recordings. The three challenge words were entered privately through the
VM keyboard. Owner creation succeeded with a disposable account, and **Back to Today** opened
Today. Today displayed sample content with unavailable sections; Tasks reported
`/api/modules/catalog-view answered 503`. These are failures, not a healthy Today/module pass.
The Windows builder omitted the offline first-party bundle that the native build normally embeds.
The pipeline now invokes the existing bundle builder, supplies its generated source to the server
build and installs both declared Wasm targets. The package regression failed before this wiring
and passed afterward; a fresh installed replay is pending.

**Back up now** failed with **The backups folder is not reachable**. A read-only installed database
status probe succeeded with an ordinary drive path (exit 0), failed with its verbatim spelling
(exit 1), and confirmed that the running server received a verbatim instance path. Backup's
resolver used `absolute`, which preserves that prefix, although the Windows private-directory
validator requires an ordinary drive path. The resolver now removes only a verbatim drive prefix,
retaining the caller's path components for directory validation. A Windows regression checks
canonical and ordinary spellings. The Windows path regression passed in Actions run `47113261197`;
the later bundled replay successfully creates and verifies a backup, as recorded below.

## Real Windows logon checks on the first corrected installer

The owner signed out through Windows and signed back in. Before opening Moss, a read-only
process and Task Scheduler probe found **one server, no desktop app**, with an enabled logon
trigger and the task **Running**. The database log recorded a fresh startup (initialization 0 ms,
startup 1,773 ms, migrations 714 ms).

The same check after an actual Windows reboot and login again found **one server, no desktop
app** and the logon task **Running**. Database startup took 15,414 ms and migrations 4,978 ms.
These observations prove real logon startup rather than replaying the scheduled command.
The owner then pressed **Stop** and confirmed it in Moss, signed out of Windows and signed
back in. Before opening Moss, the probe found **no server, no database and no desktop app**;
the logon task was **Disabled** with its enabled setting false. Pressing **Start** returned the instance to **Running**, and **Open** reopened Today. The later
Sharing and cleanup observations are recorded below.

## Local package checks

Run in `~/Jarv1s` on the task branch, without a database or production service:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/windows-packages -p test_windows_packages.py -v
PYTHONDONTWRITEBYTECODE=1 python3 rust-spike/shell/windows-packages/negative-controls.py
```

Both commands exited **0**: the latest run passed **41 contract tests** and all supplied guard-removal controls.
These Linux-hosted contract checks do not establish Windows install or desktop behavior.

## Not proven

A healthy Today with real module data, a planted item restored on the second machine, a completed
failed-update message with retained planted data, and successful remote sign-in on the corrected
network identity. Creating and verifying a backup and restoring the original account are proven
below; these do not establish planted-item retention. The newest fixes still need installed replay. No real signing, signed-release validation or final
Windows exit-gate pass is claimed.

### Sharing replay and network identity

On the first corrected package, refusing the real Windows administrator prompt kept Sharing
Off and displayed “The firewall did not allow Moss. Try again.” Approving the prompt with the
throwaway VM administrator account changed it to On / Allowed. The real server owned the
wildcard listener and Windows reported its enabled allow rule on the server port.

The first two-VM network layout also attached its internet gateway to the private hub. Packet
headers showed that gateway injecting resets into direct guest connections. The revised VM
layout separates each VM’s internet adapter from the private network. This is a test-machine
configuration correction, not a Moss pass.

Fresh Windows setup nevertheless wrote only loopback origins and a loopback certificate.
The new request-policy regression reproduced HTTP 421 for an assigned network address.
Windows setup, Restore and Docker import now share discovery of assigned IPv4 addresses;
these exact addresses feed both certificate generation and the existing request policy.
Sharing still starts off. The Windows network gate now checks the identity generated by real
setup instead of replacing its trusted addresses or certificate in the fixture. Its OpenSSL
check requires positive address-match output because a local negative control showed that
OpenSSL also exits successfully for an address mismatch. The Windows proof still awaits CI.

The regression fails before the fix and passes after it; all **12 desktop library tests** and
**70 app-map/workflow checks** pass locally. The Windows discovery check and the corrected
installer’s actual two-machine Sharing replay are still pending. No remote-access pass is
claimed from a local unit test or a firewall status label.

### Sharing Off and uninstall cleanup

After Sharing was turned Off through the real administrator prompt, a read-only Windows probe
found zero Moss-owned firewall rules, one running server, and eleven database processes. A
separate harmless foreign firewall rule and the two Windows-created desktop-app block rules
remained. The second VM could no longer connect.

The owner then uninstalled Moss through Windows Settings and its native uninstaller. The
uninstaller reported successful removal. The same read-only probe found no installed launcher,
no server, no database processes and zero Moss-owned rules. The foreign rule and both unrelated
block rules were still present. This cleanup pass belongs to the first corrected installer; it
does not establish successful remote sign-in for the pending identity fix.

## Bundled-package replay and module database boundary

Actions run `47113261197` built the second corrected installer from branch source
`88b517acb6a2a8a4cf5a56d70781626f797d1afb`; the CI checkout merge was
`ced5b3183b029eec797012dc59ff423948ec7d3d`. Windows build and its canonical-backup-path
regression passed. Installer size: 55,500,981 bytes. SHA-256:
`fcd7b777662445be584867f3341384907bd96849a8f696e2e195375437cdfee7`.

The second VM was reset to a clean pre-Moss snapshot with its private adapter configured.
Edge again warned about the uncommon unsigned download; Keep allowed the native per-user
installer to complete. A new installation recording was saved. Setup reported disk encryption
Unknown, saved and confirmed a new recovery key privately, and created the disposable owner.
Database initialization took 21,705 ms, startup 280 ms and migrations 10,502 ms.

Today eventually rendered its labelled sample view, but the module catalog still returned 503.
A read-only probe ran the installed database tool's module-install credential request with its
output discarded: ordinary drive path exit **0**, canonical verbatim drive path exit **1**.
The module admin helper passed the latter path, bypassing the launcher's existing conversion.
It now reuses that conversion, which strips only the canonical drive prefix and leaves other
namespaces subject to the database's checks. The Windows workflow also runs the existing
canonical-drive/UNC regression. Local launcher library tests: **8 passed**; Windows package
contracts: **41 passed**; app-map/workflow checks: **70 passed**. The installed module fix still
awaits a new Windows build and real GUI replay.

Independently, **Back up now** created an archive through the actual Backups screen, and
clicking **Verify** changed its row to **Verified**. This proves the backup path correction on
the bundled installer. A read-only check of the unchanged setup identity found two trusted origins, one
assigned private adapter address, and both adapter trust and certificate-name checks **false**.
This is the installed before-control for the pending network identity fix.

The first VM was then reset to its clean pre-Moss disk, firmware and TPM state and given
8 GiB and four virtual CPUs. Edge downloaded the same bundled installer, the native per-user
installation completed, and first-run **Restore a backup** selected the real verified archive.
The recovery file moved privately between these disposable test machines, with all recording
stopped before recovery input. Restore displayed **Your Moss is ready**. **Sign in** accepted the
existing owner account and opened the same labelled sample Today view. The restored account
is proven; a restored planted module item and update rollback remain unproven.

## Restored-server update target

On that restored VM, the native tray's **Check for updates** offered the real task-only signed
test release, version 7.0.1. **Update now** immediately showed **Moss needs your help to finish the
update.** with details `app_update_recovery_needed`. A read-only probe found that the generated
update plan targeted a nonexistent `default` instance: no update journal was created, the active
version remained 7.0.0, and the existing server and database were still running. This attempt did
not reach the deliberately failing migration and is not a rollback pass.

The desktop updater now selects the open local server, then the last local choice, with the
original default as its fallback. A plan-generation regression reproduced `default` versus the
expected restored instance before the fix and passed afterward, including a different open local
server and an invalid traversal identifier. All **13 desktop library tests**, **41 Windows package
contracts** and **70 app-map/workflow checks** passed locally. Installed replay remains pending.

## Update completion capture

The original bundled-package VM then exercised the same test release from its default instance.
The actual desktop progress reached **Updating your data**. Fixed-name journal checkpoints
recorded `migrate-intent`, `rollback-intent`, `member-rolled-back` and `rolled-back`; the selected
version remained 7.0.0, one server and ten database processes were running, and the updater process
had exited. The desktop nevertheless continued showing progress. No successful failure message
or planted-data retention is claimed from this run. A later diagnostic Stop through the real tray
returned to Servers, which showed version 7.0.0, Stopped, and a Verified backup.

The updater captured stderr through a pipe while restarting detached processes. Its Windows
entry point now applies the launcher's existing standard-handle inheritance safeguard before
starting any children. A Windows-only regression exercises a captured parent that exits while
its child stays alive, with a guard-bypass control, and stops only that fixture child afterward.
The initial PowerShell fixture exited too early to exercise capture. The corrected native
test-executable fixture and its guard-bypass control passed on Windows in Actions run
`47155800088`. Installed replay remains pending.

## Integration with current main

The coordinator approved merging main into this task branch without rewriting its history.
Main's existing-local-server discovery remains available as `Updates::from_store`. The desktop's
`for_server` first selects an existing open or last local server, then delegates to that discovery;
it never targets a missing default instance. The regressions cover both restored-server paths,
a different current local server, invalid and missing identifiers, and no existing local server.
Main's update-check error reporting, Linux restored-instance setup, and related app-map text are
retained alongside the Windows descriptions.

After integration, **16 desktop library tests**, **8 launcher library tests**, **16 staging tests**,
**41 Windows package contracts**, and **70 app-map/workflow checks** passed locally; the supplied
package negative controls passed. One inherited display-dependent desktop test remained ignored.
The native desktop binary also passed `cargo check`. This is local integration evidence; the
merged Windows installer and its remaining GUI journeys still require the final run.

## Identity and module-path installer replay

Actions run `47141330715` built the interim installer from
`89b667c2900a40963c27aa09c978b375d32c382e`. Installer size: 55,503,772 bytes. SHA-256:
`7311d90ffb4c5a45d5a1e9a21c1c380ae4db33c06977cab3a9802dae8b213a55`.
This source includes the fresh-owner bundle bootstrap fix from `dcc686b2c`, as confirmed by
Git ancestry; its remaining module failure cannot be attributed to omitting that change.

The second VM was reset from a clean pre-Moss snapshot, including matching firmware and TPM
state. Edge's uncommon-download warning and Unknown publisher were recorded, followed by the
native per-user installation. Setup reported disk encryption Unknown. The real recovery export
and three-word confirmation completed privately, and the disposable owner account was created.
All recording stopped before recovery or password input.

The actual Tasks page still displayed **SAMPLE DATA** and
`/api/modules/catalog-view answered 503`. A screenshot records this failure. A read-only metadata
probe found module settings with a recorded administrator and the module catalog table, but no
activation row. The database-path correction alone has therefore not established working module
startup. Subsequent process-level diagnosis is separate from GUI acceptance evidence. No healthy
Tasks, planted-item backup or planted-item restore pass is claimed for this installer.

The merged-source Windows workflow `47158055140` has passed the assigned-network setup identity,
canonical database-path, restored-server update-target and captured-updater regression steps.
Its installer build and installed package gate passed; its GUI replay is still pending. Cancelled
Mac jobs that never obtained a runner were rerun after their workflows finished; they are not
recorded as product failures.

## Windows module file flush boundary

A separate process-level capture of the interim installer reached the exact bootstrap error
`Module startup failed: Access is denied. (os error 5)`. No catalog activation row had committed.
This capture classifies the startup error; it does not count as a healthy GUI run.

The module lifecycle flush opened each file for reading before calling `sync_all`. A native
Windows `FlushFileBuffers` control on a disposable public file failed with OS code **5** for
a read-only handle and succeeded with OS code **0** for a read/write handle. The installer also
made published files read-only before flushing them, so changing the handle alone is insufficient.

Windows module installation now flushes the writable staging tree with read/write handles, then
publishes the files and marks them read-only. Snapshot flushes use the same Windows handle
correction. Other operating systems retain their previous flush order and access mode. The
first-start bundle regression now reopens a new host before checking retained user data and
catalog choices; the Windows package workflow runs the offline bundle suite natively after
building the release programs.

Local checks passed: **8 offline-bundle tests**, including fresh activation, updates and a real
host reopen with retained data, and **1 lifecycle recovery test**. The **70 app-map/workflow
checks**, **41 Windows package contracts**, supplied package negative controls, changed-file
Rust formatting and Prettier checks also passed. The native Windows bundle regression and a
corrected installed GUI replay remain pending.

## Two-VM sharing replay after the identity fix

The interim `89b667c29` server retained its disposable owner; a second VM was reset to its clean
pre-Moss snapshot and installed the merged-source `760a18de1` client through Edge and the native
per-user installer. Both packages predate the module file-flush correction.

With Sharing **Off**, the client’s actual **Another computer** connection reported
**Moss isn’t answering at this address**. Refusing the source VM’s real Windows elevation prompt
kept Sharing Off and displayed **The firewall did not allow Moss. Try again.** The client still
could not connect. Retrying and approving the prompt changed the source to **On / Allowed**.
The client then displayed **Does this match?**; its complete certificate fingerprint matched
the source’s Sharing screen. Clicking **It matches** and signing in with the existing disposable
owner reached Today. Today remained labelled sample content because this interim server still
has the separately diagnosed module startup failure.

Turning Sharing Off through the real GUI and approving its Windows prompt changed the switch
to Off. On the client, **Switch server → Open** then reported **Moss isn’t answering at this
address**. This establishes remote sign-in while enabled and denied access after disabling;
it does not establish healthy module data. The separate read-only firewall metadata fixture
failed during this replay, so no new rule-count result is claimed. The earlier recorded Off and
uninstall cleanup result remains separate.

Three short recordings cover the clean client installation, refused elevation and certificate
confirmation. All recording stopped before password input. Cropped screenshots show the refusal,
On / Allowed, matching fingerprints, remote Today and the final Off/access-refused pair without
private network addresses. Both VMs were sent a normal Windows shutdown after this active check.
