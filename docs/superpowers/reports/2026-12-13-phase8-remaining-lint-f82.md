# F82: remaining scoped lint and test prerequisites

JS-640, 2026-12-13. Follow-up to [F79](2026-12-12-phase8-long-gates-f79.md),
from local main `a1602ad4f`. Source fixes are `ed2873fbf` and `0680d2e0d`.
**The full static/live-database row stays open.** F83 still owns the long suites
and final qualification on one selected commit.

## Findings and fixes

| Finding reproduced here                                                                              | Small fix                                                                                                                                                                                                                                                                                                             | Passing verification                                                                                                                                                                                                                                                                             |
| ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| On-device `manual_checked_ops`, strict Clippy exit 101                                               | Use `checked_div` with the existing zero-total branch intact; a zero total still avoids the multiplication, and nonzero totals retain integer rounding and overflow behavior.                                                                                                                                         | Strict all-target Clippy and 10 native tests.                                                                                                                                                                                                                                                    |
| Platform `too_many_arguments` on `schedule` and `ensure_schedule`, exit 101                          | Two method-scoped, explained lint allowances preserve the existing public scheduling API and SQL.                                                                                                                                                                                                                     | Workspace strict all-target Clippy; 16 native tests pass, 1 stays ignored.                                                                                                                                                                                                                       |
| Shell native-check's unused desktop identity declarations on Linux, exit 101                         | Include identity only on the same macOS/Windows targets as its consumers. Production desktop code is unchanged.                                                                                                                                                                                                       | Strict all-target Clippy and native test command; 0 tests.                                                                                                                                                                                                                                       |
| Standins `result_large_err` and `useless_format`, exit 101                                           | Keep the test-only HTTP response API with one explained function-scoped allowance; append the identical IMAP literal directly. The first corrected all-target run then exposed duplicate Plaid source compilation and unused declarations in its integration test. Import the existing public library module instead. | Final strict all-target Clippy and all 52 native tests pass. The intermediate Clippy exit 101 is retained in proof.                                                                                                                                                                              |
| Backtrack guest's needless borrow of `format!`, exit 101                                             | Pass the owned string directly to the existing error constructor.                                                                                                                                                                                                                                                     | Strict all-target Clippy and all 54 native tests.                                                                                                                                                                                                                                                |
| Module UI bare native markup test, exit 101: rendering requires SSR                                  | Declare `required-features = ["ssr"]` for the `markup` target and document the distinction.                                                                                                                                                                                                                           | Bare native command exits 0 with 0 tests; explicit SSR command executes the markup test, 1 pass. Both feature modes pass strict all-target Clippy.                                                                                                                                               |
| Backtrack host bare native command, exit 101: 1 package test passes and 6 fail without the component | Declare the package target's `package-tests` feature. When enabled, a build-script preflight requires an existing `BACKTRACK_COMPONENT_WASM` file before tests execute. The owning database gate already builds the component and now enables this feature.                                                           | Bare workspace command exits 0, 0 tests and 17 ignored installed tests. The real component builds; all 7 explicitly enabled package tests pass. Feature-enabled strict all-target Clippy passes. Absent and nonexistent component paths each fail once at setup, exit 101, before any test runs. |

These are internal lint/test-setup repairs, with no product behavior, public schedule
signature, app-map declaration, timing budget or database schema change. Ordinary native
success does **not** mean omitted feature tests or ignored database tests ran.

## Commands and receipts

`$F82_SCRATCH` means the task-assigned scratch directory. Every Cargo invocation used
an exported, task-owned `CARGO_TARGET_DIR` below it, full Rust 1.95.0 from
`RUSTUP_HOME="$HOME/.rustup"`, locked/offline dependencies, nice 10 and four build jobs.
The launcher checked at most two other exact `cargo` processes and at least 12 GiB
available before each compile, using the coordinator's exception. Guest component,
component encoder, host and other crate targets were separate; no other task's target
was reused. No tool or package was installed.

For each manifest below, these commands exit **0** (substitute `<manifest>`):

```sh
cargo +1.95.0 fmt --manifest-path <manifest> --all --check
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> \
  --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path <manifest> \
  --workspace -j 4 -- --test-threads=1
```

| Manifest                                   | Format / Clippy / native exits | Native passed / failed / ignored         |
| ------------------------------------------ | ------------------------------ | ---------------------------------------- |
| `rust-spike/on-device/Cargo.toml`          | 0 / 0 / 0                      | 10 / 0 / 0                               |
| `rust-spike/platform/Cargo.toml`           | 0 / 0 / 0                      | 16 / 0 / 1                               |
| `rust-spike/shell/native-check/Cargo.toml` | 0 / 0 / 0                      | 0 / 0 / 0                                |
| `rust-spike/standins/Cargo.toml`           | 0 / 0 / 0                      | 52 / 0 / 0                               |
| `modules/backtrack/src/Cargo.toml`         | 0 / 0 / 0                      | 54 / 0 / 0                               |
| `rust-spike/module-ui/Cargo.toml`          | 0 / 0 / 0                      | 0 / 0 / 0; markup requires SSR           |
| `modules/backtrack/host/Cargo.toml`        | 0 / 0 / 0                      | 0 / 0 / 17; package requires its feature |

Native counts sum the printed test binaries and doctests. The Backtrack host's
unchanged `moss-memory-host` dependency prints one dead-code warning for `input_digest`;
selected-workspace strict Clippy still exits 0. This is not a claim that every dependency
or every workspace in F79 is warning-free.

The additional feature commands also exit **0**:

```sh
# Reuse the task-owned Module UI target.
nice -n 10 cargo +1.95.0 clippy --locked --offline \
  --manifest-path rust-spike/module-ui/Cargo.toml --workspace --features ssr \
  --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline \
  --manifest-path rust-spike/module-ui/Cargo.toml --workspace --features ssr \
  -j 4 -- --test-threads=1

# Build Backtrack with separate task-owned guest and encoder targets.
# The local Cargo launcher adds nice 10 and -j 4 to both nested Cargo calls.
BACKTRACK_GUEST_TARGET_DIR="$F82_SCRATCH/target-backtrack-component" \
  modules/backtrack/tools/build-component.sh "$F82_SCRATCH/module.wasm"

# CARGO_TARGET_DIR now names the Backtrack host target.
BACKTRACK_COMPONENT_WASM="$F82_SCRATCH/module.wasm" \
  nice -n 10 cargo +1.95.0 test --locked --offline \
  --manifest-path modules/backtrack/host/Cargo.toml --features package-tests \
  --test package -j 4
BACKTRACK_COMPONENT_WASM="$F82_SCRATCH/module.wasm" \
  nice -n 10 cargo +1.95.0 clippy --locked --offline \
  --manifest-path modules/backtrack/host/Cargo.toml --workspace --all-targets \
  --all-features -j 4 -- -D warnings
```

The SSR test reports **1 passed**; the component-backed package target reports
**7 passed**, including its existing changed-SQL refusal control. The same enabled
package command with `BACKTRACK_COMPONENT_WASM` unset, then set to a nonexistent file,
returns **101** with one setup error explaining the component builder, environment
variable and guarded full gate. These controls do not execute six failing tests.

Other passing checks:

- `pnpm test:rust-phase8-rehearsal-unit`: **78 tests**, exit **0**.
- `bash -n modules/backtrack/tools/check.sh`: exit **0**.
- Scoped Prettier checks on the changed Markdown files and `git diff --check`: exit **0**.

Receipts are in the task's proof artifact: baseline and corrected command output,
test totals, prerequisite refusals and recovery. Checks ran incrementally in this
worktree, not as a rerun of F79's full inventory on one frozen final commit.

## Timing findings retained, not loosened

F79's full unit command failed the logging sanitizer's one-million-field budget at
**1,035.65 ms against 1,000 ms** (rounded to 1,036 ms in the brief). Its isolated file
passed all 18 tests. F79's foundation run failed four gateway external-pattern time
budgets; that file passed all 26 tests alone. Those are historical F79 results,
not fresh F82 passes. No threshold or timing test changed, and neither broad suite
was rerun here.

## Not proven / next

- F83 must run the remaining full static, native/workspace, package and live-database
  inventory on one selected final commit, explicitly including the feature targets.
- The complete Backtrack installed/database gate was not run; its feature wiring was
  checked by shell syntax, source inspection and the real package-only target.
- Seventeen Backtrack installed tests and one Platform test remain ignored in ordinary
  native commands. No ignored database test is presented as passing.
- No VM, browser, installed application, macOS or Windows runtime was exercised. The
  Linux Shell native-check contains no runtime tests.
- No production or live development database was used. No server, VM or browser was started.
