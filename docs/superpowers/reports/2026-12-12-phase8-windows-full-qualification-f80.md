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
that failed observation is retained. A subsequent authenticated-readiness repeat
passed, failed the missing-startup-schedule control, and passed recovery.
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
The native fixture sign-in reached Today; API sign-in and `/api/me` both returned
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
