# Windows debug fixture adapters (F39)

These adapters select F23's 15 debug rows. Host adapter tests are not Windows
row qualifications. The [F39 report](../../../docs/superpowers/reports/2026-12-12-phase8-f39-windows-debug-adapters.md)
records the actual native packages and guest results. The two additional upgrade
rows use a separate signed-feed fixture.

## Build the paired installers

Dispatch `rust-phase7-windows-package.yml` on the desired branch with
`fixture_debug=true`. This builds the normal release first, uploads its unchanged
`unsigned-windows-installers` artifact, then builds a debug server with
`fixture-web`. The separate `debug-windows-fixtures` artifact contains:

- `Moss-7.0.0-debug-setup.exe`, using the release's staged programs, web assets,
  PostgreSQL, OpenSSL, runtime DLLs and first-party bundle, with only its server replaced.
- `instance-fixture.exe` and `seal-ai-credential.exe` for disposable setup.
- `paired-build.json`: source commit, both run IDs (the same run), target,
  profile, features, both installer hashes, both server hashes, and the release
  installer hash before and after debug packaging.

`native_run_id` is ignored when requesting fixtures so an older installer cannot
be paired with a new debug server. With the input off, the release build command,
builder and upload paths are unchanged. Host tests prove stage-copy behavior;
the completed MSVC run's paired hashes establish actual installer preservation.
These packages are unsigned. A debug package must never be distributed as a release.

### Fixture archive when Defender blocks the installer

Leave `fixture_debug=false` and dispatch the same workflow with
`native_run_id=<paired-run>` and `fixture_archive=true`. This mode skips the native
compiler and release installer gate. A Windows runner downloads both artifacts,
checks the source run against the paired commit and both installer hashes, runs
the debug installer there, validates every versioned manifest payload digest, and uploads
`debug-windows-fixture-archive` with its ZIP hash and source/extraction run IDs.
It does not add an unpacking tool or change the release installer.

Verify `archive-build.json` and unpack its ZIP into the disposable owner's normal
Moss programs folder, outside the agent-folder exclusion. This stages the same
native fixture files for job proofs; it does **not** qualify the installer,
shortcuts, registration or uninstall on that VM. Keep any observed Defender
installer finding open. Do not move installed product files into the exclusion.

## Prepare the disposable guest

Follow the current task's VM clearance, memory guard and credential rules. F37's
working setup is a fresh pre-Moss snapshot, the approved agent-folder-only Defender
exclusion through the real admin prompt, and a file-based PowerShell startup.
Copy its setup; do not modify its original scripts or widen its exclusion. Resync
the clock after a restore. See the [F37 report](../../../docs/superpowers/reports/2026-12-12-phase8-f37-windows-defender-and-release-rows.md).

Verify the downloaded installer against `paired-build.json` before installing it.
Create a fresh synthetic instance with the supplied fixture and the existing
`guest_windows.py` setup path. Put the parity Python files and
`seal-ai-credential.exe` under the owner's `p` folder, as the shared model checker
expects. When invoking the separate MSVC fixture helpers, include the selected
programs directory in that process's `PATH` so they find the package's Visual C++
runtime DLLs. Copy the selected package's `vcruntime*.dll` files beside the
sealing helper as well, checking their hashes: its existing caller passes an
explicit environment containing only the fixture key, so it does not inherit
`PATH`. Keep these tooling copies outside the Defender exclusion.
Use file-backed native calls and explicit completion records for setup scripts
that leave the service running. `Start-Process -Wait` also waits for service
descendants; `WaitForExit()` avoids that wait, but its process object's `ExitCode`
was null in this guest. Neither an empty exit-code property nor exit zero alone
proves setup completed. Keep the generated account, AI key and peer credentials
out of results.

Copy F27A's Google/Outlook peers and F31's corrected-date mail/Plaid peers into the
task scratch folder. Start them on the host, with the existing stand-in control
protocol, plus the model and push peers from `cutover/fixtures/fixtures.py`.
Use F31's `out/fake-mail-current-date`, not its original root `fake-mail`: the
original peer stamps every APPEND with March 2, so a real recent-mail refresh
correctly finds no newly appended mail. Before the VM run, append a fresh marker
and prove that IMAP `SINCE` today finds it while `SINCE` tomorrow excludes it.
Host-facing services/forwarders use claimed devports. Expose them only to this
disposable guest using the established VM forwarding method. The Windows adapter
uses raw TCP relays, so the same relay transports HTTP and TLS mail. No Windows
inbound firewall rule is needed for these guest-initiated connections.

Write a private guest JSON config with these fields:

| Field       | Meaning                                                                                                                                                                                                                       |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `upstreams` | Eight plain HTTP origin strings, indexed by `control`, `google`, `outlook`, `plaid`, `push`, `model`, `imap`, `smtp`; each has an explicit forwarded host port and no URL path. The mail streams inside the relay remain TLS. |
| `mail`      | `username`, `password`, `tls: true`, and `certificate`: the guest path to the one mail peer certificate. `tls: false` selects the existing plain GreenMail fixture instead.                                                   |
| `secrets`   | The stand-in runner's `googleId`, `googleSecret`, `plaidId`, `plaidSecret`, `plaidPrivate`.                                                                                                                                   |

The upstream control service must implement `/cmd/google`, `/cmd/outlook`,
`/cmd/plaid` and `/read/google` as `standins_host.py` does. The push service must
implement `/push/...` and `/receipts` as the existing push fixture does. Mail's
certificate must be copied as a certificate, never as a private key.

## Run one row

From the copied parity folder in the guest, start the synthetic instance before
each invocation. Configuration authenticates before its fixture restart, and the
previous invocation stops the service:

```powershell
$programs = "$env:LOCALAPPDATA\Programs\Moss"
$selected = (Get-Content "$programs\current" -Raw).Trim()
$env:PATH = "$programs\versions\$selected;$programs;$env:PATH"
& "$env:LOCALAPPDATA\Programs\Moss\moss-launcher.exe" service-start "$env:LOCALAPPDATA\Moss\servers\default"
python guest_windows_debug.py --config C:\mossagent\peers.json --only job:connectors:google-sync --out C:\mossagent\google-result.json
```

Every invocation binds the eight guest loopback ports, saves the debug settings,
starts the Windows login service with the push redirect in its process environment,
and runs exactly one existing checker. It stops the service before closing the
relays. Repeat this invocation for each selected row. The redirect is for the
explicit service start, not a later Task Scheduler logon.

Push planting reuses `guest_push.py`'s Node crypto helper and public RFC vectors.
It requires an already available Node executable on the guest; this adapter never
installs one. F39 verified native Node v22.22.2 and the signed-feed TLS/Ed25519
controls on Windows. F39's actual push deliveries also prove worker key
compatibility. The helper's sealed envelope key ID is set to the
persisted `modules.json` `ai_key_id` (or the worker's default `v1`); the worker
must still successfully decrypt and deliver it.

Finance sync needs the connect-poll row to establish its synthetic bank first.
Calendar day-plan and meeting-notice rows need the copied model fixture and the
sealing helper; their existing account-zone and internal-handoff requirements
still apply. Calendar day-plan reservation was a separate fixture difficulty in
F27A and may need F32's more specific apply-job adapter.

## Qualification remains separate

A positive row file is insufficient. For each actual Windows run, record its
completed run ID and its exact saved result, then use the same result predicate
after removing or changing that result on the disposable instance. The control
must fail while the original job remains completed; rerun to show recovery.
F31's adapters and `cutover/rehearsal/moved_job_controls.py` provide that pattern.
Attribute outbound receipts to that row's own observation window and marker,
excluding sign-in/discovery traffic. F39's task-owned batch adds these controls
and recovery runs; the report records its actual qualifications. The standalone
command above still runs a positive checker and needs this additional evidence.
Before planting another Google case, wait for all prior sync chunks to finish:
the first completed Calendar chunk can leave Email chunks that still save the
account's status and cursor. Quiet automatic mail schedules as F31 does so they
cannot consume a new marker before its observed refresh.
For a combined refresh, wait for that refresh ID's terminal account results,
including all Google pages, rather than treating the first completed page as the
whole refresh. F39's native debug batch allows 300 seconds for this and retains
the final completed job from each provider under that same refresh ID.

Keep SQL output UTF-8 on both sides of the Windows `psql` subprocess. The driver
sets `PGCLIENTENCODING=UTF8` and decodes UTF-8 explicitly. Its native reproduction
otherwise turned Calendar's curly apostrophe into three CP1252 characters,
changing the manifest hash and causing its queued job to be refused. The native
package itself was unchanged; this fixes the proof driver's decoding.

Host checks:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/windows-packages -p 'test*package*.py'
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/cutover/parity
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/cutover/fixtures
pnpm exec vitest run tests/unit/ci-phase-deadlines.test.ts
```

F39's scratch `host-smoke.py` additionally drives the retained real stand-in
binaries through all eight relay channels. It checks valid/refused Google and
Plaid authentication, Outlook sign-out, dated TLS IMAP APPEND/FETCH, separate SMTP send and bad-password
refusal, model responses, push receipts and a wrong-delivery-key judge. This checks adapter
transport on Linux; it does not execute the Windows product or prove any of the 15 rows.

The archive also copies root `package.json` and `uninstall-cleanup.ps1` without
independent digest checks, and checks `current` against the debug version.
