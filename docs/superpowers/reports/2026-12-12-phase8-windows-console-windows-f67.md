# Phase 8 F67: Windows first-launch console windows (JS-625)

## Result and remaining proof

**The source fix and host regression checks are present. The Windows visibility
finding stays open.** No fixed-release installation, foreground screenshot or newly
run old-package VM control has been collected in this task. F40's earlier terminal
observation is background evidence, not a substitute for that control.

Product commit `e2e1ff6d10b1704f7133cd0f9e9ff0ead64561d0` was pushed and its
[native release build was requested](https://github.com/motioneso/moss/actions/runs/49052047922).
The run is queued. The one-session boundary and unavailable native package prevent
claiming the requested installed result. No VM was booted, no exclusion was added
and no protection setting was changed.

## Source-derived process inventory

This inventory follows the installed shortcut/installer action, `moss-launcher
moss-app`, and the first-run **This computer** path. It records what the code can
start, not a measured Windows process trace. All source paths below are relative
to `~/Jarv1s`.

| Process or family                                                             | Trigger and source                                                                                                               | Before the fix / output and errors                                                                                                                                                                                                                                                        |
| ----------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `moss-launcher.exe`                                                           | Installer Open Moss and desktop/Start-menu shortcuts; `shell/windows-packages/moss.iss.in`, under `rust-spike`                   | Already uses the Windows GUI subsystem. It was not itself the terminal-producing console binary.                                                                                                                                                                                          |
| `moss-app.exe`                                                                | `shell/launcher/src/main.rs` through `runtime::command`                                                                          | Previously a console binary, started without `CREATE_NO_WINDOW`. The desktop entrypoint now uses the Windows GUI subsystem as well as the shared spawn policy. This was a direct source of an unwanted console. The stable launcher still waits for and propagates its exit status.       |
| WebView2 runtime processes                                                    | Wry creates the home webview in `shell/connect/src/main.rs`                                                                      | Native GUI engine processes. Their creation is owned by WebView2, not a Rust `Command` site. No binary patch or browser setting is introduced.                                                                                                                                            |
| Another `moss-app.exe` (notifier)                                             | `shell/connect/src/notifier.rs`; enrollment, rather than an empty welcome screen, starts it                                      | Same console binary, previously spawned without the flag even though its standard streams are null. Those stream settings remain null.                                                                                                                                                    |
| `whoami`, `icacls`                                                            | First local-server folder ACL setup in `shell/connect/src/provision.rs`                                                          | Console helpers previously lacked the flag. Output remains captured or discarded exactly as before; failure still stops setup.                                                                                                                                                            |
| `moss-db.exe` status/up/credentials/stop and bundled `openssl.exe`            | `shell/launcher/src/{database,runtime}.rs`, setup in `shell/connect/src/provision.rs`                                            | Runtime commands previously lacked a common suppression rule. The long-lived database start already used `DETACHED_PROCESS`, a new group and a no-window bit. Database output still goes to `database.log`; captured status, credentials and OpenSSL errors keep their existing handling. |
| `initdb.exe`, `postgres.exe`, `pg_ctl.exe`                                    | `bundled-db/src/cluster.rs`; native Postgres children through `portability/src/windows_child.rs`                                 | Already use `CREATE_NO_WINDOW`, including the native suspended/job-owned PostgreSQL creation path. Those log handles, job ownership and stop logic are unchanged. Backend process creation inside PostgreSQL is upstream behavior; this task has no new native trace proving it.          |
| PowerShell, `manage-bde.exe`                                                  | Disk-encryption check in `bundled-db/src/at_rest.rs`                                                                             | Both pass through `output_within`, which piped output but did not suppress consoles. The flag now applies before spawn; capture, timeouts, kill and unknown-result handling remain.                                                                                                       |
| `whoami.exe`, `schtasks.exe`, a service `moss-launcher.exe`                   | Local-server login task registration, `shell/launcher/src/service{,/windows}.rs`                                                 | Identity/task commands lacked suppression. The service child already used detached/group/no-window flags. Captured task results and the existing refusal messages remain.                                                                                                                 |
| `moss-server.exe`, supervised `moss-runner.exe`                               | Service startup, `shell/launcher/src/service{,/chat_runner}.rs`; direct-start fallback in `shell/connect/src/reach.rs`           | Service server and runner already explicitly suppressed consoles; direct-start server used the detached/group combination. `server.log`, `runner.log`, restart supervision and child reaping remain.                                                                                      |
| `moss-db.exe` credential helper and one-shot `moss-server.exe install-module` | Fresh owner setup/offline module installation, `shell/app/src/module_admin.rs`                                                   | These console children lacked suppression. The same captured output and custody-error projection remain, including failure status checks. This is conditional on continuing past first-run sign-in and creating the owner.                                                                |
| `moss-update.exe`                                                             | Desktop update checks/install and launcher pending-update recovery, `shell/connect/src/updates.rs`, `shell/launcher/src/main.rs` | These console children lacked suppression. Status files, captured outcomes and recovery refusal still determine the displayed result. Pending-update recovery is absent on a clean first install.                                                                                         |
| `cmd /C start`, Explorer, native dialog PowerShell                            | Disk settings, file/recovery pickers and other explicit actions, `shell/connect/src/{disk,recovery_export,restore_picker}.rs`    | Disk settings now uses the shared rule. Existing picker PowerShell and port-opening PowerShell already use no-window flags. These are optional actions, not automatic welcome-screen children.                                                                                            |

No CLI model provider or tool gateway is started merely by an empty fresh welcome
screen. Configured-agent work after account setup is outside this first-launch
inventory; this report does not claim every later agent spawn is console-free.

## Fix

`moss_launcher::runtime::quiet_command` creates commands with
`CREATE_NO_WINDOW` on Windows and leaves their streams, arguments, environment and
exit-status handling to the existing callers. Every runtime command branch,
including shipped OpenSSL, uses it. The first-run helpers, notifier, desktop update
commands, pending-update recovery and module installer children use it too.
The desktop binary also uses the Windows GUI subsystem, so opening it directly or
starting its notifier mode cannot allocate a terminal. Explicitly supplied log or
pipe handles still receive output; helper stream handling stays with its callers.

The long-lived database, service and fallback-server starts keep their independent
process groups and explicit log/null handles, but no longer combine
`DETACHED_PROCESS` with `CREATE_NO_WINDOW`. Microsoft's
[process creation flag documentation](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags)
says the no-window flag is ignored with `DETACHED_PROCESS`. Detached processes
already lack a console; that combination alone is **not** evidence that they caused
F40's terminals. The unguarded app/helper starts above are the direct defect.
Windows children can outlive their parent without the detached bit; existing
supervisor ownership and stop controls remain in force.

After the home webview is built, Windows requests focus for the Moss window once.
It does not repeatedly request focus as background jobs finish. The desktop app map
now describes the intended no-terminal launch and existing setup error/log behavior.
This source change is not proof Windows granted foreground activation.

## Regression and checks

The new host launch-policy suite is included in the existing Windows package
contract discovery on Linux, macOS and Windows. Running it against an isolated copy
of the original source, `0d040d2671e6f7ca92289fd082fc37459968b2d6`, exited 1:
**six tests, 16 failing assertions/subtests**. Running it against the fixed source
exited 0: **six tests passed**. This is a real source-policy before/after control,
not a native visible-window reproduction.

A new Windows-only Rust integration test launches a probe through the real helper,
queries `GetConsoleWindow` inside the child and requires no console, stdout and
stderr delivery, and exit status 7. The native build workflow now runs this test.
It has not yet run on Windows in this task; on Linux its target contains zero tests.

Current local results:

- Windows package contracts: **54 passed**, including the six new policy tests.
- Existing package guard-removal controls: **24 passed**.
- Desktop and launcher Rust suites: **77 passed, 6 ignored**; native Windows-only
  targets are not included in the Linux pass count.
- Bundled database Rust suite: **61 passed**.
- App-map integrity and CI workflow contracts: **71 passed**.
- ESLint on the changed app-map declaration: passed.
- Server Rust suite: **121 passed, 3 ignored**.
- Phase 8 parity tests: **309 passed**.
- Rustfmt 1.95.0 with child-module traversal disabled: **14 of 15 changed Rust
  files pass**. `bundled-db/src/at_rest.rs` retains extensive pre-existing format
  differences, independently reproduced from the original source; its inserted
  Windows flag block follows rustfmt. This task does not reformat the whole file.
- Clippy 1.95.0, all targets in all four changed crates: exited 0 with warnings. A newly unused desktop update import was removed; the affected crate was checked again afterward. Warnings elsewhere are not represented as a warning-free result.

Build and test output, original-source control receipts and proof files live in
task scratch, outside the repository. Builds use the task-owned target directory,
the full Rust 1.95.0 toolchain, lowered priority and four compilation jobs. No live
development or production database is used.

## Review dispositions

The first fresh Claude review found no blocker or major issue. Four minor notes
remain below the task's must-fix threshold:

- Source-policy checks and the native probe do not prove every descendant's window
  behavior. The checks cover the listed first-run sites; later configured-agent
  launches remain outside the claim. No hidden-console inheritance assumption is
  used as evidence of a pass.
- The desktop GUI subsystem means direct terminal use of `moss-app notifier` may
  lose terminal diagnostics. Explicitly piped child output remains supported;
  interactive notifier CLI behavior is not claimed verified. Adding parent-console
  attachment is deferred until it can be checked on Windows without restoring
  unwanted windows in the normal launch.
- Rustfmt reflow remains within three touched Rust files. It keeps the changed
  files formatted; shared ledger/runbook formatting was restored to preserve
  other tasks' rows exactly.
- Windows may refuse a foreground-focus request. No further focus mechanism is
  added without the missing installed-window proof.

## Ledger and Not done

F67 adds one Windows item without closing it. Current F43 totals are **177 tracked:
132 closed, 4 not needed, 41 open**; the Windows area is **38 tracked: 27 closed,
11 open**. Row 7's separate **133 tracked: 105 closed, 4 not needed, 24 open** is
unchanged. Runbook row 5 stays Partly.

Not done:

- Native Windows probe execution and a release built from the fixed product commit.
- Fresh-VM install/first launch with protection enabled, zero visible terminals and
  Moss in front, documented by a cropped screenshot and process/window observations.
- A newly executed old-package control in this task with the same observations.
- Native UI/log/error checks and shutdown/survival behavior on that fixed package.
- Physical Windows hardware and unrelated post-setup agent launches.

The next proof must use the queued commit's actual release, a clean disposable
Windows guest, the standing boot/memory guard and clock resynchronization. Keep
protection enabled; only the already-approved agent-folder exclusion may be used
if a proof agent needs it. Shut down the guest promptly between phases. A queued
build, source inspection or inherited F40 screenshot cannot close this row.
