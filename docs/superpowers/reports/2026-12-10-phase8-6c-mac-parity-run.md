# Phase 8 part 6c: Mac parity run (JS-538), interim report

Status: run not complete. The result file is pending one step that needs a desktop session.

## Machine

macOS 26.5.2 (build 25F84), arm64, 8 GB, Xcode present. Run directly in the owner's account, no VM.

## What ran

1. Built the unsigned Mac package on the Mac from the branch, same steps as the CI job, with these deviations:
   - The module bundle (20 first-party packages) was built on a Linux machine and copied over, because the
     Mac ran out of disk during module packaging. The packages are wasm components built with
     path remapping and are platform independent; the bundle is the same unsigned-preview kind.
   - The first Mac database build was reused rather than rebuilt.
   - Bison and flex came from Homebrew (the system bison is 2.3).
2. Started the runner (`guest_mac.py all`).

## Finding 1 (fixed): initdb refused to load libpq on macOS 26.5

The runner's setup step died: `initdb` aborted at launch with
"code signature ... not valid for use in process: mapping process and mapped file (non-platform) have
different Team IDs". Only `postgres` carried the disable-library-validation entitlement, so every
other Postgres program in the bundle was subject to library validation.

Confirmed by re-signing a copy of `initdb` with the entitlement: it then started. Fix: every program in
the bundled Postgres `bin` folder gets the entitlement (`build.py`, README, tests updated). The existing
package was re-signed with the fixed signing code and re-checked with `codesign --verify --strict --deep`;
`initdb` then ran. Mac CI for the package contract tests and negative controls pass locally.

## Finding 2 (open): key store is locked over ssh

After the fix, setup got to moving keys into the login Keychain and stopped with "key store is locked".
The ssh session has no desktop login session on the Mac (`launchctl managername` says Background), so the
login Keychain cannot be used. This is a limit of how the run was started, not a product result. The run
needs a Terminal window on the desktop. A one-line command for that is prepared.

## Counts

None yet. `results.json` does not exist. Expected verdict is `incomplete` with `fail` 0; nothing here
supports or refutes that.

## Not done

- The parity rows themselves.
- Cleanup on the Mac (remove the Moss app and its data, build output). Rust in the owner's home stays until asked.
