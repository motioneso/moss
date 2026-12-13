# Phase 8 part 6c: Mac parity run (JS-538)

## Result

Verdict `incomplete`: 41 pass, 0 fail, 83 incomplete (124 rows). No row failed. The run went to
the end on the sixth attempt, after three real Mac package bugs were found and fixed.

Machine: macOS 26.5.2 (build 25F84), arm64, 8 GB. Run directly in the owner's account, no VM,
with the unsigned (ad-hoc signed) package built from this branch.

## Package bugs found and fixed

| #   | Symptom                                                                                   | Cause                                                                                                                                       | Fix                                                                                                                            |
| --- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Setup died: `initdb` aborted with "different Team IDs"                                    | Only `postgres` had the disable-library-validation entitlement                                                                              | Every program in the bundled Postgres `bin` folder gets it                                                                     |
| 2   | `moss-launcher service-start` exited 1 ("could not use its background service")           | The service looks for `programs/moss-launcher`; the Mac bundle only had the launcher at `Contents/MacOS/Moss` and inside the version folder | Package copies the launcher to `programs/moss-launcher`, as the Linux package does                                             |
| 3   | Server killed every ~11 s with "Code Signature Invalid" while installing the first module | wasmtime writes machine code at run time; `moss-server` had no JIT permission                                                               | `moss-server` signed with allow-jit and allow-unsigned-executable-memory (allow-jit alone still crashed; confirmed on the Mac) |

Each fix has a host test in `test_macos_packages.py` that fails without it (checked by removing each fix).
The 8 package tests pass. A host test cannot prove a macOS signature, so only the Mac run proves the
entitlements work.

## Non-pass rows (83 incomplete)

None is a failure. Each row says why it did not run.

| Rows      | Reason                                                                           |
| --------- | -------------------------------------------------------------------------------- |
| 1 access  | Sharing needs the OS permission prompt, not driven on a headless guest           |
| 1 backup  | Not run                                                                          |
| 1 chat    | No model fixture, so no real chat turn was sent                                  |
| 20 jobs   | Need the model fixture planned for phase 8 part 7                                |
| 4 jobs    | Need the test peer planned for phase 8 part 7                                    |
| 5 jobs    | Need an outside service; no fixture exists                                       |
| 7 jobs    | No Rust counterpart yet (build parts 6u04, 6u12, 6u23, 6u27, 6u29, 6u33, 6u34)   |
| 40 jobs   | No job row written yet for the kind                                              |
| 3 modules | No safe write found (needs a linked account, a notes folder or a payment source) |
| 1 today   | Needs a browser tool (`playwright`) that is not installed on the Mac             |

None is a Mac difference except the Today row, which needs the browser tool installed on the Mac.

## Known limits of unsigned test builds

- The login key store remembers an ad-hoc signed program by its exact build. Each rebuild shows the
  "Always Allow" popup again.
- A key store unlock in one ssh login does not carry to another. The run has to start from the same
  window that unlocked, and the first use needs the popup answered on the Mac screen.

## Deviations from the plan

- The module bundle (20 first-party packages) was built on a Linux machine and copied over, because
  the Mac ran short of disk during module packaging. The packages are wasm components built with path
  remapping, so they do not depend on the platform that built them.
- The first Mac database build was reused rather than rebuilt.
- The Linux bundle build used the shared Linux Rust setup in a scratch folder (read only). Nothing was
  changed in the Linux home Rust install (an add-target attempt did nothing).

## Mac cleanup

Installed on the Mac for this task (left in place unless asked): Rust 1.95.0 with the wasm targets in
`~/.rustup` and `~/.cargo`, and Homebrew bison and flex.

Removed: the Moss app, its data folder, its background service and launch agent, the one key store
entry it created, and everything in the work folder except small scripts and logs.

Not changed: Trail Marker, system settings, firewall, login items, shell profile files.
