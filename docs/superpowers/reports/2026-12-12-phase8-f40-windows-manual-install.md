# Phase 8 F40: Windows manual install and ledger catch-up (JS-623)

## What a normal user sees

The unsigned installer downloaded through Edge showed an uncommon-download warning.
The user had to open the download's menu, choose **Keep**, open the **Delete**
dropdown in the trust confirmation, choose **Keep anyway**, then **Open file**.
Edge named the publisher **Unknown**. No separate blue Windows SmartScreen dialog
appeared. Setup accepted the default per-user folder, then **Next**, **Install**
and **Finish** with **Open Moss** checked. Its completion page was observed.

First launch started the installed launcher and app processes, but only a blank
terminal was visible at the first post-install collection. **The sign-in screen is
not yet proven.** This observation does not decide whether unsigned packages ship;
that decision remains Ben's, including the earlier installer detections.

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

| Collection, UTC | Signature | Detections / threats | Detection/remediation events |
| --- | --- | --- | --- |
| 2026-12-13 00:46:01, before manual download | `1.463.586.0` | 0 / 0 | 0 events 1116–1119 |
| 2026-12-13 00:50:53, after setup and first launch | `1.465.69.0` | 0 / 0 | 0 events 1116–1119 |

Both actual `Get-MpThreatDetection` and `Get-MpThreat` results were empty. The
Defender operational-log query included 1116, 1117, 1118, 1119 and configuration
event 5007, up to 120 matching entries. The platform was `4.18.26100.4`, engine
`1.1.26110.6`, running in Normal mode. Real-time and behavior protection remained
true, with all four exclusion lists empty. Definitions updated automatically during
the attempt: this is **not** a constant-definition experiment and does not reproduce
F23's historical environment. No protection was disabled or weakened.

Local receipts: `manual-before.json` and `manual-after.json`; cropped screenshots
show the Edge trust warning, Keep-anyway menu and setup completion. Raw guest paths
and transport addresses stay in task scratch, outside this public repository.

## Ledger catch-up from F39

[F39](2026-12-12-phase8-f39-windows-debug-adapters.md#native-windows-qualifications)
already qualified 15 Windows job rows on the verified native MSVC debug fixture
package. Each has its own completed result, failing saved-effect control and fresh
completed recovery. F40 credits that merged evidence under its standing debug ruling;
it does not claim to have rerun those jobs or to qualify their installer.

The F43 Windows area changes from **11 closed / 26 open** to **26 closed / 11 open
of 37**. Full-ledger totals become **176 tracked: 131 closed, 4 not needed, 41 open**.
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
- Only documentation changes; no product or app-map behavior changed.
- Still unproven: sign-in UI after manual installation; a matched harness comparison;
  release update rows; original F23 events; the historical detection cause; one-build
  full Windows qualification; physical hardware; native installer lock lifetime.
