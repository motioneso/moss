# Phase 8 part 6k: Windows chat checkpoint

Status: code complete and tested on Linux; the Windows run is not done.

## What changed

- The server, runner and tool gateway talk over loopback TCP (`127.0.0.1`, system-chosen port) when Unix sockets are unavailable. The runner writes `runner.addr`; the server prefers it over a stale `runner.sock`.
- Unix sockets are unchanged. `moss-runner --loopback` forces loopback on Unix so the path is tested on Linux.
- The runner builds a Windows agent environment (PATH, SystemRoot, USERPROFILE, APPDATA, TEMP) and stops the whole agent process tree with `taskkill /T /F`.
- The Windows installer stages `moss-runner.exe` and `moss-tool-gateway.exe`. The staging check refuses a package missing either.
- The runner starts under the launcher service, so uninstall removes it with the other programs (the uninstall cleanup stops every process whose path is inside the install folder).

## What stops one account reading another's files on Windows

Nothing at the file level. Windows has no confinement here. Every account's agent runs as the person who installed Moss, so it can read other accounts' folders, `runner.secret`, the gateway lease and the server's data. This matches macOS, and `moss-confine` reports `enforced: false` with that text.

Protections that do exist, each with a test that fails when the protection is removed:

| Protection                                     | Code                       | Test                                                                                     |
| ---------------------------------------------- | -------------------------- | ---------------------------------------------------------------------------------------- |
| Gateway lease is required before any tool list | `gateway.rs` hello check   | `loopback_gateway_serves_a_list_only_after_the_right_lease` fails with the check removed |
| Only `127.0.0.1` is dialled                    | `ipc.rs` `loopback_target` | `only_loopback_addresses_are_dialled` fails with the filter removed                      |
| Hello secret before the runner is ready        | `moss-runner.rs` `serve`   | 6i test, Unix socket only; the same code path serves TCP but has no TCP test             |
| Agent environment is cleared                   | `runner.rs` `launch_spec`  | unchanged 6i tests                                                                       |

The launcher deletes `runner.addr` and `runner.secret` when it starts and when it stops the runner, so the server never dials a port a dead runner left behind. The server still does not check that the listener on the port is the runner before it sends its secret, so a program that grabs the port after a crash while the runner is down could receive it. That is a residual gap.

A loopback port is reachable by any local user, so the secret and the lease are the only gate between local users. The planned fix is an AppContainer plus named pipes.

## Verified

- Agents crate: 48 tests pass on Linux. It type-checks for `x86_64-pc-windows-msvc`.
- Server runner tests: 30 pass on Linux, including the new loopback bridge test.
- Launcher and server suites pass. Packaging tests (43) and negative controls pass; `test_install.py` (16) passes.

## Windows run (GNU build, not the shipped build)

The Windows programs were built with mingw-w64 for the `x86_64-pc-windows-gnu` target, because this box has no MSVC toolchain. The shipped installer is built for MSVC on GitHub. This run shows the runner, gateway and loopback bridge work on Windows; no real chat turn ran. It does not show the shipped MSVC build works.

The server and launcher were also built for Windows. They ran in a fresh Windows 11 Enterprise VM (copy of the clean-pre-moss snapshot), as the standard user `MossTest`, not from the installer. The search-model library was switched to load at run time for the build only (no prebuilt binary exists for the GNU target); that edit is not committed.

- Agent library tests on Windows: 33 pass, 0 fail (35 on Linux; the 2 Unix-path tests are now Unix-only, and the 48 earlier figure also counts the runner and gateway program tests). Three of the 33 need the build machine's source folder to exist, so it was created in the VM.
- Server runner tests on Windows: 25 pass, 2 fail. Both failures are in the model relay tests and panic at `Instant - Duration` underflow on a freshly booted VM; they are not chat-transport code and were not changed.
- Server `loopback_bridge_forwards_results_and_explicit_conversation_boundary` passes on Windows.
- Real programs: `moss-runner.exe` writes `tcp://127.0.0.1:<port>`, listens on `127.0.0.1` only, and closes a client that sends the wrong secret without a reply. `moss-tool-gateway.exe` dials that loopback address and sends its lease.
- Negative controls: with the runner exe deleted no runner starts; with the gateway exe deleted no gateway dials; a stale `runner.addr` (port 1) is replaced by the real address.

## Not done

- No end-to-end chat turn with a real agent on Windows (no agent sign-in in the VM) and no run from the installer.
- The shipped MSVC build is unverified; the installer build on GitHub is the check.
- The gateway answering an `initialize` request was not observed in this run.
- Codex sign-in is unavailable on Windows (the 6j stub remains).
- Windows file confinement (see above).
- Two model relay tests fail on a freshly booted Windows VM (clock underflow in the test).

## Follow-up (JS-537)

- The gateway program answering `initialize` and `tools/list` over loopback now has a test that runs the real program (`rust-spike/agents/tests/gateway_binary.rs`). It passes on Linux and fails when `initialize` handling is broken. It has not been run on Windows.
- Windows and macOS confinement is designed, not built: `docs/superpowers/specs/2026-12-09-rust-agent-confinement-windows-macos-design.md`.
- Still not done: the real chat turn on a Windows VM from the installer. The installer needs Inno Setup (not on this box and not approved to install), and there is no Windows parity driver or Windows stand-in agent yet.
