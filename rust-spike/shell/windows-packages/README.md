# Windows package (phase 7 part 15)

Unsigned, per-user installer for Moss on Windows. Real signing is part 17b.

- `build.py` validates a staged install, lays out the payload and compiles the installer with Inno Setup.
- `moss.iss.in` is the installer template (`PrivilegesRequired=lowest`, no all-users switch).
- `uninstall-cleanup.ps1` removes tasks, autostart entries and processes that point into the install folder.
- `build-openssl.py` and `sources.json` build the pinned OpenSSL, which ships with its licence and source note.
- `ci-build.ps1` builds programs, the PostgreSQL bundle, OpenSSL and the installers in disposable CI.
- `phase7-windows-package.ps1` creates a throwaway standard user and runs the gate twice.
- `phase7_windows_package.py` is the gate: install, buttons, server, uninstall, data kept.
- `test_windows_packages.py` and `negative-controls.py` are contract tests and guard-removal controls (all three OSes).

## Layout

- Programs go to `%LOCALAPPDATA%\Programs\Moss` (stable launcher, `current`, `versions\<v>`).
- Data stays in `%LOCALAPPDATA%\Moss`. Uninstall never touches it.
- The 60-character profile path budget is checked at build time and in the gate.

## Gate

The wrapper refuses to run outside a GitHub Windows runner. The gate fails if it is an
administrator. The administrator-requiring control installer must fail at the install step.

The button check uses the web engine's debugging port when it opens and falls back to Windows
UI Automation presses. The gate records which driver ran. UI Automation is an accessibility
invoke, not a physical mouse.
