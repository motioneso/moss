# Phase 8 F68: Windows first-launch proof (JS-626)

## Result

**Visible-window and natural-foreground checks pass on a fresh installation of
F67's actual release. The stricter helper/no-console-host requirement fails.**
Four `conhost.exe` processes were already running under Moss helpers before the
console attachment probe. F67's ledger item therefore stays open. Both old and
fixed releases reached the real sign-in page; no account was created.

The proof recipe is `rust-phase-8-follow-up-f-6bbb`, titled
**Rust phase 8 follow-up F68: prove the Windows first-launch fix on a fresh install · Proof**.
It pairs newly captured old-console and fixed-launch screenshots with actual
focus, process, console-query, protection and host-check receipts. A missing
visible window is not presented as absence of a console host.

## Actual fixed release and native build

Used the real release from the original
[run 49052047922](https://github.com/motioneso/moss/actions/runs/49052047922),
source `e2e1ff6d10b1704f7133cd0f9e9ff0ead64561d0`, the F67 product fix.
That run was not cancelled. Its native Windows console/output regression passed
at **2026-12-13 02:23:02 UTC**. The release build finished at **03:38:27 UTC**;
the unsigned-installer upload finished at **03:38:30 UTC**. The background watcher
downloaded artifact `16654935434`, `unsigned-windows-installers`. The actual
`Moss-7.0.0-setup.exe` host, guest preflight and guest final SHA-256 all equal:

```text
01ab2f34875e7e37bac23d981b439aea078d44063cc8c4f62a068fc809214a52
```

This is the release installer, not `Moss-admin-control.exe` or a debug fixture.
The native step and successful release upload do not assert a green whole
workflow or downstream installer gate.

After more than 20 minutes queued, this task also requested
[F39's paired native release/debug path](2026-12-12-phase8-f39-windows-debug-adapters.md#native-pair-and-unchanged-release-output)
as [run 49053866711](https://github.com/motioneso/moss/actions/runs/49053866711),
source `03655b8d5c43df14d7571397b0832ab452e8d119`. Ancestry confirms that it
includes F67. That fallback was not used for this installed proof; the original
run supplied the release.

## Fresh fixed-release copy

Created another new disk from the same clean pre-Moss snapshot export, after
shutting down and discarding the old control disk. Boot clearance recorded zero
other VMs and **33.5 GiB available**. Only one Windows guest ran at a time; the
12 GiB memory guard was active. The guest clock was resynchronized before proof.
The **03:45:54 UTC** preflight recorded zero installed Moss files, enabled
antivirus/real-time/behavior protection, zero exclusions, zero threat entries and
signature `1.465.70.0`.

Transported the unchanged installer on read-only ISO media, accepted the ordinary
user's default per-user folder, Next and Install, and observed setup completion
with **Open Moss** checked. Administrative prompts were for clock/protection
observations, not installation. This proof does not repeat Edge download or
unsigned-publisher friction and does not settle the separate signing/ship finding.

### Untouched first launch: pass

Armed a hidden metadata-only observer before clicking installer Finish. It never
called a focus-setting API. There were no Moss clicks or keyboard actions before
the initial screenshot and these three observations:

| UTC          | Focused WebView PID | Focused top-window PID | Moss app PID |
| ------------ | ------------------: | ---------------------: | -----------: |
| 03:48:47.596 |                9476 |                   7988 |         7988 |
| 03:48:52.915 |                9476 |                   7988 |         7988 |
| 03:49:03.265 |                9476 |                   7988 |         7988 |

The process-parent records link the WebView focus to `moss-app.exe` 7988. The
window inventory names the Moss window and an offscreen diagnostic PowerShell
window; no visible terminal was present. The cropped screenshot shows the real
**Where does your Moss live?** page in front. This is the installed observation
that F67's source focus request alone could not prove.

### Local setup and sign-in boundary

Selected **This computer**, cancelled the firewall permission prompt, and supplied
the Windows recovery-key credential only through the approved private-file
keyboard typer. Disk encryption displayed **Unknown**. An early accessibility
Continue attempt found setup still running and changed no Moss control. A
metadata-only wait then observed the disk screen's Continue button. The same
one-shot accessibility helper as the control pressed it and filled the three
requested recovery-word fields in memory only. Its receipt records 24 words,
three requested, three filled and success; no words were exported or copied to
the clipboard.

At **03:56:35 UTC**, the UI receipt reported zero displayed words and the real
**Sign in** button. The subsequent screenshot shows empty sign-in fields.
**Create owner account** was never selected. No command agent or parity fixture
configured the product before sign-in.

### Running helpers: console-host criterion fails

The normal-user (`elevated: false`) process/window query at **03:56:36 UTC**, before
any console attachment query, recorded all six required process families:
`moss-app` 7988, `moss-db` 10168, launchers 9992 and 3772, `moss-server` 9648,
`moss-runner` 9564, and 13 PostgreSQL processes including root 1344.
It also recorded these four product-owned console hosts:

| Console host PID | Parent PID | Parent process    |
| ---------------: | ---------: | ----------------- |
|             7952 |      10168 | `moss-db.exe`     |
|             2876 |       1344 | `postgres.exe`    |
|             7340 |       9648 | `moss-server.exe` |
|             7228 |       9564 | `moss-runner.exe` |

The **03:57:14 UTC** native API query detached only its observer's own console,
calibrated against that detached observer, then called `AttachConsole` for each
of the 19 running product processes. The app and two launchers returned false
with error 6. The other 16 processes attached successfully but returned a zero
`GetConsoleWindow` handle. Accordingly, the query's `allNoConsole` result is
**false**. Last-error values after successful attachment are undefined/stale and
are not interpreted. [Microsoft's AttachConsole contract](https://learn.microsoft.com/en-us/windows/console/attachconsole)
describes error 6 for a process without a console.

The four console-host parent links were captured **before** the attachment
query; they were not introduced by that probe. The observation scripts also had
their own PowerShell/terminal/console processes, separately identified in the
receipt. Those are not attributed to Moss. F67's native zero-window probe and
these visible-window passes do not prove the stronger absence-of-hosts condition.

### Final protection and shutdown

The **04:00:01 UTC** final elevated query recorded enabled antivirus, real-time,
behavior, downloaded-file and script protection; all four exclusion lists were
empty. Signature remained `1.465.70.0`, both threat cmdlets returned zero entries,
and the installer hash was unchanged. As with the old control, an empty event
query is not a separately verified complete Defender event audit.

Guest shutdown was confirmed at **04:02:27 UTC**. Its definition and fresh test
disk were removed; the memory guard was stopped. No task-owned guest remains running.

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
fixed package. Its disk was discarded before creating the fixed release's fresh copy.

## Checks and ledger

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- Windows package Python discovery, `test*package*.py`: **54 passed**.
- Windows package guard-removal controls: **24 passed**.
- The strict installed no-console predicate fails; the actual four product-owned
  hosts above are retained as the failure evidence.
- No local Cargo build or live development/production database was used.

Only the F67 ledger row and runbook row 5 wording change. No item closes because
the helper-host requirement fails. Counts remain **177 tracked: 132 closed,
4 not needed, 41 open**; Windows remains **38 tracked: 27 closed, 11 open**.
Row 7's separate **133 tracked: 105 closed, 4 not needed, 24 open** is unchanged.

## Not done

- A first-launch run without the four helper console hosts. Removing them and
  repeating the process proof is required before closing the full F67 item.
- Individual console attachment/host-lifetime tracing for every transient helper
  or later configured-agent/update path; the PID query covers the running set.
- Reproducing F40's natural foreground failure: this task's old welcome was in front.
- Physical Windows hardware, full Windows qualification, account creation and
  behavior beyond sign-in, or attribution of historical Defender detections.
