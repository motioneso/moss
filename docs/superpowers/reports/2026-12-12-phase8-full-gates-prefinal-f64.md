# F64: full gates, pre-final run

JS-621, 2026-12-12. **Pre-final audit in progress; row 7 stays open.**

Starting revision: `0bbc4d45997c481136f1020d6015cb40a51acc84` (current main at task launch).
This is not the selected final build and authorizes no production move.
Commands run from `~/Jarv1s` in the task worktree. Database commands use the
`verify-gate` skill and `scripts/run-gate.sh`, with a separate disposable
pgvector server per invocation and `--no-sweep`. No production or live dev
database is used. No VM is needed.

## Execution setup

All build output and temporary files are under the task scratch directory.
`CARGO_TARGET_DIR` is exported before every Cargo or gate invocation.
Clippy and rustfmt use Rust 1.95.0 from the full `$HOME/.rustup` toolchain.
A task-local Cargo launcher renames itself before its load check, serializes
compiles, waits for zero other Cargo processes and at least 12 GiB available,
then calls `nice -n 10 cargo ... -j 4`. Guest targets stay separate from host
targets. No dependencies beyond the project declarations are installed.

## Rust formatting baseline

These are read-only checks, not formatting edits. Each command below uses
the exported target and full toolchain described above.

| Command                                                                                           | Exit | Result                 |
| ------------------------------------------------------------------------------------------------- | ---: | ---------------------- |
| `cargo +1.95.0 fmt --manifest-path rust-spike/Cargo.toml --all --check`                           |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/agents/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/app-update/Cargo.toml --all --check`                |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path rust-spike/chat-store/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/host-jobs/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/integrations/Cargo.toml --all --check`              |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/integrations/host/Cargo.toml --all --check`         |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/module-host/Cargo.toml --all --check`               |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/module-host/probes/plaid/Cargo.toml --all --check`  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/module-publisher/Cargo.toml --all --check`          |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/module-sdk/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/module-ui/Cargo.toml --all --check`                 |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path rust-spike/network/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/on-device/Cargo.toml --all --check`                 |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path rust-spike/platform/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/push/Cargo.toml --all --check`                      |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/shell/Cargo.toml --all --check`                     |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/shell/native-check/Cargo.toml --all --check`        |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path rust-spike/standins/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/ui/bindgen/Cargo.toml --all --check`                |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path rust-spike/ui/dioxus/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/ui/leptos/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/update-switch/Cargo.toml --all --check`             |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path rust-spike/zone/Cargo.toml --all --check`                      |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/backtrack/bindings/Cargo.toml --all --check`           |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/backtrack/host/Cargo.toml --all --check`               |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/backtrack/src/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/briefings/bindings/Cargo.toml --all --check`           |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/briefings/host/Cargo.toml --all --check`               |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/briefings/src/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/calendar/host/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/calendar/src/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/calendar/ui/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/commitments/bindings/Cargo.toml --all --check`         |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/commitments/host/Cargo.toml --all --check`             |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/commitments/src/Cargo.toml --all --check`              |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/connectors/host/Cargo.toml --all --check`              |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/connectors/src/Cargo.toml --all --check`               |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/connectors/ui/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/email/host/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/email/src/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/email/ui/Cargo.toml --all --check`                     |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/finance/bindings/Cargo.toml --all --check`             |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/finance/host/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/finance/src/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/goals/bindings/Cargo.toml --all --check`               |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/goals/host/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/goals/src/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/meals/bindings/Cargo.toml --all --check`               |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/meals/host/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/meals/src/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/meetings/bindings/Cargo.toml --all --check`            |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/meetings/host/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/meetings/src/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/memory/host/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/memory/src/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/news/bindings/Cargo.toml --all --check`                |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/news/host/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/news/reader/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/news/reader/tools/wasm-check/Cargo.toml --all --check` |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/news/src/Cargo.toml --all --check`                     |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/notes/src/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/notes/tools/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/people/src/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/people/tools/host-json/Cargo.toml --all --check`       |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/people/ui/Cargo.toml --all --check`                    |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/scratchpad/bindings/Cargo.toml --all --check`          |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/scratchpad/host/Cargo.toml --all --check`              |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/scratchpad/src/Cargo.toml --all --check`               |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/sports/bindings/Cargo.toml --all --check`              |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/sports/host/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/sports/src/Cargo.toml --all --check`                   |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/tasks/bindings/Cargo.toml --all --check`               |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/tasks/src/Cargo.toml --all --check`                    |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/tasks/tools/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/weather/bindings/Cargo.toml --all --check`             |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/weather/host/Cargo.toml --all --check`                 |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/weather/src/Cargo.toml --all --check`                  |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/web-research/bindings/Cargo.toml --all --check`        |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/web-research/host/Cargo.toml --all --check`            |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/web-research/src/Cargo.toml --all --check`             |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/wellness/bindings/Cargo.toml --all --check`            |    0 | Pass                   |
| `cargo +1.95.0 fmt --manifest-path modules/wellness/host/Cargo.toml --all --check`                |    1 | Formatting differences |
| `cargo +1.95.0 fmt --manifest-path modules/wellness/src/Cargo.toml --all --check`                 |    1 | Formatting differences |

## Pending execution and final rerun

Project static checks, workspace Clippy/tests, the full foundation gate and
its independently run stages, and ignored database tests are being collected.
The final report will record exact commands, exit codes, failures and unrun
gates; an unrun command will never be represented as a pass.
