# F94: packaged Windows attachment and parser workers

JS-662, 2026-12-14. **Pass in protected Windows 11 fixture-installer scope on F90's verified native debug package.**
This completes the Windows counterpart to [F81](2026-12-12-phase8-linux-attachment-workers-f81.md) on
[F90](2026-12-13-phase8-windows-final-qualification-f90.md)'s verified installer
(`Moss-7.0.0-debug-setup.exe`, SHA-256
`62b4a101e70d79617f99b404f07dfa11e81617d4ebd178496b52b2ad24f749a8`). In the
[F43 ledger](2026-12-12-phase8-row7-ledger-f43.md), the Linux and Windows half of
**Cross-platform packaged attachment/parser workers** closes in stated fixture-installer scope while the
Mac half stays **Still open** with Ben (`178 tracked: 146 closed, 4 not needed, 28 still open`;
`Clients and attachments`: `26 tracked, 19 closed, 0 not needed, 7 still open`; Row 7 alone:
`134 tracked, 113 closed, 4 not needed, 17 open`). Row 7 stays **Partly**.

## Exact package, worker source parity and running worker identities

Reused [F90's verified native debug installer](2026-12-13-phase8-windows-final-qualification-f90.md#source-and-packaging-receipt)
from `rust-phase7-windows-package.yml` run
[49157327675](https://github.com/motioneso/moss/actions/runs/49157327675) (`x86_64-pc-windows-msvc`,
profile `dev`, feature `fixture-web`), built from `3e5d8fca640100708faf15db6de6a08d4d36c6c3`. No
binaries were rebuilt, overlaid or patched for F94.

- Selected debug installer: `Moss-7.0.0-debug-setup.exe`, `73,044,989` bytes, SHA-256
  `62b4a101e70d79617f99b404f07dfa11e81617d4ebd178496b52b2ad24f749a8` (`installer-provenance.json`,
  verified at `2026-12-14T17:17:45Z` and re-verified on read-only guest ISO `D:\MossDebug.exe` before
  installation).
- Paired release installer (provenance check only, not installed): `Moss-7.0.0-setup.exe`,
  `58,703,272` bytes, SHA-256 `1e09ef0c6cbaaeb145664222f86cb09ab71b4549fd854789b8bf3c2b5431dc68`
  (`releaseSha256Before == releaseSha256After`; paired release `moss-server.exe` SHA-256
  `be73c4bb8113983c00f9559d08709004802fe805634875b0f7942df255c5d293`).
- Source parity against current `main` (`701c6a7254610147a3544d44ad0290cee5f986bd`,
  `worker-source-parity.json`): `git diff 3e5d8fca640100708faf15db6de6a08d4d36c6c3..701c6a7254610147a3544d44ad0290cee5f986bd`
  is completely empty across `rust-spike/shell/attachments`, `rust-spike/shell/app`,
  `rust-spike/shell/launcher`, `rust-spike/shell/connect`, `rust-spike/shell/contract`,
  `rust-spike/shell/ui`, `rust-spike/shell/windows-packages`, `rust-spike/vault`,
  `rust-spike/chat-store`, `rust-spike/safety-core`, `rust-spike/bundled-db`,
  `rust-spike/portability`, `rust-spike/keystore`, `rust-spike/network`, `rust-spike/Cargo.*` and
  `rust-spike/shell/Cargo.*`. In `rust-spike/agents`, zero runtime lines changed (the only edit is a
  `#[cfg(test)]` unit-test `tempdir_in` path in `rust-spike/agents/src/runner.rs`). Unrelated non-test
  edits on `main` since `3e5d8fca64` (`rust-spike/module-host/src/dispatch.rs` returning HTTP 404 for
  uninstalled optional module routes, `modules/meetings/host/src/package.rs` test stand-in manifest
  validation, `modules/scratchpad/` metadata/WIT and `modules/people/ui/` test configuration) do not
  touch attachment admission, `--attachment-parser`, chat persistence/replay, `moss-runner.exe` or
  `moss-tool-gateway.exe`.
- Installed program root: `<GUEST_HOME>\AppData\Local\Programs\Moss\versions\7.0.0-debug\`.
- All **2,341** `install-manifest.json` payload files and all **11** root copies (`moss-launcher.exe`
  plus 10 runtime DLLs under `<GUEST_HOME>\AppData\Local\Programs\Moss\`) matched with `0` mismatches
  both immediately after installation (`install-integrity.json`, `2026-12-14T17:30:17Z`) and after all
  admission, deadline, read and replay controls completed (`final-integrity.json`,
  `2026-12-14T17:43:59Z`).

| Program under installed root | SHA-256                                                            |
| ---------------------------- | ------------------------------------------------------------------ |
| `moss-server.exe`            | `22d1c27f2e83debe444589f5435435d57fd4f0a5a8deb3446dd8a288839081f4` |
| `moss-runner.exe`            | `950e11c5a83fee1f077235f9502c227adb3d25b8e48e27817c60ddf2d5213be6` |
| `moss-tool-gateway.exe`      | `973205d36647641e1366b567683f9416094234690471571651a044d5524c3ebf` |
| `moss-launcher.exe`          | `97502e7e22c724881d98170a631c6b13f86c357f36e0f0d401bec8edb2dfbd6f` |
| `moss-db.exe`                | `752fa003e8e71e0759dd98ccb7c24653cc19441cdb947f92992fbbaaeafda4fc` |

On Windows as on Linux, document sniffing and extraction run in a short-lived child copy of **the
packaged server** (`moss-server.exe --attachment-parser sniff-docx`, `pdf` or `docx`), spawned with
cleared environment variables and `CREATE_NO_WINDOW` (`0x08000000`). The guest observer enumerates
child PIDs of the running `moss-server.exe` via Win32 `CreateToolhelp32Snapshot`, reads each live
process's kernel image path via `QueryFullProcessImageNameW` and command line via
`NtQueryInformationProcess` (`ProcessCommandLineInformation`), and hashes the resolved executable file:

- Live service processes (`running-identities.json`): `moss-server.exe` PID `6244` (and `9424`,
  `5980`, `4780` across the three service restarts) and `moss-runner.exe` PID `1944` (and `2104`,
  `8284`, `8152` across restarts) all resolved to the installed paths and SHA-256 digests above.
- Observed parser worker children (`admission-*.json`, `deadline-*.json`, `worker-identities.json`):
  accepted-admission `sniff-docx` worker PID `7116`, rejected-admission `sniff-docx` worker PID
  `6696`, child-suspended deadline worker PID `1256`, parent-suspended deadline-control worker PID
  `6764`, restored-admission `sniff-docx` worker PID `10688`, initial-turn `pdf` worker PID `10508`
  and `docx` worker PID `10092` (parent `6244`), and fresh-session replay `pdf` worker PID `6432` and
  `docx` worker PID `10444` (parent `9424`) all resolved to
  `<GUEST_HOME>\AppData\Local\Programs\Moss\versions\7.0.0-debug\moss-server.exe` with SHA-256
  `22d1c27f2e83debe444589f5435435d57fd4f0a5a8deb3446dd8a288839081f4`.
- Live MCP gateway processes (`initial-reads.json`, `fresh-session-replay.json`): initial-turn gateway
  PID `9712` (spawned by synthetic agent PID `11240`) and fresh-session replay gateway PID `9916`
  (spawned by fresh synthetic agent PID `11080`) both resolved via `QueryFullProcessImageNameW` to
  `<GUEST_HOME>\AppData\Local\Programs\Moss\versions\7.0.0-debug\moss-tool-gateway.exe` with SHA-256
  `973205d36647641e1366b567683f9416094234690471571651a044d5524c3ebf`.

## Fresh protected Windows 11 guest and fixture setup

Exported the unmodified `clean-browser-pre-moss` Windows 11 snapshot into F94's task-owned scratch
`base.qcow2` (`qemu-img check` clean: `0` errors) and booted disposable overlay `js662-a`
(`4,352 MiB` RAM, 4 vCPUs) with `0` other VMs running and `18.9 GiB` (`19,814,504 KiB`) host memory
available (`boot-clearance.json`). The 12 GiB host memory guard stayed active throughout; available
host memory never fell below **13.79 GiB** across `355` samples (`0` guard trips). Original VM disks
were never booted.

At **2026-12-14T17:28:45.2062644Z** (`source-baseline.json`), the clean guest had `0` Moss program
folders, `0` Defender exclusions, `0` active threats, Defender signature `1.465.93.0`, a
resynchronized clock, and all five protections enabled (`AntivirusEnabled`,
`RealTimeProtectionEnabled`, `BehaviorMonitorEnabled`, `ioavEnabled`, `scriptScanningEnabled`).
Through the real Windows UAC prompt (answered solely via the approved private-file keyboard typer),
only the approved narrow `C:\mossagent` helper exclusion was added (`source-resumed-audit.json` at
`17:28:45.9710576Z`: `soleHelperExclusion: true`, `otherExclusions: 0`). Neither installed Moss
binaries (`%LOCALAPPDATA%\Programs\Moss`) nor the server instance
(`%LOCALAPPDATA%\Moss\servers\default`) live under `C:\mossagent`.

Running as the standard user (`elevated: false`), the guest installed `D:\MossDebug.exe`, verified all
2,341 manifest files and 11 root copies, passed direct `--attachment-parser` preflight on the
installed `moss-server.exe` (`parser-preflight.json`: `pdf` exit `0`, `docx` exit `0`, oversized
64 MiB `huge.docx` `sniff-docx` exit `1`), initialized `default` via `instance-fixture.exe`, migrated
keys into Windows DPAPI, started the packaged login service (`moss-launcher.exe service-start`), and
created a synthetic local owner account.

Two setup details are disclosed, with zero product changes:

- `D:\instance-fixture.exe` runs from read-only ISO media outside the installed version folder, so
  the standard-user driver prepended the installed `versions\7.0.0-debug` directory to that helper's
  `PATH` (per `rust-spike/cutover/parity/WINDOWS-DEBUG.md`) so Windows resolved the app-local Visual
  C++ runtime DLLs. Immediately after `instance-fixture.exe` stopped its bootstrap `postgres.exe`, the
  first immediate `service-start` hit a transient file-sharing violation (`os error 32` in
  `database.log` while Defender scanned the newly closed database files, matching F90's initial
  database-start observation); adding a 3-second post-close settle window started the packaged service
  cleanly and kept all three subsequent service restarts error-free.
- The local synthetic model (`opencode.cmd` -> `standin_attachment_agent.py`) lives strictly inside
  `<INSTANCE>\runner\programs\`, speaks the real `opencode acp` JSON-RPC 2.0 runner protocol, and
  reads attachments exclusively by calling `chat_readAttachment` through the packaged
  `moss-tool-gateway.exe`. No packaged binary was modified.

## Admission and deadline controls

| Real packaged Windows path                                                         | Observed result                                                                                        |
| ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Valid Word fixture admission (`f94-accepted.docx`)                                 | HTTP **201**; `sniff-docx` worker PID `7116` (`22d1c27f...`); `0.813` seconds                          |
| Compressed Word fixture declaring a 64 MiB `word/document.xml` entry (`huge.docx`) | HTTP **415**; `sniff-docx` worker PID `6696` (`22d1c27f...`); `0.828` seconds                          |
| Suspend real parser child (`NtSuspendProcess`) and leave parent server running     | HTTP **415** after `5.078` seconds; suspended child PID `1256` killed and reaped (`reaped: true`)      |
| Suspend both parser child and parent server (`NtSuspendProcess`) for `6.5` seconds | Child PID `6764` still alive while parent PID `6244` is suspended (`stillExistsWithParentSuspended`)   |
| Resume parent `moss-server.exe` (`NtResumeProcess`) in that deadline control       | Parent immediately kills/reaps child (`reaped: true`) and returns HTTP **415** (`7.344` seconds total) |
| Repeat valid Word admission with no suspension (`f94-restored.docx`)               | HTTP **201**; `sniff-docx` worker PID `10688` (`22d1c27f...`); `0.890` seconds                         |

As in F81, suspending the child alone proves the packaged Windows server terminates (`TerminateProcess`)
and reaps (`WaitForSingleObject`) a wedged parser subprocess at the 5-second budget (`5.078` seconds),
while also suspending the parent prevents the parent's enforcement loop from running so the child stays
alive past 6 seconds until the parent resumes (`7.344` seconds).

In `control-oracles.json`, the acceptance oracle (`status == 201`) exits **0** on
`admission-positive.json` and exits **1** on `admission-negative.json`
(`AssertionError: acceptance oracle: expected HTTP 201, got HTTP 415`). The six-second deadline oracle
(`seconds < 6.0`) exits **0** on `deadline-kill.json` (`5.078s`) and exits **1** on
`deadline-negative.json`
(`AssertionError: deadline oracle: expected completion before 6.0s, got 7.344s`).

## Parsing, saved vault bytes and fresh-session replay controls

Four real `POST /api/chat/attachments` uploads returned HTTP **201** (`uploads.json`). Uploading
`f94.txt` and `f94.png` spawned `0` `--attachment-parser` child processes
(`nonDocumentParserWorkersSpawned: {"f94.txt": 0, "f94.png": 0}`). During the initial chat turn
(`initial-reads.json`), synthetic agent PID `11240` called `chat_readAttachment` four times through
packaged `moss-tool-gateway.exe` PID `9712`, spawning packaged `pdf` worker PID `10508` and `docx`
worker PID `10092`, and verified PDF extracted text (`F42 PDF text fixture`), DOCX extracted text
(`Lane B DOCX resume fixture`), plain text (`F94 plain text fixture`), and the real MCP PNG image
content block (`type: "image"`, `mimeType: "image/png"`, base64 header matching `f94.png`), with
`replay: false`.

| Fixture    | Bytes | Expected and stored vault SHA-256                                  |
| ---------- | ----: | ------------------------------------------------------------------ |
| `f94.pdf`  |   595 | `b1f4f9b13f87269a03c5e55c2e0e1cbbbedaf4c9cfd0211d54d4887f2430dcfe` |
| `f94.docx` | 1,874 | `668a3e1e589b7fa518e2db84991a15304054364c356fc1be296c5f8705bbb204` |
| `f94.txt`  |    22 | `a74e0d53e1011f0e591aa5934b8cf3fcc42123014a2703b6e4d584a75daab177` |
| `f94.png`  |    68 | `6b1048f8a6d40bac0b2954c18fefa40c4ea7a96120fc2e54b7317c0e43c2bbec` |

In `saved-bytes.json`, one persisted PostgreSQL user message row (`persistedUserRows: 1`) holds the
four attachment manifests, and every corresponding vault `blob` under `<DATA_ROOT>\vault\private\<OWNER>\attachments\<ID>\`
matches its uploaded SHA-256 byte-for-byte (`exact: true`) with a non-empty `sentAt` marker
(`hasSentMarker: true`).

Stopping and restarting the packaged Windows service (`moss-launcher.exe service-stop` /
`service-start` in `fresh-session-replay.json`) replaced `moss-server.exe` PID `6244` with `9424` and
`moss-runner.exe` PID `1944` with `2104` (killing the prior runner tree via `taskkill /T /F`). Sending
a follow-up turn launched a fresh agent session (PID `11080` != `11240`) and fresh
`moss-tool-gateway.exe` (PID `9916` != `9712`), delivered the `<conversation>` saved replay block with
all four `attachmentId=` manifests (`replay: true`), spawned fresh packaged `pdf` worker PID `6432`
and `docx` worker PID `10444` under parent `9424`, and passed all four attachment content reads
(`pdf: true, docx: true, text: true, image: true`).

For the failing replay control (`replay-negative.json`), removing only the synthetic owner's
`tool_metadata - 'attachments'` key in PostgreSQL (while retaining all vault blobs and earlier
assistant replies), restarting the packaged service (`moss-server.exe` `9424 -> 5980`,
`moss-runner.exe` `2104 -> 8284`) and sending a new turn returned a new reply with
`{"docx": false, "image": false, "pdf": false, "replay": false, "text": false}`. The positive replay
oracle in `control-oracles.json` exits **0** on `fresh-session-replay.json` and exits **1** on
`replay-negative.json`
(`AssertionError: replay oracle: expected saved replay and all four reads, got {'docx': False, 'image': False, 'pdf': False, 'replay': False, 'text': False}`).
Restoring the saved `attachments` JSONB arrays, restarting again (`moss-server.exe` `5980 -> 4780`,
`moss-runner.exe` `8284 -> 8152`) and sending another new turn (`replay-restored.json`) restored
`replay: true` and all four attachment reads (`pdf, docx, text, image: true`). Each check inspects the
newly appended assistant reply for that turn, never an older message.

## Protection audit, checks and disposition

At **2026-12-14T17:47:18.7335427Z** (`source-final-protection.json`), the final elevated Windows
Defender audit confirmed all five protections remained enabled (`AntivirusEnabled`,
`RealTimeProtectionEnabled`, `BehaviorMonitorEnabled`, `ioavEnabled`, `scriptScanningEnabled`),
`soleHelperExclusion: true` (`C:\mossagent`), `otherExclusions: 0`, `activeThreats: 0`,
`detectionHistoryCount: 0` and `installedMossResources: 0`.

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**, exit `0`.
- `python3 -m unittest discover -s rust-spike/shell/windows-packages -p 'test*package*.py' -v`:
  **54 passed**, exit `0`.
- `python3 rust-spike/shell/windows-packages/negative-controls.py`: **24 passed**, exit `0` (each
  guard-removal mutant fails its targeted child test; driver exits `0`).
- Packaged Windows parser preflight, live process attribution, 5 HTTP admission/deadline checks, 4
  initial tool reads, vault byte and `sentAt` comparisons, fresh-session service-restart replay,
  missing-metadata failing control, restored replay recovery, all 3 positive/negative oracle pairs
  (`0`/`1`), and pre/post 2,341-file manifest checks: **pass**.
- Scoped Prettier, Markdown link/anchor/count audit and `git diff --check`: **pass**.
- Only this report and the [F43 ledger](2026-12-12-phase8-row7-ledger-f43.md) change. No Rust,
  JavaScript, TypeScript, app-map or product behavior changed.

Proof recipe: titled **Rust phase 8 follow-up F94: packaged attachment and parser workers on Windows · Proof**
(recorded on `herdr-task ready`). Disposable guest `js662-a` is destroyed and undefined; temporary
disk images, overlays, ISO media, private credentials/words, empty target folder and devport
reservation are removed or released (`cleanup.json`), and F90's retained artifacts remain intact.

## Not proven

- Mac packaged attachment/parser workers, deadlines, admission or replay (remains **Still open** with
  Ben in the separated Mac ledger row).
- Runtime execution of the paired release-profile installer `Moss-7.0.0-setup.exe` (`1e09ef0c...`),
  which was verified for unchanged paired provenance while runtime checks ran on F90's paired
  `fixture-web` debug installer `Moss-7.0.0-debug-setup.exe` (`62b4a101...`).
- Real external AI providers/models, external interactive sign-in, real user accounts or personal
  documents.
- Browser or desktop UI composer file-chooser/clipboard attachment interactions on Windows,
  upgrade/adoption flows, or physical Windows hardware.
- OS virtual-address-space memory rlimits on Windows (`RLIMIT_AS` in `documents.rs` is Linux-only;
  Windows enforces `MAX_DOCUMENT`, `MAX_EXPANDED`, `MAX_PAGES`, `MAX_TEXT` and `MAX_WIRE` bounds plus
  the parent's 5-second `TerminateProcess` deadline) or Windows OS-level agent file confinement
  (`confine.rs` remains unenforced on Windows).
- Production cutover readiness or approval to move production.
