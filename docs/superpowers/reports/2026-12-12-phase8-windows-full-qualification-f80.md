# Phase 8 F80: fresh full Windows qualification attempt (JS-638)

**Fresh matrix completed: 115 pass / 1 fail / 2 accepted incomplete of 118.**
The product baseline is local main **`df0e59dea7d2caa6d83e6e861c51055b16a22b93`**.
The dispatched branch commit **`a7bc7415e6bb343fd3da2744caca386d675c48d1`**
adds only this task's three documentation files to that baseline. The native installer-owned lock row is proven. Fresh full qualification stays open because the restored Tasks screen cannot load; runbook row 5 remains **Partly**.

Proof recipe: `rust-phase-8-follow-up-f-a61e`, titled **Rust phase 8 follow-up F80: fresh full Windows qualification on one build · Proof**. It contains this run's native receipt, cropped guest output, host checks and cleanup evidence.

## Package identity and build boundary

| Field                                         | F80 observation                                            |
| --------------------------------------------- | ---------------------------------------------------------- |
| Product baseline                              | `df0e59dea7d2caa6d83e6e861c51055b16a22b93`                 |
| Native build source                           | `a7bc7415e6bb343fd3da2744caca386d675c48d1`                 |
| Required target                               | `x86_64-pc-windows-msvc`                                   |
| Release path inspected                        | `rust-spike/shell/windows-packages/ci-build.ps1`           |
| Same-commit fixture path inspected            | `rust-spike/shell/windows-packages/ci-debug.ps1`           |
| New installer                                 | **Native release and debug installers downloaded**         |
| Installer SHA-256                             | **Recorded below for both native installers**              |
| Native compilation / installed runtime checks | **Installed matrix executed; restore qualification fails** |

[F39](2026-12-12-phase8-f39-windows-debug-adapters.md) and
[F68](2026-12-12-phase8-windows-first-launch-proof-f68.md) obtained their native
packages from GitHub Windows runners. The initial F80 pass inspected the guarded
native packaging scripts and the clean guest's prerequisites, then recorded a
partial result without dispatching CI. The coordinator subsequently directed F80
to repeat F68's working native workflow path rather than stop at that preflight.

On **2026-12-13T07:59:53Z**, F80 dispatched
[`Rust phase7_windows_package`, run 49084673904](https://github.com/motioneso/moss/actions/runs/49084673904)
on the source above, with `fixture_debug=true`. All 24 other queued or running
runs returned by this branch's run listing accepted force-cancellation first.
The native job started at **07:59:56Z**. Its background watcher validated the exact
source commit and downloaded `unsigned-windows-installers` and
`debug-windows-fixtures` when available, recording their SHA-256 values. A
separate background completion notification woke this task; the VM was off
while compilation ran. Dispatch and fixture preparation are not qualification
passes.

The artifacts were downloaded and hashed by **2026-12-13T09:49:19Z**.
The paired-build record matches the source commit and both run IDs above,
`x86_64-pc-windows-msvc`, profile `dev`, and feature `fixture-web`. The release
installer hash is identical before and after the fixture build.

| Native installer             | SHA-256                                                            | F80 use                                                   |
| ---------------------------- | ------------------------------------------------------------------ | --------------------------------------------------------- |
| `Moss-7.0.0-setup.exe`       | `fc28051967743cd1f2460ffcd7d5227f87b30c038c071de3e21efa74fdb6ff0a` | Release provenance; not the selected fresh matrix package |
| `Moss-7.0.0-debug-setup.exe` | `ab943e95b1ee15e19613104624fd748376957d0aa253b237b51745f383c6b873` | One selected fixture-enabled installer for all fresh rows |

The selected debug server hash is
`648c7f93f78141e356bf21fe5c0b0ae46a30f6a576b2616c273620947c1154b2`;
the paired release server is
`5676abf6a22f0fc442e8d40119b8be78a0f8682a5dfb157bfd0c72500e145284`.
The matrix uses only the selected fixture-enabled installer. This matrix qualifies the stated fixture-enabled native package; it does
not establish a fresh full qualification of the release-profile installer. No
older package or extracted fixture archive substitutes for the new installation.
No host Cargo command, target folder or new tool installation was needed.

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

## Selected package installed on a fresh protected copy

The qualification uses a separate fresh copy from the earlier prerequisite check.
At **2026-12-13T09:57:36Z**, it had no Moss installation and no Defender exclusions;
antivirus, real-time and behavior protection were enabled, signature `1.463.586.0`,
and `Get-MpThreat` returned zero entries. The clock was resynchronized through the
real administrator prompt. The approved narrow **`C:\mossagent`** exclusion was
then added through that prompt; all other exclusion lists stayed empty. Neither
product programs nor the instance are inside that excluded folder.

Opened the selected installer from read-only media as the standard user. Accepted
the default per-user destination, clicked Install and observed the completion
screen with **Open Moss** checked. A read-only inventory verified **all 2,341**
installed manifest entries and the stable launcher/runtime DLL copies. The installed
server hash equals the paired debug-server hash above. No program overlay was used.

Armed a hidden observer before clicking Finish. At **10:08:48Z**, **10:08:54Z**
and **10:09:04Z**, the untouched app owned the focused top-level window. Each
sample had no visible product terminal; the observer's offscreen PowerShell
windows were separately identified. Captured the real **Where does your Moss live?**
welcome screen before any Moss control was clicked. This repeats F68's untouched
focus/visible-window method, within its accepted user-visible boundary; it does
not assert the absence of windowless console hosts. Selected **This computer**,
cancelled the firewall dialog and answered the real recovery-key credential
prompt using only the approved private-file keyboard typer. The disk check offered
Continue; a disclosed accessibility helper filled the three requested recovery
fields and reported 24 words / 3 requested / 3 filled / success, without logging
any word. A following UI probe counted zero displayed words.

At **10:19:15Z**, the task's 12 GiB memory guard destroyed its own VM when host
available memory fell to **11,030,928 KiB**. This happened after recovery
confirmation and before account creation. It is a host-capacity interruption,
not a completed Windows row. The same installed copy was restarted only after a
new boot-capacity check; clock resynchronization and protection checks precede
any resumed row. At **10:27:08Z**, the resumed receipt confirmed antivirus,
real-time and behavior protection enabled, the sole approved folder exclusion,
and a resynchronized clock. One inactive Defender entry was attributed to the
observer’s inline restart command, which Defender blocked. The observer resumed
through the documented file invocation instead; no protection was disabled.

The real desktop reached **Sign in**. The fixture checker passed signup,
sign-out refusal, wrong-password refusal and correct sign-in; a separate
accessibility action submitted the same fixture account through the actual desktop
controls. The first backup and verification both passed. Initial catalog reads
returned 503 while the module host started; the startup log subsequently recorded
`module host is running`, and the baseline continued. Fourteen native local-peer
checks and four signed-update transport/signature checks passed; these are
prerequisites, not substitutes for the module job result/control rows.

## Every Windows ledger row

All **38** rows in F43's Windows section are accounted for below. The references
name the earlier proof methods this run repeats. All required executable Windows rows ran on the selected package. The table distinguishes the fresh outcomes from inherited decisions and physical or historical limits.
The ship decision is inherited acceptance; physical/historical limits stay separate.

| Windows item                                             | Earlier report / method to repeat                                                                                                                                              | F80 result                                                                             |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| `job:host:chat.extract-facts` (Windows)                  | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — two positives, guard and stopped-model controls fail, both recoveries pass. |
| `module:connectors:write` (Windows)                      | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:connectors:email-monitor` (Windows)                 | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:connectors:email-refresh-imap` (Windows)            | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:connectors:email-refresh-sweep` (Windows)           | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:connectors:imap-sync` (Windows)                     | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:news:news-refresh` (Windows)                        | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:news:news-revalidate` (Windows)                     | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:host:connectors.email-refresh-dispatch` (Windows)   | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:host:notifications.digest.compose` (Windows)        | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:host:proactive-scan-source` (Windows)               | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md#qualified-rows) — Own positive, targeted failing control and recovery, as listed per row.                     | **Pass** — own positive, targeted failing control and fresh recovery.                  |
| `job:host:system.upgrade-check` (Windows)                | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:system.upgrade-notify` (Windows)               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:calendar:calendar-day-plan-apply` (Windows)         | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:connectors:calendar-monitor` (Windows)              | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:connectors:email-refresh-google` (Windows)          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:connectors:google-sync` (Windows)                   | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:connectors:google-sync-sweep` (Windows)             | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:connectors:outlook-calendar` (Windows)              | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:finance:finance.connect-poll` (Windows)             | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:finance:finance.sync-run` (Windows)                 | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:meetings:meetings.recording-notice` (Windows)       | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:chat.deliver-reminder` (Windows)               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:chat.heartbeat-notify` (Windows)               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:connectors.email-refresh-account` (Windows)    | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:connectors.google-sync-continuation` (Windows) | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:notifications.push.deliver` (Windows)          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:host:notifications.push.summary` (Windows)          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications) — Own completed saved effect, listed wrong-result control, fresh completed recovery.      | **Pass** — own completed effect, wrong-result control and fresh completed recovery.    |
| `job:commitments:commitments-extraction` (Windows)       | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — Accepted incomplete; implementation/scope and native result/control still needed.                                        | **Incomplete** — same accepted missing-effect limitation on this build.                |
| `job:people:sync-person-memory` (Windows)                | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — Accepted incomplete; implementation/scope and native result/control still needed.                                        | **Incomplete** — same accepted missing-effect limitation on this build.                |
| Unsigned installer Defender ship finding                 | [F69](2026-12-12-phase8-http-draft-warning-f69.md#unsigned-windows-ship-ruling) — Owner unsigned-shipping decision; no new runtime pass.                                       | Earlier acceptance retained; no new run.                                               |
| Normal user manual Windows install                       | [F40](2026-12-12-phase8-f40-windows-manual-install.md) — Normal-user install and real first-run controls with protection on.                                                   | **Pass** — normal install, 2,341 files and actual fixture sign-in.                     |
| Windows first launch console windows / foreground (F67)  | [F68](2026-12-12-phase8-windows-first-launch-proof-f68.md) — Untouched focus, visible windows, process inventory and real sign-in page.                                        | **Pass** — three untouched focus samples and real sign-in page.                        |
| Fresh full Windows qualification on one build            | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — All required installed rows on one selected package, with controls.                                                      | **Fail** — 115/1/2; restored Tasks prevents full qualification.                        |
| Physical Windows hardware                                | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — Physical device stays with Ben.                                                                                          | Outside VM scope; not run.                                                             |
| Native installer-owned lock timing                       | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md#live-host-lock-backup-proof) — Actual module-installer host-lock lifetime and failing contention; test holder insufficient. | **Pass** — real installer hold and failing contention, detailed below.                 |
| Original F23 Defender event history                      | [F40](2026-12-12-phase8-f40-windows-manual-install.md) — Original disk gone; new observations cannot recover old events.                                                       | Historical limit unchanged.                                                            |
| Why F23 installer detection differs from F37             | [F40](2026-12-12-phase8-f40-windows-manual-install.md) — Independent matched fresh installs to isolate the historical detection difference.                                    | Not proven — this run does not isolate the historical cause.                           |

## Additional required installed journeys

The fresh-full row includes earlier passes outside the ledger's remaining-gap
list. Their current results on the selected package follow:

| Journey                                                    | Earlier report / method to repeat                                                                                                                                 | F80 result                                                                                                 |
| ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Fixture owner setup and sign-in                            | F37/F19: real setup, fixture owner, authenticated catalog and account isolation.                                                                                  | **Pass** — API controls and actual desktop sign-in; catalog startup recovered.                             |
| Backup create and verify immediately after setup           | [F15](2026-12-11-phase8-f15-windows-backup-fresh-install.md): real first run, first backup and verify, native lock watcher.                                       | **Pass / pass** on the selected package.                                                                   |
| Backup with runtime host-lock and ordinary-file contention | F19: runtime path held across backup; ordinary user-file lock fails; release user-file lock and recover.                                                          | **Pass** — runtime-held pass; user lock fails; release recovers.                                           |
| Restore and corrupt/wrong-key refusals                     | [F12](2026-12-11-phase8-f12-windows-restore-sharing-voice.md): restored original owner; damaged archive and swapped words refuse.                                 | **Fail** — native controls, completion, owner and note pass; restored Tasks cannot load.                   |
| Sharing enable/read/disable                                | F12: authenticated peer read succeeds only with sharing on; refusal and recovery. Earlier two-Windows-guest topology must be adapted to the one-Windows-VM limit. | **Pass** — off refusal, signed-in peer read, disabled refusal, same-session recovery, final off.           |
| Voice reply and alternate-chat deferral                    | F12: stored transcript, saved Main reply; alternate chat defers without a reply.                                                                                  | **Pass** — saved reply, alternate-chat deferral and fresh saved reply.                                     |
| Remaining 118-row baseline and two inherited diagnostics   | [F7](2026-12-10-phase8-f7-windows-msvc.md), F12, F19, F37 and F39 checkers, with their row-specific result/failure/recovery predicates.                           | Final required matrix: **115 pass / 1 fail / 2 accepted incomplete**; inherited diagnostics not refreshed. |

## Each of the 118 checklist checks

This supplements the 38 ledger items with every individual checker. The earlier-report column names the inherited method and scope; the final column identifies the actual positive or recovery receipt selected in the proof rollup. A pass on recovery is a successful repeat, not a claim that its first attempt passed or that an earlier intermittent failure was explained. Baseline HTTP-only module checks do not prove a saved write; the six optional-module probes additionally read back their marker or fixed key. The two accepted incomplete checks remain incomplete.

| Check                                          | Earlier report / method                                                                                                                                                                                                                             | Final observation and receipt                                         |
| ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| `signin`                                       | [F7](2026-12-10-phase8-f7-windows-msvc.md) — signup, signed-out refusal, wrong-password refusal, correct sign-in                                                                                                                                    | **Pass**; `f80-baseline.json`                                         |
| `chat-tools`                                   | [F7](2026-12-10-phase8-f7-windows-msvc.md) — tool-call chat and saved row                                                                                                                                                                           | **Pass**; `f80-baseline.json`                                         |
| `today-real`                                   | [F7](2026-12-10-phase8-f7-windows-msvc.md) — actual Today browser rendering with owner data                                                                                                                                                         | **Pass**; `f80-baseline.json`                                         |
| `backup-create`                                | [F15](2026-12-11-phase8-f15-windows-backup-fresh-install.md) — create fresh backup                                                                                                                                                                  | **Pass**; `f80-baseline.json`                                         |
| `backup-verify`                                | [F15](2026-12-11-phase8-f15-windows-backup-fresh-install.md) — verify the new backup                                                                                                                                                                | **Pass**; `f80-baseline.json`                                         |
| `restore-second-vm`                            | [F12](2026-12-11-phase8-f12-windows-restore-sharing-voice.md) — native damaged/wrong-key refusals, restore, owner and saved-data readback                                                                                                           | **Fail** — restored Tasks read/UI; `f80-restore-result.json`          |
| `phone-sharing`                                | [F12](2026-12-11-phase8-f12-windows-restore-sharing-voice.md) — authenticated peer read, off refusal and recovery; host peer topology disclosed                                                                                                     | **Pass**; `f80-sharing-result.json`                                   |
| `module:backtrack:read`                        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real status read                                                                                                                                                                                       | **Pass**; `f80-baseline.json`                                         |
| `module:backtrack:write`                       | [F7](2026-12-10-phase8-f7-windows-msvc.md) — save paused preference; require accepted HTTP status                                                                                                                                                   | **Pass**; `f80-baseline.json`                                         |
| `module:briefings:read`                        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real definitions read                                                                                                                                                                                  | **Pass**; `f80-baseline.json`                                         |
| `module:briefings:write`                       | [F7](2026-12-10-phase8-f7-windows-msvc.md) — create a definition; require accepted HTTP status                                                                                                                                                      | **Pass**; `f80-baseline.json`                                         |
| `module:calendar:read`                         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real events read                                                                                                                                                                                       | **Pass**; `f80-baseline.json`                                         |
| `module:calendar:write`                        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — save display settings; require accepted HTTP status                                                                                                                                                    | **Pass**; `f80-baseline.json`                                         |
| `module:commitments:read`                      | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real candidates read                                                                                                                                                                                   | **Pass**; `f80-baseline.json`                                         |
| `module:commitments:write`                     | [F7](2026-12-10-phase8-f7-windows-msvc.md) — request Notes extraction (HTTP acceptance only, not a saved candidate); require accepted HTTP status                                                                                                   | **Pass**; `f80-baseline.json`                                         |
| `module:connectors:read`                       | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real providers read                                                                                                                                                                                    | **Pass**; `f80-baseline.json`                                         |
| `module:connectors:write`                      | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — fixture mail connect/read, wrong password and recovery                                                                                                                          | **Pass**; `chain-f37-mail.json`                                       |
| `module:email:read`                            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real messages read                                                                                                                                                                                     | **Pass**; `f80-baseline.json`                                         |
| `module:email:write`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — save draft policy; require accepted HTTP status                                                                                                                                                        | **Pass**; `f80-baseline.json`                                         |
| `module:finance:read`                          | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real accounts read                                                                                                                                                                                     | **Pass**; `f80-baseline.json`                                         |
| `module:finance:write`                         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — safe write then marker/fixed-key readback                                                                                                                                                              | **Pass**; `f80-baseline.json`                                         |
| `module:goals:read`                            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real goals read                                                                                                                                                                                        | **Pass**; `f80-baseline.json`                                         |
| `module:goals:write`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — create a goal; require accepted HTTP status                                                                                                                                                            | **Pass**; `f80-baseline.json`                                         |
| `module:meals:read`                            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real kitchen tool read                                                                                                                                                                                 | **Pass**; `f80-baseline.json`                                         |
| `module:meals:write`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — safe write then marker/fixed-key readback                                                                                                                                                              | **Pass**; `f80-baseline.json`                                         |
| `module:meetings:read`                         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real records read                                                                                                                                                                                      | **Pass**; `f80-baseline.json`                                         |
| `module:meetings:write`                        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — safe write then marker/fixed-key readback                                                                                                                                                              | **Pass**; `f80-baseline.json`                                         |
| `module:memory:read`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real dashboard read                                                                                                                                                                                    | **Pass**; `f80-baseline.json`                                         |
| `module:memory:write`                          | [F7](2026-12-10-phase8-f7-windows-msvc.md) — create a memory; require accepted HTTP status                                                                                                                                                          | **Pass**; `f80-baseline.json`                                         |
| `module:news:read`                             | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real overview read                                                                                                                                                                                     | **Pass**; `f80-baseline.json`                                         |
| `module:news:write`                            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — safe write then marker/fixed-key readback                                                                                                                                                              | **Pass**; `f80-baseline.json`                                         |
| `module:notes:read`                            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real notes source read                                                                                                                                                                                 | **Pass**; `f80-baseline.json`                                         |
| `module:notes:write`                           | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — folder-backed Notes setup, missing-folder refusal and recovery                                                                                                                                | **Pass**; `f80-setup-ready`                                           |
| `module:people:read`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real people read                                                                                                                                                                                       | **Pass**; `f80-baseline.json`                                         |
| `module:people:write`                          | [F7](2026-12-10-phase8-f7-windows-msvc.md) — create a person; require accepted HTTP status                                                                                                                                                          | **Pass**; `f80-baseline.json`                                         |
| `module:scratchpad:read`                       | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real note read                                                                                                                                                                                         | **Pass**; `f80-baseline.json`                                         |
| `module:scratchpad:write`                      | [F7](2026-12-10-phase8-f7-windows-msvc.md) — save note body; require accepted HTTP status                                                                                                                                                           | **Pass**; `f80-baseline.json`                                         |
| `module:sports:read`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real follows read                                                                                                                                                                                      | **Pass**; `f80-baseline.json`                                         |
| `module:sports:write`                          | [F7](2026-12-10-phase8-f7-windows-msvc.md) — safe write then marker/fixed-key readback                                                                                                                                                              | **Pass**; `f80-baseline.json`                                         |
| `module:tasks:read`                            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real tasks read                                                                                                                                                                                        | **Pass**; `f80-baseline.json`                                         |
| `module:tasks:write`                           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — create a task; require accepted HTTP status                                                                                                                                                            | **Pass**; `f80-baseline.json`                                         |
| `module:weather:read`                          | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real forecast read                                                                                                                                                                                     | **Pass**; `f80-baseline.json`                                         |
| `module:weather:write`                         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — save metric units; require accepted HTTP status                                                                                                                                                        | **Pass**; `f80-baseline.json`                                         |
| `module:web:read`                              | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real status read                                                                                                                                                                                       | **Pass**; `f80-baseline.json`                                         |
| `module:web:write`                             | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — public Web read, private-address refusal and recovery                                                                                                                                         | **Pass**; `f80-setup-ready`                                           |
| `module:wellness:read`                         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — real check-ins read                                                                                                                                                                                    | **Pass**; `f80-baseline.json`                                         |
| `module:wellness:write`                        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — safe write then marker/fixed-key readback                                                                                                                                                              | **Pass**; `f80-baseline.json`                                         |
| `job:backtrack:backtrack.index`                | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the item has an embedding row                                                                                                                                                  | **Pass on recovery run**; `local-recovery`                            |
| `job:backtrack:backtrack.upkeep`               | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the upkeep pass records its run on that item                                                                                                                                   | **Pass on recovery run**; `local-recovery`                            |
| `job:briefings:briefings-run`                  | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a briefing run row with generated text                                                                                                                                         | **Pass on recovery run**; `local-recovery`                            |
| `job:briefings:briefings-run-now`              | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a briefing run row with generated text                                                                                                                                         | **Pass on recovery run**; `local-recovery`                            |
| `job:calendar:calendar-cache-evict-event`      | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the queue stays unused after a delete; the eviction itself is proven by host tests only (visible event deleted, unseen event untouched)                                        | **Pass on recovery run**; `local-recovery`                            |
| `job:calendar:calendar-day-plan-apply`         | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-calendar-calendar-day-plan-apply`                      |
| `job:commitments:commitments-email-judgement`  | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a judgement row for that email                                                                                                                                                 | **Pass on recovery run**; `local-recovery`                            |
| `job:commitments:commitments-extraction`       | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — accepted missing-effect checker; no pass claimed                                                                                                                                              | **Accepted incomplete**; `local-recovery`                             |
| `job:connectors:calendar-monitor`              | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-connectors-calendar-monitor`                           |
| `job:connectors:email-monitor`                 | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-mail.json`                                       |
| `job:connectors:email-refresh-google`          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-connectors-email-refresh-google`                       |
| `job:connectors:email-refresh-imap`            | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-mail-more.json`                                  |
| `job:connectors:email-refresh-sweep`           | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-mail-more.json`                                  |
| `job:connectors:google-sync`                   | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-connectors-google-sync`                                |
| `job:connectors:google-sync-sweep`             | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-connectors-google-sync-sweep`                          |
| `job:connectors:imap-sync`                     | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-mail.json`                                       |
| `job:connectors:outlook-calendar`              | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-connectors-outlook-calendar`                           |
| `job:finance:finance.connect-poll`             | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-finance-finance.connect-poll`                          |
| `job:finance:finance.sync-run`                 | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-finance-finance.sync-run`                              |
| `job:goals:goals-memory-sync`                  | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a memory entry for the goal, found by its alias                                                                                                                                | **Pass on recovery run**; `repair-recovery`                           |
| `job:meals:meals-log-estimate`                 | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the entry gets calorie estimates                                                                                                                                               | **Pass on recovery run**; `local-recovery`                            |
| `job:meals:meals-meal-job`                     | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a saved meal                                                                                                                                                                   | **Pass on recovery run**; `local-recovery`                            |
| `job:meals:meals-plan-day`                     | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a saved day plan                                                                                                                                                               | **Pass on recovery run**; `local-recovery`                            |
| `job:meetings:meetings.capture-maintenance`    | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: the job reports the grant revoked and the grant reads revoked                                                                                                         | **Pass on recovery run**; `local-recovery`                            |
| `job:meetings:meetings.recording-import`       | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: the meeting has a transcript holding the speech server answer                                                                                                         | **Pass on recovery run**; `local-recovery`                            |
| `job:meetings:meetings.recording-memory`       | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: memory rows drawn from the transcript                                                                                                                                          | **Pass on recovery run**; `local-recovery`                            |
| `job:meetings:meetings.recording-notice`       | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-meetings-meetings.recording-notice`                    |
| `job:meetings:meetings.stop-summary`           | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a summary on the meeting                                                                                                                                                       | **Pass on recovery run**; `local-recovery`                            |
| `job:memory:memory.reembed-step`               | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: both items hold new embeddings                                                                                                                                                 | **Pass on recovery run**; `local-recovery`                            |
| `job:memory:memory.vault-ingest-nudge`         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the file has embedded chunks                                                                                                                                                   | **Pass on recovery run**; `local-recovery`                            |
| `job:memory:memory.vault-ingest-sweep`         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the file has embedded chunks                                                                                                                                                   | **Pass on recovery run**; `local-recovery`                            |
| `job:memory:memory.vault-ingest-tick`          | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a sweep queued                                                                                                                                                                 | **Pass on recovery run**; `local-recovery`                            |
| `job:news:news-refresh`                        | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-news.json`                                       |
| `job:news:news-revalidate`                     | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-news.json`                                       |
| `job:notes:notes.sync`                         | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: a note chunk with a stored vector                                                                                                                                     | **Pass on recovery run**; `local-recovery`                            |
| `job:notes:notes.sync-tick`                    | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a sync job queued                                                                                                                                                              | **Pass on recovery run**; `local-recovery`                            |
| `job:people:person-index`                      | [F69](2026-12-12-phase8-http-draft-warning-f69.md) — matching missing-provider no-op in the accepted scope; no saved indexing effect claimed                                                                                                        | **Pass on recovery run**; `repair-recovery`                           |
| `job:people:sync-person-memory`                | [F23](2026-12-12-phase8-f23-windows-fact-repeat.md) — accepted missing-effect checker; no pass claimed                                                                                                                                              | **Accepted incomplete**; `local-recovery`                             |
| `job:tasks:tasks-deferred-status`              | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the task holds the requested status                                                                                                                                            | **Pass on recovery run**; `task-fresh-recovery`                       |
| `job:tasks:tasks-recurrence`                   | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the next occurrence exists                                                                                                                                                     | **Pass on recovery run**; `repair-recovery`                           |
| `job:wellness:wellness-export`                 | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: an export file listing the entry                                                                                                                                               | **Pass on recovery run**; `repair-recovery`                           |
| `job:wellness:wellness-medication-reminder`    | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: one generic owner notification and a saved handled-slot watermark                                                                                                              | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:ai-purge-activity-detail`            | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the row is gone and newer rows stay                                                                                                                                            | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:ai-purge-audit-log`                  | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the row is gone and newer rows stay                                                                                                                                            | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:chat.archive-day`                    | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the day has an archive row                                                                                                                                                     | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:chat.deliver-reminder`               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-host-chat.deliver-reminder`                            |
| `job:host:chat.embed-turn`                     | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: the turn has an embedding row                                                                                                                                         | **Pass on recovery run**; `local-recovery`                            |
| `job:host:chat.extract-facts`                  | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f23-after.json`                                      |
| `job:host:chat.heartbeat-beat`                 | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: one check-in message and one notification for the owner, none for a muted topic or a used-up allowance                                                                | **Pass on recovery run**; `local-recovery`                            |
| `job:host:chat.heartbeat-notify`               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-host-chat.heartbeat-notify`                            |
| `job:host:chat.heartbeat-sweep`                | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: exactly one beat job queued for each owner after two sweeps                                                                                                                    | **Pass on recovery run** — first-run cause unknown; `repair-recovery` |
| `job:host:chat.notify-reminder`                | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: a notification row for the reminder                                                                                                                                            | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:chat.scheduled-read`                 | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: exactly one report message in the owner's chat, still one after a second job, none for a second account, and the failed-report message when the model is out of reach | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:chat.scheduled-read-bookkeeping`     | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: one recovery run finishes the occurrence with exactly one report, and a second wake adds nothing                                                                      | **Pass on recovery run**; `repair-recovery`                           |
| `job:host:chat.summarize-conversation`         | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: a summary row                                                                                                                                                         | **Pass on recovery run**; `local-recovery`                            |
| `job:host:chat.voice-request`                  | [F12](2026-12-11-phase8-f12-windows-restore-sharing-voice.md) — saved Main reply, alternate-chat deferral, fresh reply                                                                                                                              | **Pass on recovery run**; `local-recovery`                            |
| `job:host:connectors.email-refresh-account`    | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-host-connectors.email-refresh-account`                 |
| `job:host:connectors.email-refresh-dispatch`   | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-mail-more.json`                                  |
| `job:host:connectors.google-sync-continuation` | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-host-connectors.google-sync-continuation`              |
| `job:host:diagnostics.log_purge`               | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the row is gone and newer rows stay                                                                                                                                            | **Pass on recovery run**; `local-recovery`                            |
| `job:host:export.build`                        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: an export file listing both                                                                                                                                                    | **Pass on recovery run**; `local-recovery`                            |
| `job:host:export.cleanup`                      | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the file is gone                                                                                                                                                               | **Pass on recovery run**; `local-recovery`                            |
| `job:host:integrations.classifier-prepare`     | [F19](2026-12-12-phase8-f19-windows-parity-gaps.md) — existing row predicate: the connection is ready to sort, with setup notes for the tool                                                                                                        | **Pass on recovery run**; `local-recovery`                            |
| `job:host:integrations.classifier-sort`        | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: each message carries a sort label                                                                                                                                              | **Pass on recovery run**; `local-recovery`                            |
| `job:host:notifications.digest.compose`        | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-mail-more.json`                                  |
| `job:host:notifications.push.deliver`          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-host-notifications.push.deliver`                       |
| `job:host:notifications.push.summary`          | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `row-host-notifications.push.summary`                       |
| `job:host:proactive-scan-source`               | [F37](2026-12-12-phase8-f37-windows-defender-and-release-rows.md) — own saved-effect positive, targeted missing/changed-effect failure and fresh recovery                                                                                           | **Pass**; `chain-f37-proactive.json`                                  |
| `job:host:system.focus-judgment-purge`         | [F7](2026-12-10-phase8-f7-windows-msvc.md) — existing row predicate: the row is gone                                                                                                                                                                | **Pass on recovery run**; `local-recovery`                            |
| `job:host:system.upgrade-check`                | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `f80-upgrade-results.json`                                  |
| `job:host:system.upgrade-notify`               | [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) — own completed result, wrong-result control, fresh completed recovery                                                                                                                       | **Pass**; `f80-upgrade-results.json`                                  |

Receipt names are public proof identifiers. Raw F39 SQL is deliberately omitted; its allowlisted result/control/recovery receipts are published instead. The baseline module Tasks read passed on the source copy; it does not override the failed post-restore Tasks read.

## First full baseline receipt

The first 118-row baseline invocation completed with **44 pass / 16 fail /
58 incomplete** on this installer. Its actual receipt is retained. The 16
failures each say `check crashed: 'sql'`: the driver imported the job checkers
but called the baseline without the SQL context that their dedicated job runner
supplies. They remain failed observations of that invocation, not product passes.
The following job-specific runs supply the earlier methods' SQL and local fixtures;
their own results must be checked before any fresh rollup can replace this status.

The baseline passed real Today rendering, chat/tools, module reads and ordinary
writes, and another full backup creation/verification. Notes and Web setup then
stopped at `no notes root offered`; this prerequisite is under investigation and
neither write row is qualified by that attempt.

## Dedicated local and fact repeats

The first dedicated local job invocation supplied SQL and fresh model/speech
fixtures: **32 pass / 10 fail / 2 accepted incomplete of 44**. Its recovery
recorded **41 pass / 1 fail / 2 accepted incomplete**. The remaining failure
says the saved heartbeat-sweep schedule became due after restart but no sweep ran;
that failed observation is retained. Its first-run cause remains unknown; the passing repeat does not establish whether it was a product or harness failure. A subsequent authenticated-readiness repeat
passed, failed the missing-startup-schedule control, and passed recovery.
None of those ten first dedicated-positive failures was an intended control. They occurred before the separate negative-control invocations. Each later passed on a repeat, but its initial cause is not isolated by that result:

| First dedicated-positive check              | Actual first failure                                    |
| ------------------------------------------- | ------------------------------------------------------- |
| `job:people:person-index`                   | check crashed: The read operation timed out             |
| `job:tasks:tasks-deferred-status`           | planting the task returned HTTP 500                     |
| `job:tasks:tasks-recurrence`                | planting the first recurring task returned HTTP 400: "" |
| `job:wellness:wellness-export`              | planting the check-in returned HTTP 400                 |
| `job:wellness:wellness-medication-reminder` | creating the opted-in medication returned HTTP 500      |
| `job:host:ai-purge-activity-detail`         | check crashed: The read operation timed out             |
| `job:host:ai-purge-audit-log`               | check crashed: The read operation timed out             |
| `job:host:chat.notify-reminder`             | check crashed: job status route returned HTTP 503       |
| `job:host:chat.scheduled-read`              | planting the task returned an error                     |
| `job:host:chat.scheduled-read-bookkeeping`  | planting the task returned an error                     |

The subsequent heartbeat-sweep failure was another genuine failed observation, not an intended control; its final status is **pass on repeat, first-run cause unknown**.

All thirteen model-effect-removal controls failed with
their expected missing saved effect. Speech stop, live capture grant, Notes and
heartbeat unguarded reads, scheduled-read unguarded read/live lease, stopped model
and alternate-chat voice deferral produced their targeted failures. Raw failures
and later recoveries are retained separately.

The disposable guest's Python restart helper originally accepted unauthenticated
catalog HTTP 401/403. A test-only change now requires authenticated HTTP 200 after
restart for subsequent runners; no installed program bytes changed. This does
not classify every earlier failure as a harness error: the remaining failed
observations still require their own repeat and result. Notes now offers an
existing account folder and its sync positive/control/recovery passes; the earlier
setup attempts remain separate. The later Notes/Web positives, missing-folder
and private-address controls, and paced recovery all passed.

Fact extraction repeats F37's six observations: **pass, pass, fail, pass, fail,
pass**, with `facts-unguarded` and `stop-model` as the two targeted controls.
The selected package also passes voice Main-reply, alternate-chat deferral control
and fresh Main-reply recovery, repeating F12/F19 without an external model account.

## F37 mail, News and proactive repeats

All remaining F37 Windows methods passed on the selected installer. Mail account
setup refused the wrong fixture password and recovered. Email monitor, IMAP sync,
IMAP refresh, refresh sweep, dispatch and digest each passed, failed after the
checker's targeted saved result was removed or changed, then passed a fresh
recovery. News refresh and revalidation did the same using fresh synthetic public
RSS fixtures. Proactive scan passed all four sources, failed after the email
source's saved state was removed, and passed all four sources again with a fresh
context. Their actual per-run records are in the proof recipe.

## F39 connector, finance, notification and update repeats

**All seventeen F39 rows pass** on the selected installer. Each records its own
completed saved effect, targeted wrong-result control and fresh completed
recovery. The two-provider email refresh records completed IMAP and Google runs
with saved upserts from both. The scheduled update check fetches the new signed
metadata; update notification saves one notice, detects targeted removal and
suppresses duplicates before fresh completed recovery. All seven sequential
chain phases exited zero. Local phase exit zero does not erase its failed rows.

The proof preserves attributed peer metadata and run IDs while omitting SQL and
synthetic credential values. The earlier **102 pass / 1 fail / 15 incomplete**
checkpoint is superseded by those additional receipts; it was not a full
qualification or a replacement for the raw failed runs.

Notes and Web setup subsequently passed their positives and targeted missing-folder
and private-address controls. Their recovery, the next local repeat and held-backup
startup were aborted by HTTP **429**, after the fixture runner exceeded the
shipped five-sign-ins-per-peer-per-minute budget. Those errors are retained.
A qualification-only wrapper waits **61 seconds** on 429 before one retry; it does
not change the limiter, bypass authentication or alter installed program bytes.
The paced local repeat passed **13/13** selected rows. Its final recovery passed
12 and failed the task row: the `wrong-task` option had left its wrapper in the
runner's module-level registry. The original checker in a fresh process then
passed the task recovery and owner-isolation probe. This changes only the fixture
runner process, not the installed program. Heartbeat passed both positive and
recovery, with the missing-startup-schedule control failing between them.

At **2026-12-13T11:52:50Z**, the reconciled matrix is **114 pass / 0 fail /
4 incomplete**: sharing, fresh-copy restore and the two accepted limitations.
The deterministic backup control initially aborted before any backup call because
the server still held the zero-byte runtime lock while the test tried to seed it.
A bounded guard now waits for native release, seeds one byte, and repeats F19's
original held-runtime / held-user-file / released-user-file sequence. It **passed**: runtime-held create/verify pass; ordinary-file-held
create refuses with HTTP 422 `app_backup_failed` and verify is incomplete;
releasing the ordinary file restores create/verify while the runtime byte remains
locked. Every phase observed native ReadFile error **33** before and after. The
resulting verified backup is **701,877,762 bytes**, SHA-256
`2b50f611035b008d9156d5253334c8d6ddda0e45a110e60bf961ee6013c8a72d`.

## Sharing with an external peer

Sharing repeats F12 on the same installed source copy, using one host HTTPS peer
through QEMU NAT instead of a simultaneous second Windows guest. This respects
the one-Windows-VM limit. The native authenticated settings route changed sharing;
each change used its real administrator prompt. No file edit enabled sharing.

The peer was refused while off, signed in as the fixture owner and read that same
account with HTTP 200 while on, was refused after disable, and read HTTP 200 again
after re-enable **using its original signed-in session**. Final disable returned
HTTP 200 and the peer was refused again. The Python peer trusted the actual guest
certificate and verified its hostname. The task browser separately loaded and
snapshotted the real sign-in page; its screenshot uses a local self-signed-certificate
exception, not an authentication bypass. This is not a phone or physical LAN
discovery test.

The reconciled matrix is now **115 pass / 0 fail / 3 incomplete**: fresh-copy
restore and the two accepted limitations. The source copy was shut down with
antivirus, real-time and behavior protection still enabled before starting the
sequential clean restore copy.

## Sequential clean-copy restore and failed Tasks readback

The source Windows copy was shut down before booting a second fresh overlay of
the unmodified pre-Moss snapshot. Only one Windows VM ran at a time. The new copy
had no Moss installation, zero exclusions and antivirus, real-time and behavior
protection on. Its clock was resynchronized through the real administrator prompt;
the sole approved `C:\mossagent` exclusion was then added. The same installer
hash and all **2,341** installed files matched again. The transferred backup was
**701,877,762 bytes**, SHA-256
`2b50f611035b008d9156d5253334c8d6ddda0e45a110e60bf961ee6013c8a72d`.

This repeats F12 through the **actual installed native restore window**, without
its older `restore-dev` helper. The altered archive was refused as damaged;
correct bytes with two swapped recovery words were refused as a wrong key.
Each refusal left **zero published restored instances**. Correct words then
published one instance and showed **Your Moss is ready** at **12:41:35Z**.
The native fixture sign-in reached the signed-in navigation; API sign-in and `/api/me` both returned
200 and matched the original owner. The saved Scratchpad fixture also read back.

A first UI Automation attempt stalled after the second file-picker interaction;
no wrong-key refusal was credited to that attempt. Restarting only the restore
window released it. Mouse/keyboard selection of the intact archive followed by
the original private-word helper produced the recorded wrong-key refusal and
successful restore. No installed program or archive bytes changed. The Windows
Firewall prompt for public/private access was cancelled.

The restored module catalog initially returned 503. Its test-only mail setting
referenced the source fixture's public CA outside the backup, and that file was
absent on the clean copy. Restaging the same public CA (SHA-256
`496006ad762e5dbad899bf3ad26f64c94a6b3d3dea3703f1608a22210d5044cc`)
recovered catalog HTTP 200 with **20 installed modules**. The module settings,
backup and installed program bytes were unchanged.

**Restore qualification is withheld:** the restored Tasks read returned **HTTP
400 with an empty body**, and the real desktop displayed **Tasks could not
load**. The initial source baseline Tasks read passed, but there is no immediate
pre-backup Tasks read after all fixture jobs and controls. This does not isolate
restore corruption from later source fixture state. The first extra readback
helper's assertion failure and the subsequent diagnostic receipt are retained;
its owner and Scratchpad checks passed, while the Tasks check failed. F12's
narrower controls and owner sign-in passed, but this visible failure keeps F80's
restore row failed and the full Windows row open.

At **13:01:16Z**, a final elevated audit confirmed antivirus, real-time and
behavior protection enabled, only the approved `C:\mossagent` exclusion, zero
other exclusions and zero active threats. The clock was resynchronized. That
audit supersedes an unqualified standard-user exclusion probe. The guest was
then gracefully shut down; task VM disks, services, fixture container and claimed
ports were removed or released. Public evidence was retained in the proof recipe.

## Native installer-owned lock timing

At **2026-12-13T10:38:02.461481Z**, the real consent/execute API installed
Finance, operation **`3eeb4223-c3c4-46b8-8c76-bdbf12379d73`**. The observer
never held a synthetic lock. Its nonblocking byte-lock probe succeeded before
execution, failed with errno **13** at **10:38:03.244664Z**, and succeeded again
at **10:38:19.483453Z**. Restart Manager identified holder PID **5644**;
its image was `moss-server.exe` with the selected installed server SHA-256 above.
The native operation returned `ok: true`, **The module is installed**.

This repeats F19's contention principle while observing the actual native
installer owner rather than its test holder. The file was **zero bytes**:
`ReadFile` returned EOF/readable throughout, so F80 does **not** claim error 33
from that read. The failing control is the actual competing nonblocking lock
acquisition. Sampling bounds the observed transition interval; it does not give
an exact internal acquire/release timestamp. The receipt records monotonic times,
operation ID, image hash and all three transitions.

The separate held-backup preparation ran later, around 11:56Z; this installer observation was at 10:38Z. A later native operation holding the same runtime path does not contradict the earlier free/held/free samples. Closure is limited to the observed native owner, refused contention and sampled transition bounds, not a continuously measured internal lifetime.

## Checks and counts

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- `python3 -m unittest discover -s rust-spike/shell/windows-packages -p 'test*package*.py' -v`: **54 passed**.
- `python3 rust-spike/shell/windows-packages/negative-controls.py`: **24 passed**.
- Report formatting, whitespace, row accounting and link/count checks are recorded in the proof artifact.

These checks ran on the host; none qualifies Windows installation or native runtime behavior.
No Rust, JavaScript, TypeScript, product or app-map behavior changed.

The historical cumulative Windows disposition after
[F72](2026-12-12-phase8-digest-release-f72.md) is **116/0/2 of 118**, or
**118/0/2 of 120** with inherited diagnostics. The brief's **114/0/4** predates F72.
F80's separate fresh matrix is **115 pass / 1 fail / 2 accepted incomplete of
118**, with no unexecuted required rows. The failed row is restore qualification;
the two accepted missing-effect rows remain Commitments and person-memory.
Inherited diagnostics were not added to F80's count.

Only native installer-owned lock timing closes. Ledger counts are **177 tracked,
143 closed, 4 not needed, 30 open**; Windows is **38 tracked, 32 closed, 6 open**;
row 7 stays **133 tracked, 111 closed, 4 not needed, 18 open**.

## Not done / Not proven

- Successful full Windows qualification: restored Tasks returns an empty HTTP 400
  and visibly cannot load. Its cause and a matched immediate pre-backup/after-restore
  Tasks comparison remain unproven.
- Accepted-incomplete Commitments/person-memory implementation and scope.
- Fresh full qualification of the release-profile installer; this matrix uses
  the disclosed fixture-enabled native package.
- Exact internal lock timestamps and the separate linked Notes lock qualification.
- Original F23 Defender events and the historical detection difference.
- Windows attachment/parser worker admission, deadline control, parsing and replay;
  Linux is separate in JS-639 and Mac remains with Ben.
- Physical Windows hardware, real accounts/providers and production readiness.

Recommended next: diagnose the restored Tasks failure with a matched Tasks read
immediately before backup and after restore, then repeat the restore qualification
on the selected package. Keep the full Windows row open until that succeeds.
