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
it saves the public token/port/zone receipt, writes the matching `moss-<uid>-<instance>`
definition and reloads once without assigning the service to a zone. The account id keeps each
account's `default` server apart; the server derives the same name from the folder owner.
The sharing firewall gate writes a receipt in the helper's format and the real server assigns
it on Ubuntu with firewalld. Root accepts a firewalld rule record only when it names the
owner's own service, and reads owner files without following links or blocking. Reprovisioning a changed port closes the old matching
assignments first. Runtime sharing still uses the existing server helper and never reloads.

Package removal stops registered ordinary-user services, closes firewall rules through the
existing ownership checks, removes matching definitions and receipts, and removes inventoried
program files. It retains database, vault, app data, OS key entries and public installer history.
Public installer history preserves the token for reinstall. A logged-out owner needs no user bus:
removal checks that its programs stopped and removes its matching login link offline. New
registry entries retain the numeric owner and home so cleanup also works after account deletion
when the home remains. If that UID belongs to a replacement account with a different home,
cleanup uses the recorded old home and GID, never the replacement user manager. Both program
homes are tracked separately. A recorded home now owned by a different account is skipped with
a warning and its record kept. A stale bus socket does not count as a running user manager. Live old programs still block offline removal. Quit the app window before removal;
removal refuses while an executable from its program folder is still running. There is no new
remove-data action in this part.

Declining approval during new-server creation shows the existing in-app setup error. Creation
tries to remove its unfinished new folder after stopping its database; retry from Create.
Reinstall restores retained instances in the package's own install step, from the root-owned
install records: receipt, definition, one reload, then the installed marker. Launch never asks
for authorization. An instance the install step could not restore (owner or home changed,
firewall stopped, unreadable settings) still opens; its setup is logged as pending and sharing
it stays unavailable until the package is reinstalled. If the launcher itself cannot start, it
asks the desktop notification service to say data is kept; graphical delivery is part of D5.
If uninstall preserves an unlisted file in a version folder, use the file manager to move that
file somewhere safe and remove the leftover version folder before reinstalling that version.
Moss never silently replaces those files. A changed inventoried file also refuses removal;
keep a safe copy, restore the matching installed file, then retry removal. Removal can have
already stopped services and removed login entries before a program-file refusal.

## Builds

The workflow builds each native artifact on its own distribution in a disposable container.
Packaging tools run only in disposable CI. No packaging tools are installed on the development box.

After building real shell programs and the pinned PostgreSQL bundle, stage without the old
fixed-path desktop runtime:

```sh
cargo +1.95.0 build --locked --release --manifest-path rust-spike/update-switch/Cargo.toml
python3 rust-spike/shell/tools/stage-install.py --dist DIST --postgres POSTGRES --updater "$CARGO_TARGET_DIR/release/moss-update" --out STAGED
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
retaining its home. A second account sets up its own `default` server beside the first, and
reinstall restores both accounts' servers in the package install step before any launch.
Fedora runs real firewalld provisioning/removal and checks token retention. Ubuntu
also exercises the AppImage's extraction-mode window and native service lifecycle with distro
dependencies still installed. It does not substitute extraction for a graphical launch claim.
CI uploads bounded `result.json` evidence and a screenshot of the initial packaged window,
before creating the synthetic instance. It never uploads the fixture's private instance files.

This scripted proof stands in while desktop VMs are unavailable. The separate desktop software-tool install and graphical authorization remain **Not proven**,
blocked by D5 desktop VMs not being set up yet. Also unproven:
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

Local checks stay small: one build at a time, one build job and one test thread. Native builds
and the lifecycle run stay in CI. Review awaits the scripted lifecycle
runner and native platform CI; a passing package-contract job alone is insufficient. The PR
and proof must list the D5 graphical gap and the AppImage qualification limits above.
