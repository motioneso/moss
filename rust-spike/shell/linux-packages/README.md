# Unsigned Linux launcher packages (phase 7 part 13)

Build from `~/Jarv1s`. This is a preview installer, not a signed release. Native signing belongs
in part 17b. Supported qualification targets are Ubuntu 24.04 and Fedora 45 on x86_64.

## Layout and lifecycle

The system package owns `/usr/bin/moss`, its desktop software metadata, the installer helper,
and a read-only seed under `/usr/lib/moss-launcher/seed/<version>`. On first launch the existing
version installer copies the seed into `~/.local/lib/moss/versions/<version>` and writes the
`current` selector. Data remains under `$XDG_DATA_HOME/moss`, normally `~/.local/share/moss`.
Package reinstall and upgrades never change an existing selector: database updates must use
part 8's staged update protocol. Old versions remain available until explicit uninstall.

New instance setup chooses a port, then invokes the installed helper through polkit before its
first server start. The helper registers the instance for package removal. On firewalld hosts
it saves the public token/port/zone receipt, writes the matching definition and reloads once
without assigning the service to a zone. Reprovisioning a changed port closes the old matching
assignments first. Runtime sharing still uses the existing server helper and never reloads.

Package removal stops registered ordinary-user services, closes firewall rules through the
existing ownership checks, removes matching definitions and receipts, and removes inventoried
program files. It retains database, vault, app data, OS key entries and public installer history.
Public installer history preserves the token for reinstall. A logged-out owner needs no user bus:
removal checks that its programs stopped and removes its matching login link offline. New
registry entries retain the numeric owner and home so cleanup also works after account deletion
when the home remains. If that UID belongs to a replacement account with a different home,
cleanup uses the recorded old home and GID, never the replacement user manager. Both program
homes are tracked separately. Live old programs still block offline removal. Quit the app window before removal;
removal refuses while an executable from its program folder is still running. There is no new
remove-data action in this part.

Declining approval during new-server creation shows the existing in-app setup error. Creation
tries to remove its unfinished new folder after stopping its database; retry from Create.
Reinstall bootstrap is a separate path: it prompts for retained instances with missing/stale
installer markers before the window opens. A decline prevents this launch, including remote
connections. The bootstrap asks the desktop notification service to explain that existing data
is kept and setup can be retried by opening Moss and authorizing it. Graphical delivery remains
part of D5 qualification. Malformed bootstrap setup records follow that same notification path.
If uninstall preserves an unlisted file in a version folder, use the file manager to move that
file somewhere safe and remove the leftover version folder before reinstalling that version.
Moss never silently replaces those files. A changed inventoried file also refuses removal;
keep a safe copy, restore the matching installed file, then retry removal. Removal can have
already stopped services and removed login entries before a program-file refusal.

## Builds

The workflow builds each native artifact on its own distribution in a disposable container.
Tools are approved for disposable CI only (t6n confirmation on 2026-11-29, citing Ben's
2026-11-16 free-tools ruling). No packaging tools are installed on the development box.

After building real shell programs and the pinned PostgreSQL bundle, stage without the old
fixed-path desktop runtime:

```sh
python3 rust-spike/shell/tools/stage-install.py --dist DIST --postgres POSTGRES --out STAGED
python3 rust-spike/shell/linux-packages/build.py --staged STAGED --version 7.0.0 --format deb --out OUT
python3 rust-spike/shell/linux-packages/build.py --staged STAGED --version 7.0.0 --format rpm --out OUT
```

The AppImage input is the upstream static type-2 runtime, SHA-256
`617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46`.
The fetcher verifies the digest before use. The upstream URL has a moving tag: replacement
bytes intentionally fail until a new digest is reviewed. Native package dependencies supply
GTK/WebKit helpers at their distribution paths.

**AppImage limitation:** creating/extracting a type-2 artifact does not qualify terminal-free
launch. This draft's AppImage uses the same distro-native desktop dependencies; it is not yet a
self-contained desktop runtime. The existing bundled WebKit closure requires absolute helper
paths. FUSE-free, no-chmod graphical startup and first-run installation remain unproven. Do not
publish this fallback as qualified or treat extraction as its release gate.

## Verification

`test_packages.py` exercises release-input boundaries, update selector retention, installer
receipt stability, foreign-definition refusals and all-version uninstall preflight.
`negative-controls.py` removes each new ownership/preservation guard in a scratch copy and
requires the same assertion to fail. These are policy
checks, not proof of a user's graphical installation.

The CI `scripted_lifecycle` jobs install with apt on Ubuntu 24.04 and dnf on a disposable
Fedora 45 systemd container. A fresh ordinary account opens the real Moss/WebKit window under
Xvfb, starts the packaged native server and bundled database, creates a generated test owner,
then logs out the owner, proves program removal without a user bus and fresh sign-in with
the same data after reinstall, and exercises removal after deleting the owner account while
retaining its home. Fedora runs real firewalld provisioning/removal and checks token retention. Ubuntu
also exercises the AppImage's extraction-mode window and native service lifecycle with distro
dependencies still installed. It does not substitute extraction for a graphical launch claim.
CI uploads bounded `result.json` evidence and a screenshot of the initial packaged window,
before creating the synthetic instance. It never uploads the fixture's private instance files.

Coordinator direction on 2026-11-29 permits this scripted proof while desktop VMs are unavailable.
The separate desktop software-tool install and graphical authorization remain **Not proven**,
blocked by D5 desktop VMs not being set up yet. QEMU was approved on 2026-11-25; the
Coordinator will arrange those machines. This task must not set them up. Also unproven:
declined/unavailable polkit, the first-instance Rust installer call, notification delivery,
AppImage firewall integration, removal of a runtime-opened sharing rule, and native removal
with the original owner session or Moss window still open. Policy tests are not native proof
of those paths. The UID-reuse lifecycle instead starts an unrelated replacement user manager
and verifies its same-named fixture service keeps running.

For the named graphical gate, use a fresh standard-user desktop VM, separately for each distro.
The runner refuses an existing Moss data/program directory. It never installs/removes through
a CLI and never starts the launcher: the VM operator uses the desktop software tool and app
menu. Use generated test accounts only. Do not capture recovery words or credential files.

```sh
pnpm test:rust-phase7-linux-packages --fresh-vm --package PACKAGE --evidence NEW_EVIDENCE_DIRECTORY
```

The runner checks the real package database, native server, owner signup, service shutdown,
retained fixture, fresh signin after reinstall, and the original public firewalld token. Keep
its command, exit code and `result.json`, plus screenshots of the software tool's install and
remove result. A failed/interrupted run leaves `complete: false`. Revert the VM snapshot after
the run. The runner leaves the reinstalled fixture available for inspection.

The Ranger hold prohibited local runs at the outset; t6n lifted it on 2026-11-29. Local checks
must stay small while builders share the box: one build at a time, one build job and one test
thread. Native builds and the lifecycle run stay in CI. Review awaits the scripted lifecycle
runner and native platform CI; a passing package-contract job alone is insufficient. The PR
and proof must list the D5 graphical gap and the AppImage qualification limits above.
