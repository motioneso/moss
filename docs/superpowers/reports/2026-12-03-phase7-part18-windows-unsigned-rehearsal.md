# Phase 7 part 18: Windows unsigned rehearsal

Task: JS-459. Gate: `phase7_kill_gate_windows (unsigned rehearsal)`.

**In progress. No Windows kill-gate pass is claimed.** This is separate from the signed exit
gate. Expected SmartScreen warnings are recorded, not treated as signing defects. The checklist
is the [Phase 7 plan](../plans/2026-11-25-rust-phase7-plan.md), row 18 and the kill-gate section.

## Machines and evidence

Two independent Windows 11 Enterprise evaluation x86-64 installations run in QEMU/KVM on the
approved build box. Each has its own sparse disk, UEFI and TPM state. Fresh runs reset the disk
and matching firmware/TPM to a pre-Moss snapshot. Runs use a standard local user; native elevation
uses a separate disposable administrator. Corrected replays use at most 8 GiB RAM per VM.
Internet adapters are separate from the private network used for the second-machine check.

Media came from Microsoft's [Windows evaluation page](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise).
ISO: 8,225,329,152 bytes; SHA-256
`bc3f24086ebadc94489066b5ad78089e2cf5c3491e90e790bb81a2b199c10e38`.

Moss acceptance steps use actual desktop clicks and keyboard input. Read-only metadata probes
are labelled separately. Screenshots, recordings and command output are in the recipe artifact
`rust-phase-7-part-18-win-7491`, titled with this task's full title followed by **· Proof**.
Small proof files are under `/mnt/unity-nvme/scratch/js-part18-win/`; large files and private
fixtures stay outside the worktree. Recording stops before password or recovery input.
The interim recovery file was removed before the corrected fresh run.

## Current results

These results belong to the package versions named below. The remaining data journeys are
being replayed on the module-flush-corrected installer.

| Check                                    | Observed result                                                                                                      |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Download and per-user installation       | Pass on both shipped-package VMs and corrected replays; Edge reports uncommon download and Unknown publisher         |
| This computer, owner and sign-in         | Newest installer completes recovery confirmation and owner creation; Today opens and Tasks loads its real empty list |
| Disk encryption                          | Setup explicitly reports Unknown                                                                                     |
| Back up now and Verify                   | Newest installer saves a real task, creates a 28,675,338-byte archive and marks it Verified                          |
| First-run Restore on a second fresh VM   | Your Moss is ready; existing owner can sign in; no planted module item yet                                           |
| Failing update                           | Older build rolls back internally, but progress stays open; final failure message and planted-data retention pending |
| Real Windows sign-out/sign-in and reboot | Pass: Task Scheduler starts one server with no desktop app                                                           |
| Stop until Start                         | Pass: Stop survives real Windows logon; Start returns to Running                                                     |
| Sharing refused and approved             | Pass: refusal keeps Off with actionable error; approval shows On / Allowed                                           |
| Second-machine access                    | Pass on identity-fixed interim server: matching certificate code, owner sign-in and Today; reconnect fails after Off |
| Off and uninstall cleanup                | Earlier corrected build removes its own rule and stops server/database; foreign and unrelated rules remain           |

## Package provenance

All installers are unsigned test builds. The initial JS-447 package was tested unchanged.

| Package                             | Source and Actions run                                                                                                | Installer bytes / SHA-256                                                                  |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Shipped JS-447 / PR #4539           | `65918fea195449edbe3d4a11c2d7e39875573a33`; `47038709771`                                                             | 46,008,418 / `7287cc9e348bb10f556f62bdd15889f0b235f0ebc06b9f050e8299fdb75754ad`            |
| First corrected                     | `c88f2021dfaf3463356cb869dca63bc99146700f`; `47097819539`                                                             | 48,136,694 / `b533cc30a4fd75f6a8d2af0538067a66ae1e0e688ffbc4448067cf8648a90c32`            |
| Bundled replay                      | Branch `88b517acb6a2a8a4cf5a56d70781626f797d1afb`, CI merge `ced5b3183b029eec797012dc59ff423948ec7d3d`; `47113261197` | 55,500,981 / `fcd7b777662445be584867f3341384907bd96849a8f696e2e195375437cdfee7`            |
| Identity/module-path interim server | `89b667c2900a40963c27aa09c978b375d32c382e`; `47141330715`                                                             | 55,503,772 / `7311d90ffb4c5a45d5a1e9a21c1c380ae4db33c06977cab3a9802dae8b213a55`            |
| Merged-source client                | `760a18de1a662afefd6e95223a9bc0383faa80ef`; `47158055140`                                                             | Installer build and installed package gate passed; used for the clean remote-client replay |
| Module-flush correction             | `ebf68c5049530b6174aa91618b1a64c86ccf7e84`; `47185221193`                                                             | 55,506,370 / `f63128548c92b35a21ca82d8495691e94905aef344688b17f415a517cbc46028`            |

The interim source includes the Linux owner-setup bootstrap fix `dcc686b2c`, confirmed by Git
ancestry. Its Tasks failure therefore persists despite that fix.

## Failures found and fixes

| Real failure or package defect                                                         | Change and verification                                                                                                                                                                                                                            |
| -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Initial database reached ready after 250,677 ms, beyond the 180-second deadline        | First creation allows 600 seconds; ordinary restarts keep 180. The observed-delay regression fails before and passes after                                                                                                                         |
| Installed desktop updater absent                                                       | Build, stage and require `moss-update.exe`; two package regressions fail before and pass after                                                                                                                                                     |
| Required first-party modules omitted from Windows server build                         | Embed the existing offline bundle and install both declared Wasm targets; package wiring regression fails before and passes after                                                                                                                  |
| Back up now says the backups folder is not reachable                                   | Convert canonical verbatim drive paths before private-directory validation, retaining path components; Windows regression and real Verified backup pass                                                                                            |
| Fresh identity names only loopback; second VM gets `host_refused`                      | Setup, Restore and Docker import share assigned-IPv4 discovery for certificate names and request policy; local pre-fix HTTP 421 regression, native Windows test and real two-VM sign-in pass                                                       |
| Module credential request rejects canonical instance path                              | Reuse the launcher's database-root conversion; installed probe returns ordinary path exit 0 versus verbatim exit 1, with credential output discarded; native path regression passes                                                                |
| Restored VM update targets missing default instance                                    | Select an existing open/last local server, then main's existing-local discovery. Plan regression fails before and passes after; native Windows test passes                                                                                         |
| Update has rolled back and restarted the old server, but desktop progress remains open | Clear inherited Windows standard handles before updater children start; native capture test and guard-bypass control pass in run `47155800088`; final GUI replay pending                                                                           |
| Interim module startup says Access is denied (OS error 5), with no activation row      | Flush writable staging before publishing read-only files; shared Windows flush uses read/write handles. Native control: read-only flush fails with code 5, read/write succeeds; local and native bundle tests pass, corrected GUI Tasks saves data |

The Windows network proof now checks setup's actual identity instead of replacing its certificate
and trusted origins. It requires positive OpenSSL address-match text: the real mismatch control
also exited 0, so process exit alone was insufficient.

Windows module-flush changes retain the prior Unix flush order and access mode. The first-start
bundle test now drops and reopens a fresh host before checking retained data and catalog choices.
The Windows workflow runs the offline bundle suite natively after the release build.

On the module-flush-corrected fresh VM, recovery export, the three-word check and owner creation
completed through the desktop. Today opened, and Tasks loaded its real empty list. A new list,
Windows rehearsal, and task, JS459 Windows restore sentinel, were saved through Tasks. Back up
now created a 28,675,338-byte archive and Verify marked it Verified. The archive was transferred
unchanged to staging for the second fresh machine; its checksum is in the proof.

## Observed GUI journeys

The first corrected build completed recovery export and its three-word challenge privately,
owner creation and sign-in. Its real Windows sign-out/sign-in and reboot checks each found one
server and no desktop process before Moss was opened. Stop disabled the logon task and left both
server and database down across another logon; Start returned the server to Running.

The bundled build created and verified a real backup through Backups. A second VM reset from its
pre-Moss baseline installed the same package, selected that archive in first-run Restore and
reached Your Moss is ready. The original owner signed in. Both machines still had unavailable
modules, so this does not prove a restored planted item.

On the restored machine, Update now immediately reported `app_update_recovery_needed`; its plan
named a nonexistent default instance and created no journal. On the original machine, the same
task-only 7.0.1 feed reached `migrate-intent`, `rollback-intent`, `member-rolled-back` and
`rolled-back`. Version 7.0.0 and the old server were running afterward, but the desktop remained
on Updating your data. Neither attempt proves the required final message or planted-data check.

For the new sharing replay, the interim identity-fixed server retained its disposable owner.
The clean second VM installed the merged-source client. Off and a refused real elevation prompt
each prevented connection. Approval changed the source to On / Allowed. The client showed
Does this match? with the complete fingerprint matching the source's Sharing screen. It matches
and owner sign-in reached Today, still labelled sample content. After actual Sharing Off and its
Windows approval, Switch server → Open on the client reported Moss isn't answering at this
address. Three recordings cover installation, refusal and certificate confirmation.

The earlier corrected-build cleanup check independently found zero owned rules after Off, then
no installed launcher, server or database after native uninstall. A harmless foreign rule and
both Windows-created unrelated desktop block rules remained. The latest metadata fixture was
not accepted by the console helper; no new rule-count result is claimed for that replay.

## Checks

The latest local checks passed: **8 offline-bundle tests**, **1 lifecycle recovery test**,
**16 desktop library tests**, **8 launcher library tests**, **16 staging tests**, **41 Windows
package contracts**, all supplied package guard-removal controls and **70 app-map/workflow
checks**. One inherited display-dependent desktop test was ignored. The native desktop binary
passed `cargo check`; changed-file Rust formatting and Prettier checks passed.

The native Windows assigned-network, database-path, restored-update-target, captured-updater
and backup-path regressions pass. Merged-source run `47158055140` passed its complete installer
build and installed package gate. Cancelled Mac jobs with no runner execution are rerun after
their workflows finish; they are not classified as product failures. The corrected module-flush
run `47185221193` passed all eight native Windows offline-bundle tests, installer creation and
the installed package gate. Its fresh GUI replay is in progress.

Main was merged with coordinator approval without rewriting history. Its `Updates::from_store`,
update-check errors and Linux restore/setup behavior remain alongside this task's `for_server`
selection and Windows app-map descriptions. Final read-only review remains pending.

## Not proven

- A planted module item restored through first-run Restore on the second fresh VM.
- The final failed-update message and retained planted data on the old cluster.
- Completed GUI replay of the newest correction.
- Real signing, signed-release validation or the final signed Windows exit gate.
