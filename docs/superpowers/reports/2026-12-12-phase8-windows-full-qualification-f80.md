# Phase 8 F80: fresh full Windows qualification attempt (JS-638)

**Partial delivery: no installer was built and no fresh installed qualification ran.**
The selected source is local main **`df0e59dea7d2caa6d83e6e861c51055b16a22b93`**,
also this task's starting commit. Both assigned ledger rows stay open; runbook
row 5 stays **Partly**. This uses the brief's one-session partial-delivery allowance.

Proof recipe: `rust-phase-8-follow-up-f-a61e`, titled **Rust phase 8 follow-up F80: fresh full Windows qualification on one build · Proof**. It contains this run's native receipt, cropped guest output, host checks and cleanup evidence.

## Package identity and build boundary

| Field                                         | F80 observation                                  |
| --------------------------------------------- | ------------------------------------------------ |
| Selected source                               | `df0e59dea7d2caa6d83e6e861c51055b16a22b93`       |
| Required target                               | `x86_64-pc-windows-msvc`                         |
| Release path inspected                        | `rust-spike/shell/windows-packages/ci-build.ps1` |
| Same-commit fixture path inspected            | `rust-spike/shell/windows-packages/ci-debug.ps1` |
| New installer                                 | **Not built**                                    |
| Installer SHA-256                             | **Unavailable: no F80 installer exists**         |
| Native compilation / installed runtime checks | **Not started**                                  |

[F39](2026-12-12-phase8-f39-windows-debug-adapters.md) and
[F68](2026-12-12-phase8-windows-first-launch-proof-f68.md) obtained their native
packages from GitHub Windows runners. Neither report supplies a ready local
MSVC build environment. The release script explicitly refuses outside disposable
CI and needs Visual Studio build tools, Rust, Python, Inno Setup, pinned database
and OpenSSL bundles, and the first-party bundle. The debug script additionally
requires an MSVC Rust host and the same-commit release stage. No CI job was
started or awaited, no older package was substituted, and no CI guard was bypassed.
GitHub CI was stalled according to the task brief. A local equivalent of that
disposable native build environment and its CI-only orchestration was not prepared
in this session; this is the build execution limit. The guest probe below is
separate evidence about the clean test copy, not proof that every local build
option is unavailable.

The existing local GNU cross-build script targets a different toolchain and cannot
supply this native package path. No Cargo command or target folder was created.
A native Windows build environment needs provisioning before the selected-source
installer can be produced. Visual C++ build tools come from Microsoft; Inno Setup
comes from its upstream project. No new tool was installed in this task.

## Fresh protected Windows prerequisite observation

Exported the **clean-browser-pre-moss** snapshot to task scratch and booted one
fresh disposable overlay. The source snapshot was not modified. Boot clearance
recorded zero other running VMs and the required memory margin; a separate
12 GiB memory guard was active. A preflight script was transported on read-only
ISO media. The guest created no Moss account or instance.

The clock was resynchronized through the real administrator prompt, with the
approved private-file keyboard typer. At **2026-12-13T07:48:51.2936083Z**, the native receipt recorded:

| Native observation                                | Result                      |
| ------------------------------------------------- | --------------------------- |
| No Moss program folders                           | True                        |
| Antivirus / real-time / behavior protection       | Enabled / enabled / enabled |
| Downloaded-file / script protection               | Enabled / enabled           |
| Defender exclusions                               | 0; none added               |
| Get-MpThreat entries (not an event audit)         | 0                           |
| Signature version                                 | 1.465.72.0                  |
| Visual Studio locator / Visual C++ tools found    | False / False               |
| Inno Setup at checked standard locations          | False                       |
| Cargo / rustc / rustup on elevated preflight PATH | False / False / False       |
| Elevated preflight profile’s default Rust folder  | False                       |
| MSYS pacman at required builder path              | False                       |

These are bounded prerequisite probes, not an exhaustive disk inventory or an
installer pass. The clean test guest was not a provisioned native build environment.
The proof artifact retains the actual receipt, cropped guest output and shutdown
and scratch-disk cleanup evidence.

## Every Windows ledger row

All **38** rows in F43's Windows section are accounted for below. The references
name the earlier proof methods a fresh run must repeat; **none was repeated on
a new F80 package**. Missing execution is not a product failure or a pass.
The ship decision is inherited acceptance; physical/historical limits stay separate.

| Windows item                                             | Earlier report / method to repeat                                                                                                                                              | F80 result                               |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------- |
| `job:host:chat.extract-facts` (Windows)                  | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `module:connectors:write` (Windows)                      | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:connectors:email-monitor` (Windows)                 | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:connectors:email-refresh-imap` (Windows)            | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:connectors:email-refresh-sweep` (Windows)           | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:connectors:imap-sync` (Windows)                     | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:news:news-refresh` (Windows)                        | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:news:news-revalidate` (Windows)                     | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:host:connectors.email-refresh-dispatch` (Windows)   | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:host:notifications.digest.compose` (Windows)        | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:host:proactive-scan-source` (Windows)               | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | Not run: no F80 installer.               |
| `job:host:system.upgrade-check` (Windows)                | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:system.upgrade-notify` (Windows)               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:calendar:calendar-day-plan-apply` (Windows)         | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:connectors:calendar-monitor` (Windows)              | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:connectors:email-refresh-google` (Windows)          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:connectors:google-sync` (Windows)                   | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:connectors:google-sync-sweep` (Windows)             | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:connectors:outlook-calendar` (Windows)              | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:finance:finance.connect-poll` (Windows)             | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:finance:finance.sync-run` (Windows)                 | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:meetings:meetings.recording-notice` (Windows)       | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:chat.deliver-reminder` (Windows)               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:chat.heartbeat-notify` (Windows)               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:connectors.email-refresh-account` (Windows)    | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:connectors.google-sync-continuation` (Windows) | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:notifications.push.deliver` (Windows)          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:host:notifications.push.summary` (Windows)          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | Not run: no F80 installer.               |
| `job:commitments:commitments-extraction` (Windows)       | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — Accepted incomplete; implementation/scope and native result/control still needed.                                        | Not run: no F80 installer.               |
| `job:people:sync-person-memory` (Windows)                | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — Accepted incomplete; implementation/scope and native result/control still needed.                                        | Not run: no F80 installer.               |
| Unsigned installer Defender ship finding                 | [F69](2026-12-12-phase8-http-draft-warning-f69.md#unsigned-windows-ship-ruling) — Owner unsigned-shipping decision; no new runtime pass.                                       | Earlier acceptance retained; no new run. |
| Normal user manual Windows install                       | [F40](2026-12-12-phase8-f40-windows-manual-install.md) — Normal-user install and real first-run controls with protection on.                                                   | Not run: no F80 installer.               |
| Windows first launch console windows / foreground (F67)  | [F68](2026-12-12-phase8-windows-first-launch-proof-f68.md) — Untouched focus, visible windows, process inventory and real sign-in page.                                        | Not run: no F80 installer.               |
| Fresh full Windows qualification on one build            | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — All required installed rows on one selected package, with controls.                                                      | Not run: no F80 installer.               |
| Physical Windows hardware                                | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — Physical device stays with Ben.                                                                                          | Outside VM scope; not run.               |
| Native installer-owned lock timing                       | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md#live-host-lock-backup-proof) — Actual module-installer host-lock lifetime and failing contention; test holder insufficient. | Not run: no F80 installer.               |
| Original F23 Defender event history                      | [F40](2026-12-12-phase8-f40-windows-manual-install.md) — Original disk gone; new observations cannot recover old events.                                                       | Historical limit unchanged.              |
| Why F23 installer detection differs from F37             | [F40](2026-12-12-phase8-f40-windows-manual-install.md) — Independent matched fresh installs to isolate the historical detection difference.                                    | Not run: no F80 installer.               |

## Additional required installed journeys

The fresh-full row includes earlier passes outside the ledger's remaining-gap
list. They also remain **not run** on the selected source:

| Journey                                                    | Earlier report / method to repeat                                                                                                                                 | F80 result                |
| ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| Fixture owner setup and sign-in                            | F37/F19: real setup, fixture owner, authenticated catalog and account isolation.                                                                                  | Not run.                  |
| Backup create and verify immediately after setup           | [F15](2026-12-11-phase8-f15-windows-backup-fresh-install.md): real first run, first backup and verify, native lock watcher.                                       | Not run.                  |
| Backup with runtime host-lock and ordinary-file contention | F19: runtime path held across backup; ordinary user-file lock fails; release user-file lock and recover.                                                          | Not run.                  |
| Restore and corrupt/wrong-key refusals                     | [F12](2026-12-11-phase8-f12-windows-restore-sharing-voice.md): restored original owner; damaged archive and swapped words refuse.                                 | Not run.                  |
| Sharing enable/read/disable                                | F12: authenticated peer read succeeds only with sharing on; refusal and recovery. Earlier two-Windows-guest topology must be adapted to the one-Windows-VM limit. | Not run.                  |
| Voice reply and alternate-chat deferral                    | F12: stored transcript, saved Main reply; alternate chat defers without a reply.                                                                                  | Not run.                  |
| Remaining 118-row baseline and two inherited diagnostics   | [F7](2026-12-10-phase8-f7-windows-msvc.md), F12, F19, F37 and F39 checkers, with their row-specific result/failure/recovery predicates.                           | No fresh full invocation. |

Native installer-owned timing means the real module installer owns the
`modules/modules/host.lock` hold, with its lifetime and a failing contention
control observed. F19's synthetic holder cannot close it. No lock, backup or
contention control was exercised here.

## Checks and counts

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- `python3 -m unittest discover -s rust-spike/shell/windows-packages -p 'test*package*.py' -v`: **54 passed**.
- `python3 rust-spike/shell/windows-packages/negative-controls.py`: **24 passed**.
- Report formatting, whitespace, row accounting and link/count checks are recorded in the proof artifact.

These checks ran on the host; none qualifies Windows installation or native runtime behavior.
No Rust, JavaScript, TypeScript, product or app-map behavior changed.

The current cumulative Windows disposition is **116 pass / 0 fail / 2 accepted
incomplete of 118**, or **118/0/2 of 120** with inherited diagnostics, after
[F72](2026-12-12-phase8-digest-release-f72.md). The brief's **114/0/4** is the earlier
F39 total. Neither rollup is a fresh F80 run. **No new installed passes or failures**
are added. Ledger counts stay **177 tracked, 142 closed, 4 not needed, 31 open**;
Windows stays **38 tracked, 31 closed, 7 open**; row 7 stays
**133 tracked, 111 closed, 4 not needed, 18 open**.

## Not done / Not proven

- Native installer build and SHA-256 from the selected local-main commit.
- Fresh full Windows qualification on one installer, including install, untouched
  first launch, fixture sign-in, update metadata/notice checks, backup/restore,
  sharing and every required parity row with its own control and recovery.
- Native module-installer-owned lock lifetime and a failing contention control;
  operation-ID and linked Notes lock qualifications.
- Accepted-incomplete Commitments/person-memory implementation and scope.
- Original F23 Defender events or an explanation of the historical detection difference.
- Physical Windows hardware, real accounts/providers and production readiness.

Recommended next: prepare an isolated native Windows build environment and validate
a disposable local equivalent of the CI-only packaging orchestration, as authorized
by this task. Provisioning tools alone does not make the existing guarded wrappers
run locally; do not merely spoof their CI environment. A working native CI run is
also an option when available. Build the selected commit through the release and
same-commit fixture stages, record the actual installer hash, then use a new clean
protected test copy for the row matrix above. The two assigned ledger rows remain
open until that evidence exists.
