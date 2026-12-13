# Phase 8 F68: Windows first-launch proof (JS-626)

## Current result

**Partial: the exact old release creates a separate Moss console on a fresh
Windows copy. The fixed-release installation and foreground/no-console result
remain unproven.** No account was created. F67's ledger item stays open.

The proof recipe is `rust-phase-8-follow-up-f-6bbb`, titled
**Rust phase 8 follow-up F68: prove the Windows first-launch fix on a fresh install · Proof**.
It contains new cropped screenshots and actual process, protection and host-check
receipts from this task. Its initial version documents the old-release control,
not a fixed-release pass.

## Native fixed-build paths

The background watcher monitors the original
[run 49052047922](https://github.com/motioneso/moss/actions/runs/49052047922),
source `e2e1ff6d10b1704f7133cd0f9e9ff0ead64561d0`. It has not been cancelled.
After more than 20 minutes queued, this task also requested
[F39's paired native release/debug path](2026-12-12-phase8-f39-windows-debug-adapters.md#native-pair-and-unchanged-release-output)
as [run 49053866711](https://github.com/motioneso/moss/actions/runs/49053866711),
source `03655b8d5c43df14d7571397b0832ab452e8d119`. Git ancestry confirms that
source includes the fixed F67 commit. The fallback requests the real release
first and a separate debug fixture afterward; an earlier F39 installer cannot
stand in for a fixed release.

At **2026-12-13 02:09:26 UTC**, both runs were queued with no artifacts. No fixed
installer has been downloaded or installed. The coordinator subsequently freed
runner capacity; this task continues watching in the background rather than
closing the finding on that queue snapshot.

## Fresh old-release control

Used the exact [F40](2026-12-12-phase8-f40-windows-manual-install.md#package-and-manual-attempt-boundary)
release from [run 48843873612](https://github.com/motioneso/moss/actions/runs/48843873612),
source `fceb6b6e4c980d9340b113ba7fb867fac3ad37e2`. Host, guest preflight and guest
final hashes all equal:

```text
8932e672c59aca489f39b12f411133242a73d4ffc2f2028ddddbbbe697d84127
```

Exported the clean pre-Moss browser snapshot into task scratch without changing
the source snapshot. This is a new guest disk, not F40's installed guest. Before
boot there were zero other running VMs and 36.7 GiB available. A separate 12 GiB
memory guard remained active. The guest clock was resynchronized before proof.
The preflight at **01:58:16 UTC** recorded zero installed Moss files, enabled
real-time and behavior protection, zero exclusions and signature `1.465.69.0`.

The original installer bytes were transported on read-only ISO media and opened
under the ordinary Windows test user. This control does not repeat Edge download
or unsigned-publisher warnings. Accepted the per-user default folder, Next,
Install and Finish with **Open Moss** checked; setup completion was observed.
No command agent or parity fixture installed or configured the product.

Selected **This computer**, cancelled the firewall permission prompt, and used
the approved private-file keyboard typer for the Windows recovery-key password.
The disk screen reported **Unknown**. A one-shot accessibility helper pressed
Continue and filled the three requested recovery-word fields through their real
controls. Its receipt records only 24 words, three requested, three filled and
success. No word was put on the clipboard or exported by the helper. A later
metadata-only UI query confirmed zero displayed words and the real **Sign in**
button before the sign-in screenshot. No sign-in fields were filled and
**Create owner account** was not selected.

### What the control proves

The initial welcome window appeared in front in this attempt. Windows Task View
later showed the real sign-in window and a separate terminal named for the
installed `moss-app.exe`. Selected that existing terminal through Task View to
capture its actual first-run disk-check output. **This proves the unwanted
console exists; it does not reproduce F40's natural foreground ordering.**
The selection did not create a replacement console or restart Moss.

The **02:08:36 UTC** normal-user process/window receipt recorded:

| Observation                 | Result                                                                           |
| --------------------------- | -------------------------------------------------------------------------------- |
| Observation helper elevated | `false`                                                                          |
| Moss desktop                | `moss-app`, PID 7588                                                             |
| Stable/service launchers    | PIDs 2284 and 9508                                                               |
| Running helpers             | `moss-db` 10776, `moss-server` 9660, `moss-runner` 3320, 13 PostgreSQL processes |
| Extra Moss console window   | Title ends `moss-app.exe`; owned by `WindowsTerminal`, PID 9248; not offscreen   |
| Main Moss window            | `Moss · This computer`, PID 7588; not offscreen                                  |

The receipt also lists `conhost`, `OpenConsole`, and the observation helper's own
`cmd`/PowerShell processes. Those console hosts are **not all attributed to
Moss**. The separate Moss-titled terminal and its captured product output are the
specific failure control. An initial native window collector did not finish;
it was stopped and replaced by the existing F40-style UI Automation/Get-Process
collection. Its missing output is not represented as a process-trace pass.

The final elevated query at **02:09:17 UTC** recorded enabled real-time,
behavior, downloaded-file and script protection; all four exclusion lists were
empty. Signature remained `1.465.69.0`, the installer hash was unchanged, and both
threat cmdlets returned zero entries. An empty event-query result is retained,
but this task does not claim a separately verified complete Defender event audit
or a finding about F23's historical detection cause.

The control guest shut down cleanly at **02:10:10 UTC**, before waiting for the
fixed package. It must not be reused as the fixed release's fresh copy.

## Checks and ledger

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- Windows package Python discovery, `test*package*.py`: **54 passed**.
- Windows package guard-removal controls: **24 passed**.
- No local Cargo build or live development/production database was used.

Only the F67 ledger row and runbook row 5 wording change. No item closes, so
counts remain **177 tracked: 132 closed, 4 not needed, 41 open**; Windows remains
**38 tracked: 27 closed, 11 open**. Row 7's separate **133 tracked: 105 closed,
4 not needed, 24 open** remains unchanged.

## Not done

- Download a release built from F67 or later and record its actual hash/provenance.
- Install that release under a normal user on another fresh clean copy, protection on.
- Observe its real sign-in path, running helpers without console hosts, zero
  terminal windows and natural foreground placement; capture a cropped screenshot.
- Compare that completed fixed result with this newly executed old-release control.
- Physical Windows hardware, account creation and behavior beyond sign-in.
