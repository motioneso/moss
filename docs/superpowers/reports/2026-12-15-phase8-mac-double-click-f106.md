# Phase 8 F106: double-clicking Moss.app did nothing (JS-674)

## Result

Fixed. Finder starts `Contents/MacOS/Moss` with no arguments, and the launcher refused with
"Choose a Moss program or service action", so a double-click did nothing and no Privacy & Security
entry appeared. With no action the launcher now opens the app, exactly as `moss-app` does. The
service actions are unchanged, and an unknown action is still refused.

## Other platforms

| Platform | What starts Moss                                                                                                    | Passes an action?               | Needs the fix?                                                   |
| -------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------- | ---------------------------------------------------------------- |
| Mac      | Finder runs `Contents/MacOS/Moss`                                                                                   | No                              | Yes (this fix)                                                   |
| Windows  | Start Menu shortcut and post-install run, both `moss-launcher.exe`                                                  | Yes, `moss-app` (`moss.iss.in`) | No, but a bare double-click on `moss-launcher.exe` now works too |
| Linux    | Desktop entry `Exec=moss` runs a script that starts the Python bootstrap, which starts the launcher with `moss-app` | Yes, `moss-app`                 | No                                                               |

## Proof

- Host test `launcher/tests/plain_start.rs` starts a copy of the launcher with no arguments inside
  a fake install. Before the fix it failed (`assertion failed: status.success()`); after, the three
  tests pass (no action, `moss-app`, a Finder `-psn_` serial argument, unknown action refused; review round 1 asked for the `-psn_` case, which older macOS passes on a first open).
- Mac (macOS 26.5.2, arm64): built the launcher before and after the fix, put each into a small
  throwaway `.app` (stand-in app program that writes a marker file) in a scratch folder, and
  started each with `open <copy>.app` and no `--args`, as Finder does.
  - Before: no marker, nothing started.
  - After: marker written, `moss-app` started with no arguments.
- Scratch copies and sources were deleted from the Mac afterwards. The installed `/Applications/Moss.app`
  was never replaced, started or read for data.

## Ledger row

| Row                             | Mac                           | Windows                                                                                    |
| ------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------ |
| A plain double-click opens Moss | pass (this run, stand-in app) | pass by shortcut parameter; bare double-click covered by the host test, not run on Windows |

## Not proven

- The real Moss app window opening from a plain double-click of a full package. The stand-in program
  proves the launcher starts the app program; the full app was not run, to keep Ben's data and
  Keychain out of it.
- Windows bare double-click on a real install.
- Gatekeeper and Privacy & Security behaviour for the released, unsigned package.
