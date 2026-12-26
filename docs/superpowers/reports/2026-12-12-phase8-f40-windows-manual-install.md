# Phase 8 F40: Windows manual install and ledger catch-up (JS-623)

## What a normal user sees

The unsigned installer downloaded through Edge showed an uncommon-download warning.
The user had to open the download's menu, choose **Keep**, open the **Delete**
dropdown in the trust confirmation, choose **Keep anyway**, then **Open file**.
Edge named the publisher **Unknown**. No separate blue Windows SmartScreen dialog
appeared. Setup accepted the default per-user folder, then **Next**, **Install**
and **Finish** with **Open Moss** checked. Its completion page was observed.

First launch opened both a terminal and the real Moss window. The Moss welcome
window was behind the terminal windows; selecting it in Windows Task View made it
visible. Choose **This computer**; a Windows Firewall prompt names `moss-app`,
publisher Unknown. This run chose **Cancel**, keeping inbound access blocked.
Windows then asks for the test account's password to create the recovery key. The
app shows disk encryption as **Unknown**, then **Continue**, the recovery-word
check, and finally the real **Sign in** page with **Create owner account**.

A one-shot accessibility helper entered the three requested recovery words through
the real input controls and pressed Continue. The helper did not use the clipboard or write the words to a file, and no
screenshot was taken while that page was visible. Its captured receipt records
only 24 words, three requested, three filled and successful invocation. A subsequent
accessibility query confirmed zero displayed words and the Sign in button before
the sign-in screenshot was taken. The Windows password was entered only through
the approved private-file typer. This is disclosed UI assistance, not a parity
fixture or a claim that a human typed the key check unaided.

**The installed release reached the real sign-in screen with protection on and no
exclusions.** No owner account was created. This observation does not decide whether
unsigned packages ship; that decision remains Ben's, including earlier detections.

## Package and manual-attempt boundary

Reused the retained release from [packaging run 48843873612](https://github.com/motioneso/moss/actions/runs/48843873612),
product commit `fceb6b6e4c980d9340b113ba7fb867fac3ad37e2`.
Host and Windows Downloads hashes both equal
`8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127`:
the exact installer used by F23 and F37, not a rebuilt substitute.

One task-owned copy of the clean pre-Moss Windows snapshot was booted. The source
snapshot and earlier task drivers were not edited. The boot guard required at most
two other guests and at least 17 GiB available; a separate 12 GiB guard protected
the running guest. The restored clock was synchronized before collecting evidence.

The manual attempt used real keyboard/mouse input in the guest's Edge and installer.
A loopback host HTTP server transported the file; no command agent or Python test
harness ran during the manual attempt. Separate file-based elevated queries before
and after read the Defender sources; they did not launch the installer. No exclusion
was added. The clean snapshot already had no path, process, extension or IP exclusions.
Real-time, behavior, script and downloaded-file protection were enabled in both
queries. Cloud reporting was advanced (`MAPSReporting=2`), sample submission was
`1`, and PUA protection was audit mode (`2`); those settings were not changed.

The first delayed Open-file interaction was repeated, leaving a redundant setup
window after the completed installation. That second setup was exited at its
destination page without reinstalling. The completed first setup is the installation
observation; duplicate launch is not a second installation qualification.

## Actual Defender records

| Collection, UTC                                 | Signature     | Detections / threats | Detection/remediation events               |
| ----------------------------------------------- | ------------- | -------------------- | ------------------------------------------ |
| 2026-12-13 00:46:01, before manual download     | `1.463.586.0` | 0 / 0                | Limited; [final audit](#final-event-audit) |
| 2026-12-13 00:50:53, after setup and app launch | `1.465.69.0`  | 0 / 0                | Limited; [final audit](#final-event-audit) |
| 2026-12-13 01:01:53, after the sign-in screen   | `1.465.69.0`  | 0 / 0                | Separate time-filtered audit below         |

Both actual `Get-MpThreatDetection` and `Get-MpThreat` results were empty. The
initial operational-log queries combined 1116–1119 and configuration event 5007,
up to 120 entries. Because configuration events filled that limit, those batches
alone do not establish a complete absence of detection events; the separate
time-filtered audit below checks detection/remediation IDs without 5007. The platform was `4.18.26100.4`, engine
`1.1.26110.6`, running in Normal mode. Real-time and behavior protection remained
true, with all four exclusion lists empty. Definitions updated automatically during
the attempt: this is **not** a constant-definition experiment and does not reproduce
F23's historical environment. No protection was disabled or weakened.

Local receipts: `manual-before.json`, `manual-after.json`, `manual-final.log`,
`keycheck.log` and `screen.log`; cropped screenshots show the Edge trust warning,
Keep-anyway menu, setup completion, Windows Security and real sign-in page. Raw guest paths
and transport addresses stay in task scratch, outside this public repository.

### Final event audit

The final elevated audit at **2026-12-13 01:11:26 UTC** verified access to the
enabled Defender operational log (470 records) with no collection errors. It queried
**1116, 1117, 1118 and 1119 separately from 5007**. There were zero matching events
in the manual interval **00:46:01–01:02:00 UTC**, and zero in the later interval
**01:02:00–01:11:26 UTC**. Both threat cmdlets again returned zero records.
Real-time and behavior protection were true, all four exclusions remained empty,
and downloaded-file/script protection remained enabled. The final signature was
`1.465.69.0`. These results come from `audit.log`, not an inference from the
configuration-event-limited batches. The exact query source is retained as
`iso/audit.ps1` in task scratch; it is not committed. The receipt records the
results, errors and bounds but does not embed its queried event-ID list.

## Bounded F23/F37 reproduction attempt

After the manual sign-in proof, the copied F37 command agent started at
**01:02:53 UTC**. The copied F23 installer driver ran through the retained Python
fixture, with the exact same installer hash, real-time and behavior protection on,
and no exclusions. It stopped the manual app before reinstalling with F23's
`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` flags. Actual output:

```text
exit: 0
seconds: 22.78
installationSucceeded: true
selected: 7.0.0
Python exit 0
```

The command agent then exited. A subsequent manual reinstall through the same
Downloads executable reached the setup completion page; Open Moss was unchecked
before Finish. The final audit confirmed the agent process was gone, no Python
process remained, the installer hash still matched, and no detection/remediation
events or threat records appeared. Signatures observed before the harness and at
the final audit both equal `1.465.69.0`; no protection setting or exclusion changed.
Retained evidence is `harness-install.log`, `harness-metadata.log`, `agent-stop.txt`,
`audit.log` and the cropped second completion page.

This is a **same-guest reinstall comparison**, not matched independent fresh installs.
The first manual install's definitions changed automatically. The later pair has
an existing installation, sequential reputation/cache/cloud state, different launch
flags and tooling, and no recovered F23 disk or historical definitions. It failed
to reproduce F23's detection and does **not** isolate its cause. No equivalent
historical detection records were produced.

## Ledger catch-up from F39

[F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications)
already qualified 15 Windows job rows on the verified native MSVC debug fixture
package. Each has its own completed result, failing saved-effect control and fresh
completed recovery. F40 credits that merged evidence under its standing debug ruling;
it does not claim to have rerun those jobs or to qualify their installer.

The F43 Windows area changes from **11 closed / 26 open** to **27 closed / 10 open
of 37**: 15 F39 debug rows plus the F40 manual-install observation. Full-ledger
totals become **176 tracked: 132 closed, 4 not needed, 40 open**.
Row 7's separate **133 tracked: 105 closed, 4 not needed, 24 open** does not change.
The cumulative Windows parity checklist remains **114 pass / 0 fail / 4 incomplete
of 118**, or **116 / 0 / 4 of 120** with inherited diagnostics. Those checklist
counts and the 37-item proof-limit ledger measure different things.

The two update rows have F39 debug pass/control/recovery only; release qualification
is still open. Accepted-commitments and person-memory remain accepted incomplete.

## Original F23 history and cause

**The original F23 disk is gone; its original `Get-MpThreat` results and operational
event history are unrecoverable.** F37's join of retained detection IDs to a later
threat catalog identifies historical installer and tooling detections, but does not
recover the missing records. This manual attempt generated no equivalent detection
records. It cannot erase that earlier ship finding or establish why F23 differed.

## Checks and current limits

- `python3 -m unittest discover -s rust-spike/cutover/parity`: **309 passed**.
- The ledger rows were recounted from their statuses; totals agree with the area table.
- Only documentation changes; no product or app-map behavior changed.
- Still unproven: a fresh-install comparison with fixed definitions and harness as
  the only changed condition; release update rows; original F23 events; the historical detection cause; one-build
  full Windows qualification; physical hardware; native installer lock lifetime.

The optional release-build update-job proofs were not run in this session; time was
spent completing the manual first-run flow and the bounded harness comparison.
Their F39 debug evidence remains credited, and both release rows remain open.
The task-owned VM, disk copies, server and reserved port are cleaned up after collection;
source snapshots and other tasks' guests are untouched.
