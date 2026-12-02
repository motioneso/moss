# Rust phase 7 Linux kill gate (JS-455)

Status: in progress. Neither Linux distribution has passed `phase7_kill_gate_linux`.
This report covers unsigned Linux packages only; macOS and Windows are separate runs.

## Inputs

- Checklist: [phase 7 plan, kill gate and D5/D7](../plans/2026-11-25-rust-phase7-plan.md).
- Targets: Ubuntu 24.04 Desktop and Fedora Workstation 45, x86-64, under QEMU/KVM.
- [Staged unsigned test release](https://github.com/motioneso/moss/releases/tag/rust-phase7-linux-kill-gate-js455-20261202), with package checksums.
- Packages: native Ubuntu and Fedora artifacts from [successful CI run 46795132937](https://github.com/motioneso/moss/actions/runs/46795132937), revision `45db9baa2b09b758ed90be495cebc76218d8ca8b`.
  Its entire source tree matches the task's merged base `204ee3b7a46f9f9fe2a3d91a197878d71740a8a0`
  (`git diff --name-only` returned no paths). Existing CI success is provenance, not a fresh graphical gate result.
- OS images: Ubuntu 24.04.4 Desktop and Fedora Workstation Live 45-1.4.
  Both downloaded ISOs match their official published SHA-256 checksums.

## Fresh-machine results

| Required proof                                                    | Ubuntu 24.04 | Fedora 45 |
| ----------------------------------------------------------------- | ------------ | --------- |
| Clean installed desktop snapshot and reset before run             | Pending      | Pending   |
| Download from staged release; graphical software-tool install     | Pending      | Pending   |
| This computer; owner creation; sign-in; Today                     | Pending      | Pending   |
| Real disk-encryption status                                       | Pending      | Pending   |
| Verified backup and first-run restore onto a second fresh machine | Pending      | Pending   |
| Failing N+1 migration; previous version and planted data survive  | Pending      | Pending   |
| Real graphical sharing authorization: approve and refuse          | Pending      | Pending   |
| Second-machine access while on; refusal and off deny access       | Pending      | Pending   |
| Off and uninstall remove own rule, retain foreign rules           | Pending      | Pending   |
| Install-time firewalld preload/reload; no runtime reload          | N/A          | Pending   |
| Reboot and graphical sign-in                                      | Pending      | Pending   |
| Screenshots and short recording                                   | Pending      | Pending   |

## Checks executed for this task

From `~/Jarv1s`, both commands returned exit code 0:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/linux-packages -p test_packages.py -v
PYTHONDONTWRITEBYTECODE=1 python3 rust-spike/shell/linux-packages/negative-controls.py
```

The first passed 27 package contract tests. The second observed the corresponding assertions
fail with installer guards removed. These checks do not prove graphical installation,
authorization, backup, restore, update rollback or cross-machine access.

## Not proven

All pending rows above remain unproven. No Linux kill-gate pass is claimed.
No production instance or live development database is part of this run.
Real package signing, macOS, Windows and AppImage qualification are outside this Linux run.
