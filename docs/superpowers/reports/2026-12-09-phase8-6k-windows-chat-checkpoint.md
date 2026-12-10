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

| Protection | Code | Test |
| --- | --- | --- |
| Gateway lease is required before any tool list | `gateway.rs` hello check | `loopback_gateway_serves_a_list_only_after_the_right_lease` fails with the check removed |
| Only `127.0.0.1` is dialled | `ipc.rs` `loopback_target` | `only_loopback_addresses_are_dialled` fails with the filter removed |
| Hello secret before the runner is ready | `moss-runner.rs` `serve` | 6i test, Unix socket only; the same code path serves TCP but has no TCP test |
| Agent environment is cleared | `runner.rs` `launch_spec` | unchanged 6i tests |

The launcher deletes `runner.addr` and `runner.secret` when it starts and when it stops the runner, so the server never dials a port a dead runner left behind. The server still does not check that the listener on the port is the runner before it sends its secret, so a program that grabs the port after a crash while the runner is down could receive it. That is a residual gap.

A loopback port is reachable by any local user, so the secret and the lease are the only gate between local users. The planned fix is an AppContainer plus named pipes.

## Verified

- Agents crate: 48 tests pass. It type-checks for `x86_64-pc-windows-msvc`.
- Server runner tests: 30 pass, including the new loopback bridge test.
- Launcher and server suites pass. Packaging tests (43) and negative controls pass; `test_install.py` (16) passes.

## Not done

- The Windows VM proof (`chat-tools` on a fresh VM, from the installer, as a standard user, with the three negative controls). No Windows build path exists: this box has no Windows linker or C toolchain (the `ring` crate needs `lib.exe`), `cargo-xwin` was not approved, and every GitHub build is queued.
- Server and launcher have not been compiled for Windows.
- Codex sign-in is unavailable on Windows (the 6j stub remains).
- Windows file confinement (see above).
