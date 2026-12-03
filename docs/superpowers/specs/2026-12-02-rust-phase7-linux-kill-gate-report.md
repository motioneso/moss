# Rust phase 7 Linux kill gate (JS-455)

Status: the native lifecycle checks and requested post-JS-457 reboot repeat are complete.
Both six-fix native packages pass restore, planted-data rollback, sharing and graphical
removal/reinstall. Both post-merge local runtimes load Tasks first time after reboot.
This is bounded Linux evidence, not a complete release-package `phase7_kill_gate_linux` pass:
fresh-owner real Today and a single combined CI package remain unqualified.
This is the unsigned Linux run; macOS and Windows are separate tasks.

## Machines, packages and evidence

- Checklist: [phase 7 plan, kill gate and D5/D7](../plans/2026-11-25-rust-phase7-plan.md).
- Ubuntu 24.04.4 Desktop and Fedora Workstation 45-1.4, x86-64, QEMU/KVM on the build box.
  Downloaded ISOs matched their official SHA-256 checksums. Each native repeat reset its clean
  desktop snapshot; neither final repeat had Moss user data before first launch.
- The current packages are revision-suffixed assets in the
  [fixed Linux test release](https://github.com/motioneso/moss/releases/tag/rust-phase7-linux-fixed-js455-20261202),
  built from `1dd83539167210600fbfce435703d34c611909d8` by
  [run 46951257115](https://github.com/motioneso/moss/actions/runs/46951257115).
  All eight jobs passed, including both native builds, all four contract jobs and both scripted
  lifecycles. These packages do not include JS-457.
- DEB SHA-256: `97c3175696c4e1d2db0cca83eb6fa1169a96af2b1744cd04fe75870d6cd67d50`.
- RPM SHA-256: `8045e3f1ab4f40b48115952e050f263c934b1c07230d30306bd315789553114c`.
- Screenshots and real short recordings are under `/mnt/unity-nvme/scratch/js-part18/`.
  The single recipe proof is **Rust phase 7 part 18 (Linux): fresh-machine kill gate on Ubuntu
  and Fedora VMs · Proof**, artifact `rust-phase-7-part-18-lin-cc8d`, version 31.
  Credentials and recovery words are excluded from published proof and this repository.

## Current native results

| Required proof                                                                   | Ubuntu 24.04                      | Fedora 45                         |
| -------------------------------------------------------------------------------- | --------------------------------- | --------------------------------- |
| Clean reset; browser download; graphical software-tool installation              | Passed                            | Passed                            |
| Fresh owner, real Today and first Tasks after the module repair                  | Pending                           | Pending                           |
| Disk-encryption status on the unencrypted VM                                     | Off, shown in earlier fresh setup | Off, shown in earlier fresh setup |
| First-run restore of verified backup; existing owner sign-in; both planted tasks | Passed                            | Passed                            |
| Refuse restored-computer setup, retain data, then approve Finish setup           | Passed                            | Passed                            |
| Signed N+1 fails migration; old version and both planted tasks survive           | Passed                            | Passed                            |
| Graphical Sharing refusal, approval and Off; second VM blocked/allowed/blocked   | Passed                            | Passed                            |
| Off and graphical removal erase own rules, retain foreign rules and data         | Passed                            | Passed                            |
| Graphical reinstall reopens both planted tasks                                   | Passed                            | Passed                            |
| Installer preloads service; exactly one install-time reload; runtime adds none   | N/A                               | Passed on native reinstall        |
| First Tasks after reboot on post-JS-457 local runtime, without Try again         | Passed                            | Passed                            |
| Screenshots and short real recordings                                            | Retained                          | Retained                          |

The native lifecycle rows use the unchanged CI payloads and installed cleanup helpers; the
post-merge reboot row uses the local runtime described below. Test-feed configuration and
firewall control fixtures are explicit instrumentation; product install, restore, update,
permission and removal actions use the graphical console.

Both final native installations restored the same verified encrypted Fedora archive, SHA-256
`fafc1e9b1c12b5b63fb082bedc3b143f3b707e95d967c32f8605d6e5c4316e14`.
It contains **JS455 Ubuntu planted proof** and **JS455 Fedora planted proof**, originally created
through Tasks. Refusing the real setup prompt offered **Finish setup** without discarding the
restored data. Approval reached **Your Moss is ready**; the existing owner signed in and saw both.

Each native installation accepted its own signed 7.1.0 failure candidate. Every original seed
inventory digest was verified and all five native programs were byte-identical to that OS's CI
payload. Only version metadata, inventory and the deliberate `SELECT 1 / 0` migration changed.
The production release CLI generated its throwaway signing key in memory. Both UIs reported
**Update failed. Your previous version is running.** Both journals ended with
`old-database-stopped`, `migrate-intent`, `rollback-intent`, `member-rolled-back`, `rolled-back`;
7.0.0 remained selected, no pending pointer remained, and Tasks retained both planted items.

On Ubuntu, the ordinary Fedora user's connection was blocked after real Sharing refusal,
returned HTTP 200 after approval, and was blocked after approved Off. UFW stayed active and
retained the unrelated SSH rule, with no Moss port or marker after Off. Closing to the tray and
reopening displayed only Sharing. Actual graphical removal after rollback left the package
absent, user data and the foreign rule present, and the Moss rule absent. Graphical reinstall
of the same DEB and Start reopened Tasks with both planted items.

Fedora's real Sharing refusal, approval and Off likewise gave blocked, HTTP 200 and blocked
from Ubuntu. A monitored manual reload established a count of one before these runtime checks.
The count stayed one through sharing and actual graphical removal. Removal left no Moss service
definition, runtime assignment, permanent assignment or selected program; both foreign SSH
assignments and user data remained. Graphical reinstall of the same RPM added exactly one
install-time reload: the count became two, with one preloaded service definition, no assignments,
and both foreign SSH assignments intact. Start and Tasks reopened both planted items.

The final restore recordings are 30 seconds each; update-progress recordings are 45 seconds on
Ubuntu and 40 on Fedora. Each reinstall also has a 10-second retained-Tasks recording.
`ffprobe` validated all six files. Final rollback results and retained items have separate
screenshots; update-progress recordings alone are not presented as proof of completion.

## Repairs exposed by the runs

Each repair has a reproduced failing regression and a passing repaired check.

1. **Updater packaging and honest checks:** the original native payload omitted `moss-update`
   and claimed to be up to date without usable feed configuration. Packaging now inventories
   the updater; absent or invalid configuration reports failure with Retry.
2. **Restored update target:** the updater selected a nonexistent default instance after restore.
   It now anchors the shared-program update in an existing local instance and refuses to invent
   a local target for a remote-only server list.
3. **Background notifier removal:** graphical RPM removal mistook its own background notifier
   for a visible window. Cleanup stops only the matching installation's ordinary-owner notifier
   through a pinned process handle, retaining live-window and foreign-notifier refusals.
4. **Restored Linux package setup:** restored instances skipped package-time firewall preparation.
   Restore now prepares the actual published destination and port before first start. Refusal
   preserves restored data and offers Finish setup. Runtime Sharing does not run this installer.
5. **Linux tray reopen:** GTK's queued parent reveal exposed the inactive setup view above the
   server. The inactive view now opts out of parent `show_all`; the real GTK regression tests
   both selected views. macOS and Windows retain their existing visibility calls.
6. **Retained update metadata:** graphical removal after rollback rejected the candidate's required
   `build.json`. Cleanup accepts that exact inventory filename while preserving digest, path and
   running-process checks. Changed metadata still refuses before deletion.

## Earlier supporting proof and post-merge repeat

Earlier native packages from [successful run 46923527500](https://github.com/motioneso/moss/actions/runs/46923527500)
proved both scripted lifecycles and actual reboot, graphical login and retained planted data.
They precede the sixth repair and do not qualify the current package's cleanup.
Earlier Fedora setup monitoring separately measured one manual control plus exactly one fresh
setup reload, with no runtime sharing or removal reload.

The original fresh-owner flows opened Today with sample data or loading errors. JS-457 owns
module bootstrap and bounded shared GET retries; this branch does not duplicate that work.
An earlier Fedora first Tasks load after rollback and reboot also failed with own-server 429s;
its explicit **Try again** recovered the planted task. The exact original failing request was
not captured. These are failed first-load checks, even though data survived.

Local combined rehearsals using JS-457's optimized `c6725aa87` server created the Ubuntu planted
item through Tasks, verified its backup, restored it onto clean Fedora, created the Fedora item,
verified a second backup and restored both items onto clean Ubuntu. Both restore directions
passed as local rehearsals. A later clean Ubuntu combined DEB and a Fedora server-only
replacement also loaded Tasks first time after actual reboot, without Try again, retaining their
planted items. These contain local replacements and are not final native or post-merge proof.

After JS-457 merged as `dcc686b2c8f51942177d5f624eac3c6a49134826`, the production build script
rebuilt app, server and web from main plus this branch's six fixes. The clean combined source
tree was `b2ec533cbecb987a49de2dd37814a6e381e01f61`. This was a local runtime overlay on each
retained native installation, preserving its native database, updater and installer helpers;
it was not a new CI DEB/RPM installation. All 26 replaced files matched the revised inventory.
The app SHA-256 was `e440391570e9901811bee32088c1509663845cae22904a50d985bc590c424567`;
the server SHA-256 was `2d89aa63b021b574e02f478e8dc20b3b25e68cfde01733ee5c4d5f4a3f9f4619`.

Each VM then actually rebooted, completed graphical OS login and opened Moss on Today.
The first Tasks click loaded **Tasks are up to date** without Try again, retaining both planted
items. Each 40-second recording covers that first navigation and the retained items; `ffprobe`
validated both files. Ubuntu ran first and was shut down before Fedora started; Fedora was
shut down immediately after its recording. Both are off. Today still displayed sample data,
so this repeat does not qualify real Today or a fresh-owner journey.

## Checks and review

Refreshed in this work: 16 staged-install tests, 29 native-package tests, 15 package negative
controls, 22 app-map tests and 47 workflow-deadline tests passed. Report formatting and
`git diff --check` passed. The refreshed desktop library passed 13 tests (one display test
ignored); the explicit real GTK display run then passed that remaining regression.

Safe focused commands, from the task checkout of `~/Jarv1s`:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/tools -p test_install.py -v
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/linux-packages -p test_packages.py -v
PYTHONDONTWRITEBYTECODE=1 python3 rust-spike/shell/linux-packages/negative-controls.py
pnpm exec vitest run tests/unit/app-map-integrity.test.ts tests/unit/ci-phase-deadlines.test.ts
RUSTUP_HOME="$HOME/.rustup" CARGO_TARGET_DIR="/media/$USER/Downloads/unity-scratch/js-part18/cargo-target" cargo +1.95.0 test --locked --manifest-path rust-spike/shell/Cargo.toml -p moss-app -j 1 --lib -- --test-threads=1
RUSTUP_HOME="$HOME/.rustup" CARGO_TARGET_DIR="/media/$USER/Downloads/unity-scratch/js-part18/cargo-target" xvfb-run -a cargo +1.95.0 test --manifest-path rust-spike/shell/connect/Cargo.toml --lib view_visibility::tests::parent_reveal_preserves_the_selected_view -j 1 -- --ignored --test-threads=1
```

No foundation gate, production instance or live development database was used for these checks.

The first read-only Claude review of `365797e` found no blocker or major issue. Its minor
notifier notes concern stopping alerts before a visible-window refusal, an unavailable owner
service manager, and deleted executable paths. Those remain outside the reproduced graphical
removal repair. Final read-only review of `6c6ba4f4b` found one major documentation issue:
the update map promised a successful feed check on every path, but a manual tray check without
an eligible local server still reports up to date without checking. The map now limits that
promise to an installed program with an existing local server. Runtime bytes are unchanged.
The coordinator authorized a third review round for the corrected final commit. The review
result is recorded on the task against that commit before ready.

Minor review limits remain: quitting after refused restored-computer setup loses that window's
Finish setup retry, and graphical reinstall does not recover that pending preparation. The real
GTK parent-reveal regression passed locally but has no CI step that runs the ignored test.
The release note was narrowed to the demonstrated setup, update-check and removal behavior.
The requested evidence and cargo-target locations remain on the designated scratch disks;
moving the cargo target under the home folder would violate this run's storage constraint.

## Not proven

- Backup creation and verification on the final native payload: the restored, verified archive
  was created during the explicitly local combined rehearsals. Native restore is proven.
- Complete Linux kill-gate pass on either distribution: fresh-owner real Today and a single
  combined CI-built DEB/RPM containing JS-457 have not been qualified. The completed post-merge
  first-Tasks repeat used a local app/server/web overlay on the qualified native installation.
- Production release discovery: unsigned previews have no production feed or pinned production key.
  Update checks here use an explicit throwaway test feed; real feed signing belongs to part 17b.
- Real package signing, macOS, Windows and AppImage qualification, outside this Linux run.
