# Phase 8 F1 and F2: Windows module and job rows (JS-547)

## Status

| Item                                        | State                                                         |
| ------------------------------------------- | ------------------------------------------------------------- |
| F2, module rows on Windows                  | Code and host test done. No Windows VM run.                   |
| F1, job rows on Windows                     | Plain-row driver written and host-tested. Not run on Windows. |
| Windows parity run with module and job rows | Not done.                                                     |

Pass, fail and incomplete counts: none produced, because no Windows run happened in this task.

## What changed

- `phase8_parity_windows.py` packs `modules/*/moss.module.json`, so the Windows checklist builds all 40 module rows.
- `test_guest_windows.py` extracts the pack, builds the checklist and asserts it equals the host checklist. With the fix removed, the test fails. With it, 14 tests pass.
- `guest_windows_jobs.py` points `guest_jobs` at the Windows instance folder and database access, then runs the shared job rows. The Windows orchestrator does not call it yet, and it rejects the stand-in flags.

## MSVC question

This box cannot make an MSVC build without GitHub.

- Rust std for the MSVC target exists on the stable toolchain only.
- No Windows SDK or CRT libraries, no MSVC-compatible linker, no cargo-xwin or xwin, no Inno Setup, no wine, no zig.
- clang 18 and the llvm archivers exist, but lack MSVC libraries.

Options, each needing approval: xwin plus the Microsoft SDK download on this box, or VS Build Tools and Inno Setup in a throwaway Windows VM.
A GNU build of every Windows program finished in the scratch folder, which is deleted at the end (mingw, `load-dynamic` for `ort`, bundle built offline). Every Windows row still needs the MSVC rerun.

## Not done

- Booting the clean Windows overlay and running the pack. The CI-built installers in the part 18 folder are old source, so the plan was to install one for its layout and database, then overlay the GNU programs. Unproven.
- Model-fixture rows: need a guest TCP relay to the host stand-ins (guest loopback to the host) and a way to give the Windows server the proof environment.
- Mail stand-in rows (ports 1143 and 1025), update rows, and Google and Plaid rows (debug build).

## Product bugs found

None, since nothing ran on Windows.
