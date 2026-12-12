# Phase 8 F37: Windows Defender diagnosis and release rows (JS-595)

Windows setup succeeded within the approved exclusion scope. The fixed fact driver
now passes repeatedly on Windows, exposes the saved owner fact in its unguarded
control, and recovers. Ten of F23's twelve remaining release rows also have their
own failing controls and recovery. The historical installer detection remains a
ship finding; a clean installation here does not dismiss it.

## Defender diagnosis: both historically; tooling in this run

F23's disposable disk was deleted during its cleanup, so its original Defender
history cannot be queried again. Its retained `Get-MpThreatDetection` logs name
both test tooling and the installer's temporary process. F37 resolved their exact
threat IDs using `Get-MpThreatCatalog` on the fresh guest:

| F23 detection time, local | Threat name / ID                                | Process and retained resource path                                                              |
| ------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| 05:56:01                  | `Behavior:Win32/SuspClickFix.G3` / `2147939652` | `powershell.exe`, PID 5640; `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`         |
| 06:08:36                  | `Behavior:Win32/SuspClickFix.G2` / `2147939480` | `python.exe`, PID 5500; `%USERPROFILE%\run\py\python.exe`                                       |
| 06:09:30                  | Same G2 / ID                                    | `python.exe`, PID 6808; same Python path                                                        |
| 06:09:44                  | Same G2 / ID                                    | `python.exe`, PID 4392; same Python path                                                        |
| 06:10:10                  | Same G2 / ID                                    | `python.exe`, PID 3916; same Python path                                                        |
| 06:11:31                  | Same G2 / ID                                    | `Moss-7.0.0-setup.tmp`, PID 500; `%LOCALAPPDATA%\Temp\is-JLZH9BPU7R.tmp\Moss-7.0.0-setup.tmp`   |
| 06:11:46                  | Same G2 / ID                                    | `Moss-7.0.0-setup.tmp`, PID 10048; `%LOCALAPPDATA%\Temp\is-OYAQQV18DW.tmp\Moss-7.0.0-setup.tmp` |

The names above come from the current catalog, joined to the IDs in F23's
`windows-defender-diagnostic`, `windows-native-diagnostic`, and
`windows-final-setup-diagnostic` logs, not recovered historical `Get-MpThreat`
or event records. **F23 flagged the Moss installer itself as well as tooling. This
is a real unsigned-release ship finding for Ben, not a tooling-only explanation.**
Whether a normal user's manual installation reproduces it remains unproven.

F37 read all three actual sources: `Get-MpThreatDetection`, `Get-MpThreat`, and
Defender's operational log. The fresh snapshot began with no detections. Setup
and instance startup completed without a detection. A later diagnostic probe
using a new inline remote PowerShell command was blocked:

| F37 detection, UTC | Threat name / ID                            | Process and path                                                                                                                                               | Operational events                                                                                       |
| ------------------ | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| 16:44:05           | `Trojan:Win32/Commando.C!ml` / `2147981340` | `ProcessName` is literally `Unknown`; the `CmdLine` resource names `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -ep bypass -c iex (iwr …/o.ps1)` | 1116 detection; 1117 at 16:44:44, action `Remove`, success, error `0x00000000`; `DidThreatExecute=false` |

The probe URL was the disposable VM's local harness, omitted here. This detection
was tooling, with no Moss process or installer resource in the fresh records.
Do not interpret a threat name as proof of malicious content or of a false
positive. The evidence identifies what Defender blocked.

## Setup that worked within scope

One fresh pre-Moss Windows snapshot, with its clock synchronized from the host.
The only Defender change, made through the real admin credential prompt, was
`ExclusionPath = [C:\mossagent]`. The elevated before/after queries show no process
exclusions, `DisableRealtimeMonitoring=false`, `DisableBehaviorMonitoring=false`,
and enabled real-time and behavior protection. No other path was excluded.

The copied F19/F23 command agent ran from that folder using a file invocation.
Python remained at `%USERPROFILE%\run\py\python.exe`; the installer, its temporary
child, installed binaries and data stayed outside the exclusion. The installer
log says `Installation process succeeded`; independent checks found the version
selector, instance address file, and live Moss server, runner and database.
Owner creation and fixture setup both exited zero. Relaunching the command agent
with `powershell -ep bypass -File C:\mossagent\a.ps1` worked after the inline probe
was blocked. The script execution-policy flag did not disable Defender.

This identifies a setup that worked, not the cause of F23's different result.
Defender reported signature version `1.465.62.0`. No broader protection change was
needed or attempted.

Installer: GitHub packaging run **48843873612**, product commit
`fceb6b6e4c980d9340b113ba7fb867fac3ad37e2`, SHA-256
`8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127`.
The newly downloaded installer matches F23 byte for byte. The copied parity pack
contains the committed F23 driver fix; no installed product code was changed.

## Qualified rows

| Row                                          | Positive, own control, recovery                                                                                                                                                                                                                                     |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `job:host:chat.extract-facts`                | **pass, pass, fail, pass, fail, pass**: distinct source-linked facts on the same owner; the unguarded second-account read exposes the exact saved owner fact; recovery; stopped model leaves no new fact; recovery. Earlier facts remain present.                   |
| `job:news:news-refresh`                      | **pass / fail / pass**: a public synthetic RSS story appears in the saved owner snapshot and overview; delete that owner's snapshot and the same saved-result query/judge on the same completed run fails; rerun recovers.                                          |
| `job:news:news-revalidate`                   | **pass / fail / pass**: a saved unavailable source becomes healthy; change that exact source back to unavailable and the same query/judge fails; rerun recovers.                                                                                                    |
| `module:connectors:write`                    | **pass / fail / pass**: connect and read back the active mail account; wrong password returns HTTP 400 and fails its row; correct login recovers.                                                                                                                   |
| `job:connectors:email-monitor`               | **pass / fail / pass**: saved monitor status and run time; delete that outcome and the same predicate/judge fails; rerun restores it.                                                                                                                               |
| `job:connectors:imap-sync`                   | **pass / fail / pass**: a distinct delivered mail is read through Email; delete that owner's matching message and the same read/judge fails; a new sync recovers.                                                                                                   |
| `job:connectors:email-refresh-imap`          | **pass / fail / pass**: the refresh counts and reads back its own delivered mail; delete that owner’s matching message and the same count/read predicate fails; rerun recovers.                                                                                     |
| `job:connectors:email-refresh-sweep`         | **pass / fail / pass**: the scheduled sweep completes and its refresh reads succeeded; change that saved refresh to failed and the same API read/judge fails; rerun recovers.                                                                                       |
| `job:host:connectors.email-refresh-dispatch` | **pass / fail / pass**: the sweep dispatches a new IMAP refresh and its account row succeeds; change that exact account result to failed and the shared dispatch judge fails; rerun recovers.                                                                       |
| `job:host:notifications.digest.compose`      | **pass / fail / pass**: the mail send advances the digest watermark past its planted notice; remove that watermark and the same saved-watermark predicate/judge fails; rerun recovers.                                                                              |
| `job:host:proactive-scan-source`             | **pass / fail / pass**: tasks and calendar each make a scheduled card and refresh card; notes and email each record a signal and healthy scan state without a card; delete email scan state and the same four-source judge fails; a fresh four-source run recovers. |

The News fixture uses the existing public synthetic RSS adapter, with a remembered
publisher-policy approval planted as the existing checker requires. No model-based
publisher approval is claimed. Mail uses a task-owned GreenMail container reached
through guest loopback TCP relays; all row effects come from the installed release.
The proactive checker’s generic success message says every source made cards; its
actual source-specific predicates correctly expect cards only for tasks/calendar
and healthy signal/state without cards for notes/email. Relay connection-reset
messages did not prevent the full sequence or its zero exit status. The final
17:05 UTC Defender query still contained only the remediated tooling detection,
with real-time and behavior protection enabled.

Saved-result controls alter the disposable saved output after successful work;
they are checker-sensitivity controls, not modified-worker tests.

An initial fact attempt was interrupted after its first two positives and
unguarded failure while recovering the diagnostic shell. The qualified result
above is a subsequent complete six-step invocation on the same owner, without
clearing its saved facts. The test-VM password was entered only with the approved typer.

## Windows numbers

**99 pass / 0 fail / 19 incomplete of 118**, or **101 / 0 / 19 of 120** including
the two inherited Windows diagnostics. This closes F19's failed repeat and promotes
ten incomplete rows. Targeted control failures are expected proof, not unresolved
checklist failures. Evidence remains cumulative across builds, not a fresh full
Windows suite on one product commit.

## Checks and evidence

- `python3 -m unittest discover -s rust-spike/cutover/parity`: **299 passed**.
- `python3 -m unittest discover -s rust-spike/cutover/fixtures`: **11 passed**.
- Scratch adapters passed Python syntax compilation before guest execution.
- Retained task-owned scratch evidence: `baseline.json`, `excluded.json`,
  `python-setup.log`, `setup-state.log`, `threat-catalog.log`, `critical.log`,
  `owner-fixtures.log`, `facts-complete.log`, `news.log`, `mail.log`,
  `mail-more.log`, `proactive.log`, and `final-standard.log`.
  `python-setup.log` contains the post-setup Defender query, not the original
  setup RPC stdout; independent installer/process evidence is in `setup-state.log`.
- The proof recipe presents redacted real output. Raw local harness addresses
  stay in scratch, outside this public repository.

The guest was shut down and undefined after collection (a graceful shutdown
request did not complete, so the disposable VM was stopped). Its disks, task mail
container, host agents and reserved ports were removed. `cleanup.json` and
`validate-results.log` record the cleanup and receipt checks.

## Not done / not proven

Two release rows remain unqualified in this checkpoint: upgrade-check and
upgrade-notify. The 15 debug-MSVC rows were not attempted;
commitments extraction and person-memory remain the two accepted incomplete rows.

The original F23 event history, why its installer detection differs from this run,
a normal user's manual install, a full single-build Windows qualification,
physical Windows hardware and installer-owned lock timing remain unproven.
