# F64: full gates, pre-final run

JS-621, 2026-12-12. **Partial pre-final audit; row 7 stays open.**

Starting revision: `0bbc4d45997c481136f1020d6015cb40a51acc84` (main at task launch).
This is not the selected final build and authorizes no production move.
The brief permits a one-session partial handoff; the remaining commands below
are **Not done**, not passing evidence. No failure is classified as a load flake.

Commands run from `~/Jarv1s` in the task worktree. All database invocations use
the `verify-gate` skill and `scripts/run-gate.sh start --no-sweep`, each with its
own disposable pgvector server. No production or live dev database, VM, or
application dev server is used. Gate receipts identify the tested commit and
dirty-tree fingerprint; these are observations of those inputs, not reusable
qualification of the final commit or selected release.

## Execution setup

`F64_SCRATCH` names the scratch directory in the JS-621 brief. Before every Cargo or gate
invocation, `CARGO_TARGET_DIR=$F64_SCRATCH/target`, `TMPDIR=$F64_SCRATCH/tmp`
and `RUSTUP_HOME=$HOME/.rustup` are exported. Rust uses full toolchain 1.95.0.
Compiling Cargo commands in the tables are executed through a task-local
launcher as `nice -n 10 cargo <arguments> -j 4`; the launcher renames itself
before checking Cargo counts, serializes builds, and waits for zero Cargo
processes and at least 12 GiB available. Guest targets have separate subfolders.
`RUST_TEST_THREADS=1`, debug info and incremental compilation are disabled.
Only dependencies already declared by the project were installed, with
`pnpm install --frozen-lockfile` (exit 0). No new tool was installed.

For each database table row the exact launch command is
`scripts/run-gate.sh start --no-sweep --gate <script>`; its printed log is
then passed to `scripts/run-gate.sh wait --follow --log <printed-log>`.
Launch exit 0 only means started. The gate's terminal sentinel and wait exit
are recorded separately; gate exit 143 means deliberately stopped, not passed.

## Project static checks

The full foundation gate stopped at format checking, so every later static
component was also run independently rather than inferred from that failure.

| Command                        | Exit | Result                                  |
| ------------------------------ | ---: | --------------------------------------- |
| `pnpm lint`                    |    0 | Pass                                    |
| `pnpm format:check`            |    1 | Fail: 27 existing files need formatting |
| `pnpm check:file-size`         |    0 | Pass                                    |
| `pnpm check:design-tokens`     |    0 | Pass                                    |
| `pnpm check:ui-classes`        |    0 | Pass                                    |
| `pnpm check:migrated-sections` |    0 | Pass                                    |
| `pnpm check:ui-catalogue`      |    0 | Pass                                    |
| `pnpm check:no-ambient-dates`  |    0 | Pass                                    |
| `pnpm check:no-dev-password`   |    0 | Pass                                    |
| `pnpm check:package-deps`      |    0 | Pass                                    |
| `pnpm check:migration-numbers` |    0 | Pass                                    |
| `pnpm typecheck`               |    0 | Pass                                    |
| `pnpm build:app-map`           |    0 | Pass                                    |

The initial formatting failures include historical reports, the runbook/ledger
and two rehearsal scripts. This branch does not mass-format unrelated files;
the task limits changes in the ledger and runbook to one row each. The new F64
report is checked separately. Rust formatting below is also a read-only audit:
**20 of 84 workspace commands passed; 64 failed** at the starting revision.
The workspace-wide formatting sweep was not rerun after the fixes; only the
changed `secrets.rs` was checked again.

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

## Rust tests and Clippy

The table preserves failed attempts and reruns. No blanket `--ignored` run was
used: ignored attributes include database, installed-system, VM receipt and
subprocess-helper cases with different prerequisites.
`-15` is Python's return value for a child stopped by SIGTERM; it is an
interrupted attempt, not a compiler or test verdict.

| Command (Cargo compile prefix and job limit as above)                                                                    | Exit | Result                                                                                        |
| ------------------------------------------------------------------------------------------------------------------------ | ---: | --------------------------------------------------------------------------------------------- |
| `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/Cargo.toml --workspace --all-targets -- -D warnings` |  -15 | Launcher setup aborted before compilation: wrapper counted itself; fixed its process name     |
| `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/Cargo.toml --workspace -- --test-threads=1`            |  101 | Fail: migration fixture omitted two notification migrations                                   |
| `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/Cargo.toml --workspace --all-targets -- -D warnings` |  101 | Fail: portability secrets unnecessary_map_or lint                                             |
| `$CARGO_TARGET_DIR/debug/deps/migrations-35d008a5a1fa48d7 --nocapture --test-threads=1`                                  |    0 | Pass: 2 checksum regression tests; 0 disagreements                                            |
| `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/Cargo.toml --workspace -- --test-threads=1`            |    0 | Pass: 312 tests, 3 ignored; includes keyring/error regression tests                           |
| `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/shell/Cargo.toml --workspace -- --test-threads=1`      |    0 | Pass: 268 tests, 10 ignored                                                                   |
| `bash rust-spike/module-host/tools/host-suite.sh`                                                                        |  -15 | Stopped at session boundary; not complete                                                     |
| `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/Cargo.toml --workspace --all-targets -- -D warnings` |  101 | Fail: 4 existing usefulness-rules style lints (2 unnecessary_map_or, 2 manual_range_contains) |
| `pnpm test:unit`                                                                                                         |  -15 | Stopped after 1422 seconds at session boundary; not complete                                  |
| `rustfmt +1.95.0 --edition 2021 --check rust-spike/portability/src/secrets.rs`                                           |    0 | Pass: changed Rust file                                                                       |

## Disposable database gate runs

Every launch below exited 0. `Gate exit` is the final sentinel value; `Wait
exit` is the wrapper's verdict. A dash means unfinished and carries no verdict.
The command column names the exact `<script>` argument in the launch/wait
procedure above. Repeated invocations are separate runs.

| Script argument                        | Gate exit | Wait exit | Result                                                    | Receipt commit / fingerprint prefix |
| -------------------------------------- | --------: | --------: | --------------------------------------------------------- | ----------------------------------- |
| `verify:foundation`                    |         1 |         1 | Fail: foundation stops at existing format backlog         | `0bbc4d45997c` / `8aade81bee9b`     |
| `test:rust-module-host-database`       |         0 |         0 | Pass: 7 ignored database tests                            | `28f3f16dcc47` / `a7298eb2d8df`     |
| `test:integration`                     |       143 |         1 | Stopped at session boundary; not complete                 | `1b5538b843d6` / `9532a71ea715`     |
| `test:news-personalization-repository` |         0 |         0 | Pass: app map built; 26/26 tests                          | `1b5538b843d6` / `9532a71ea715`     |
| `test:news-personalization-repository` |         1 |         1 | Fail: missing generated app map; secondary plugin timeout | `28f3f16dcc47` / `387abfd46f6b`     |
| `test:integration`                     |       143 |         1 | Stopped deliberately after news setup error; no verdict   | `0bbc4d45997c` / `8aade81bee9b`     |
| `test:rust-host-jobs`                  |         0 |         0 | Pass: 61 ignored database tests                           | `28f3f16dcc47` / `a7298eb2d8df`     |
| `test:rust-module-host-database`       |         0 |         0 | Pass: 7 ignored database tests                            | `1b5538b843d6` / `9532a71ea715`     |
| `test:rust-tasks`                      |       143 |         1 | Stopped at session boundary; not complete                 | `1b5538b843d6` / `9532a71ea715`     |
| `test:uat-seed`                        |         0 |         0 | Pass: isolated seed gate                                  | `1b5538b843d6` / `9532a71ea715`     |

The focused news failure was a setup error, not a load flake. The earlier
integration launch was stopped after discovering that error; its log has no
app-map failure or completed test verdict. The launch order explains the stop: narrowing the foundation command bypassed its app-map build.
`run-gate.sh` migrates the throwaway database but does not create
`dist/app-map.json`. After `pnpm build:app-map` exited 0, the exact focused news
command passed all 26 tests. The prepared broad integration rerun is recorded
separately; the focused pass does not stand in for it.

## Fixes made

- Refreshed only the migration-manifest fixture using the existing generator's
  `migrationManifest()` logic. It now includes notifications migrations 0361
  and 0362: 416 entries instead of 414. The existing
  `rust_matches_every_repo_migration_checksum` test failed before the change;
  both migration regression tests passed after it, then the complete root
  workspace passed 312 tests. No applied migration was changed.
- Replaced Clippy's flagged `map_or(true, str::is_empty)` with the equivalent
  `is_none_or(str::is_empty)` in the portability keyring resolver. Formatted
  only that changed Rust file with 1.95.0. The root workspace's existing
  keyring/error tests passed after this change. No product behavior changed,
  so no app-map declaration changes are required.

## Remaining failures

Strict root Clippy still exits 101 after the portability fix: existing
`unnecessary_map_or` at `usefulness-rules/src/priority.rs:219` and
`usefulness-rules/src/proactive.rs:260`, plus `manual_range_contains` at
`usefulness-rules/src/rule.rs:30` and `:44`. These are style diagnostics, not
observed behavior defects; they remain unresolved in this partial audit,
alongside the existing project/Rust formatting backlog. A green strict
Clippy gate has not been demonstrated. Clippy stopped at the first failing
crate: these four diagnostics are a lower bound. It did not lint `backup`,
`bundled-db`, `keystore`, `parity`, `safety-core` or `tasks`. No load-flake
classification was used.

## Not done

This is not a full-suite or all-database pass. The remaining work includes:

- A green `verify:foundation` from start to finish; its format prerequisite
  failed. Independently passing stages do not change that verdict.
- All broad unit/integration or Rust runs without a successful terminal result
  above, and every unrun command in the final inventory below.
- Strict Clippy/tests for the separate workspaces beyond the commands actually
  listed above; all 84 were checked for formatting only.
- The root workspace's ignored session invalidation database test
  `import::tests::carried_sessions_end_and_no_lookup_finds_them`
  (`JS541_PG_URL`), which has no registered package-script wrapper. The
  `phase8_activation_uses_the_live_one_writer_check` test needs a real receipt
  and is outside this no-VM run. `child_lock_probe` is a subprocess helper
  exercised by its ordinary parent test, not an independent database gate.
- Unregistered database scripts `rust-spike/network/tools/gate.sh` and
  `rust-spike/platform/tools/gate.sh`; both must be launched through
  verify-gate with their script paths as the `--gate` argument, never against
  a shared database.
- Installed/OS trust/service/receipt prerequisites for ignored shell tests.
  No ignored attribute is silently treated as passed.
- CI, browser/e2e, Windows/macOS or selected-final-package qualification.

## Final-rerun command inventory and remaining coverage audit

Repeat the independent static commands in their table, all 84 exact rustfmt
commands above, and all Cargo test/Clippy commands above after fixes, using the
same load rules and full toolchain. For each of the 84 listed workspace
manifests (root included), final qualification also needs these exact
manifest-substitution commands (with the owning gate's target
where cross-compilation is required):

```sh
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path "$manifest" --workspace --all-targets -j 4 -- -D warnings
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path "$manifest" --workspace -j 4 -- --test-threads=1
```

Run these once, separately from the per-manifest commands, even where the
previous attempt stopped:

```sh
pnpm test:unit
bash rust-spike/module-host/tools/host-suite.sh
```

Use the module-host script's own target list; its documented `plaid_probe`
exclusion is not proof of that target. For wasm-only workspaces the owning
`tools/check.sh`/gate is needed in addition to native workspace checks; a
native-only test is not guest-build evidence. DB-sensitive ignored tests must
use their owning `tools/gate.sh` and attributes through verify-gate.

Build the app map before narrowed API gates. Run `verify:foundation` itself
through verify-gate, then repeat `test:integration`, `test:uat-seed` and
`test:news-personalization-repository` separately if diagnosis is still needed.
For each name in the following **123-name database/matrix candidate inventory**, use
the launch/wait procedure above. This inventory combines the repository's
scheduled module/host matrix with `test:rust-*` scripts directly marked as
using gate database URLs or the gate marker. It deliberately retains static
companions and aliases; it is not a claim that every entry needs a database,
nor that it substitutes for the unregistered ignored tests listed above.
Oracle `*-oracle-write` fixture writers are excluded: they are not checks.
Read the owning script's prerequisites before launching each command. Set
`JS177_PEOPLE_FUEL=200000000` for People, as in the scheduled CI matrix.
Build artifacts first for installed gates, supply `gateway_bin` where the
chat fixture requires it, and use task-owned Cargo homes for gates that
explicitly require them; none of those unrun prerequisites is proven here.

```text
test:rust-activity
test:rust-approvals
test:rust-backtrack
test:rust-backtrack-live
test:rust-briefings
test:rust-briefings-live
test:rust-briefings-today-proof
test:rust-browser-live
test:rust-calendar
test:rust-calendar-apply-security
test:rust-calendar-check
test:rust-calendar-review-live
test:rust-calendar-server
test:rust-chat-activity-live
test:rust-chat-archive-live
test:rust-chat-attachments-live
test:rust-chat-bridge
test:rust-chat-bridge-live
test:rust-chat-followups-live
test:rust-chat-host
test:rust-chat-saved
test:rust-chat-saved-live
test:rust-chat-store
test:rust-chat-summary-live
test:rust-chat-voice
test:rust-chat-voice-live
test:rust-click-live
test:rust-commitments
test:rust-commitments-live
test:rust-commitments-screen
test:rust-connectors
test:rust-connectors-live
test:rust-digest-live
test:rust-digest-live-release
test:rust-email
test:rust-email-greenmail-live
test:rust-email-live
test:rust-export
test:rust-finance
test:rust-finance-live
test:rust-finance-plaid-live
test:rust-finance-ui
test:rust-finance-ui-unit
test:rust-goals
test:rust-goals-live
test:rust-heartbeat-server
test:rust-heartbeat-settings
test:rust-host-jobs
test:rust-install-endpoints
test:rust-integrations
test:rust-integrations-live
test:rust-job-retention-live
test:rust-meals
test:rust-meals-live
test:rust-meetings
test:rust-meetings-companion
test:rust-meetings-companion-server
test:rust-meetings-live
test:rust-meetings-oracle
test:rust-memory
test:rust-memory-index
test:rust-memory-live
test:rust-memory-oracle
test:rust-memory-recording
test:rust-module-ai
test:rust-module-assembly
test:rust-module-bootstrap
test:rust-module-host
test:rust-module-host-database
test:rust-news
test:rust-news-live
test:rust-news-reader
test:rust-notes
test:rust-notes-ingest
test:rust-notes-server
test:rust-notifications-server
test:rust-people-large
test:rust-people-server
test:rust-phase6-catalog-and-review
test:rust-phase6-catalog-screens
test:rust-phase6-exit-journey
test:rust-phase6-install-requests
test:rust-phase6-install-screens
test:rust-phase6-lifecycle-api
test:rust-phase6-lifecycle-screens
test:rust-phase6-local-isolation
test:rust-phase6-local-trust
test:rust-phase6-module-policy
test:rust-phase6-registry-api
test:rust-phase6-revocation-runtime
test:rust-phase6-trust-screens
test:rust-phase6-update-api
test:rust-phase7-update-feed
test:rust-phase8-export-notes
test:rust-phase8-export-screen
test:rust-phase8-worker-swap
test:rust-plaid-live
test:rust-proactive-feedback
test:rust-proactive-server
test:rust-proactive-settings
test:rust-proactive-settings-server
test:rust-public-web
test:rust-recording-oracle
test:rust-scratchpad
test:rust-scratchpad-live
test:rust-sports
test:rust-sports-live
test:rust-standins
test:rust-suite-live
test:rust-tasks
test:rust-tasks-jobs
test:rust-tasks-privacy
test:rust-tasks-server
test:rust-tasks-ui
test:rust-today-hero-live
test:rust-weather
test:rust-weather-live
test:rust-weather-preferences
test:rust-web-research
test:rust-web-research-live
test:rust-wellness
test:rust-wellness-live
test:rust-wellness-ui
```

The matrix's full variants must also be repeated, not just its package-script
names. Connectors requires `CONNECTORS_SUITE` set in turn to `package`,
`registry`, `mail_probe`, `db`, `google_sync`, `google`, `imap`, `refresh`,
`outlook`, `writes`, `sync_speed`, with `CONNECTORS_CONTROLS=all`. Memory requires `MEMORY_SUITE` set in turn to its
five suites `db`, `dashboard`, `recording`, `reembed`, `account`, controls
`MEMORY_CONTROLS=all`, plus its separate index/oracle gates. News includes `NEWS_SUITE=installed` and
its reader gate. The remaining scheduled matrix rows are listed explicitly
below to preserve the scheduled variant selection explicitly.

| Module       | Suite                     | Script(s), each a separate launch                                         | Controls |
| ------------ | ------------------------- | ------------------------------------------------------------------------- | -------- |
| backtrack    | full                      | `test:rust-backtrack`                                                     | default  |
| briefings    | full                      | `test:rust-briefings`                                                     | default  |
| calendar     | package                   | `test:rust-calendar`                                                      | default  |
| calendar     | server                    | `test:rust-calendar-server`                                               | default  |
| commitments  | full                      | `test:rust-commitments`                                                   | default  |
| commitments  | server                    | `test:rust-commitments-live`                                              | default  |
| connectors   | package                   | `test:rust-connectors`                                                    | all      |
| connectors   | registry                  | `test:rust-connectors`                                                    | all      |
| connectors   | mail_probe                | `test:rust-connectors`                                                    | all      |
| connectors   | db                        | `test:rust-connectors`                                                    | all      |
| connectors   | google_sync               | `test:rust-connectors`                                                    | all      |
| connectors   | google                    | `test:rust-connectors`                                                    | all      |
| connectors   | imap                      | `test:rust-connectors`                                                    | all      |
| connectors   | refresh                   | `test:rust-connectors`                                                    | all      |
| connectors   | outlook                   | `test:rust-connectors`                                                    | all      |
| connectors   | writes                    | `test:rust-connectors`                                                    | all      |
| connectors   | sync_speed                | `test:rust-connectors`                                                    | all      |
| email        | full                      | `test:rust-email`                                                         | default  |
| finance      | full                      | `test:rust-finance test:rust-finance-ui-unit`                             | default  |
| finance      | server                    | `test:rust-finance-live`                                                  | default  |
| goals        | full                      | `test:rust-goals`                                                         | default  |
| goals        | server                    | `test:rust-goals-live`                                                    | default  |
| meals        | full                      | `test:rust-meals`                                                         | default  |
| meals        | server                    | `test:rust-meals-live`                                                    | default  |
| meetings     | full                      | `test:rust-meetings test:rust-meetings-oracle test:rust-recording-oracle` | default  |
| memory       | db                        | `test:rust-memory`                                                        | all      |
| memory       | dashboard                 | `test:rust-memory`                                                        | all      |
| memory       | recording                 | `test:rust-memory`                                                        | all      |
| memory       | reembed                   | `test:rust-memory`                                                        | all      |
| memory       | account                   | `test:rust-memory`                                                        | all      |
| memory       | index                     | `test:rust-memory-index`                                                  | default  |
| memory       | oracle                    | `test:rust-memory-oracle`                                                 | default  |
| news         | installed                 | `test:rust-news`                                                          | default  |
| news         | reader                    | `test:rust-news-reader`                                                   | default  |
| notes        | package                   | `test:rust-notes`                                                         | default  |
| notes        | server                    | `test:rust-notes-server`                                                  | default  |
| notes        | ingest                    | `test:rust-notes-ingest`                                                  | default  |
| people       | full                      | `test:rust-people-large`                                                  | default  |
| scratchpad   | full                      | `test:rust-scratchpad`                                                    | default  |
| sports       | full                      | `test:rust-sports`                                                        | default  |
| tasks        | full                      | `test:rust-tasks`                                                         | default  |
| weather      | full                      | `test:rust-weather`                                                       | default  |
| web-research | full                      | `test:rust-web-research`                                                  | default  |
| web-research | server                    | `test:rust-web-research-live`                                             | default  |
| wellness     | full                      | `test:rust-wellness`                                                      | default  |
| wellness     | server                    | `test:rust-wellness-live`                                                 | default  |
| host         | phase7-update-feed        | `test:rust-phase7-update-feed`                                            | default  |
| host         | module-bootstrap          | `test:rust-module-bootstrap`                                              | default  |
| host         | phase6-lifecycle-api      | `test:rust-phase6-lifecycle-api`                                          | default  |
| host         | phase6-registry-api       | `test:rust-phase6-registry-api`                                           | default  |
| host         | phase6-install-requests   | `test:rust-phase6-install-requests`                                       | default  |
| host         | phase6-module-policy      | `test:rust-phase6-module-policy`                                          | default  |
| host         | phase6-catalog-screens    | `test:rust-phase6-catalog-screens`                                        | default  |
| host         | phase6-install-screens    | `test:rust-phase6-install-screens`                                        | default  |
| host         | phase6-lifecycle-screens  | `test:rust-phase6-lifecycle-screens`                                      | default  |
| host         | phase6-trust-screens      | `test:rust-phase6-trust-screens`                                          | default  |
| host         | phase6-exit-journey       | `test:rust-phase6-exit-journey`                                           | default  |
| host         | install-endpoints         | `test:rust-install-endpoints`                                             | default  |
| host         | module-assembly           | `test:rust-module-assembly`                                               | default  |
| host         | public-web                | `test:rust-public-web`                                                    | default  |
| host         | tasks-server              | `test:rust-tasks-server`                                                  | default  |
| host         | people-server             | `test:rust-people-server`                                                 | default  |
| host         | proactive-server          | `test:rust-proactive-server`                                              | default  |
| host         | proactive-feedback        | `test:rust-proactive-feedback`                                            | default  |
| host         | proactive-settings        | `test:rust-proactive-settings`                                            | default  |
| host         | proactive-settings-server | `test:rust-proactive-settings-server`                                     | default  |
| host         | weather-preferences       | `test:rust-weather-preferences`                                           | default  |
| host         | module-ai                 | `test:rust-module-ai`                                                     | default  |
| host         | integrations              | `test:rust-integrations`                                                  | default  |
| host         | standins                  | `test:rust-standins`                                                      | default  |
| host         | calendar-check            | `test:rust-calendar-check`                                                | default  |
| live         | scratchpad                | `test:rust-scratchpad-live`                                               | default  |

## Other Rust scripts: final disposition

The 123 names above are not the entire Rust script inventory. The following
39 scripts were also **not run in F64**. Together with the three explicitly
excluded fixture writers below, these account for all **165** `test:rust-*`
entries in this revision's `package.json`. Non-VM cutover tests, including
the F38 source's rehearsal check, must not be skipped during the final rerun.

“Repeat” names a required check on the selected final build; platform/package
runners belong to their owning qualification lane with its documented inputs.
This no-VM partial audit does not satisfy those lanes. Launch DB-touching
registered scripts through verify-gate; keep offline-bundle guard mutation
exclusive of other Cargo builds. Read each runner's artifact/receipt arguments
before launch rather than inventing a database or installed fixture.

| Script                                   | Final disposition                  | Prerequisites / reason                                                                                                                                 |
| ---------------------------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test:rust-phase8-address-takeover`      | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-update-rollback`       | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-linux-packages`        | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-app-screens`           | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-mac-package`           | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-windows-package`       | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-update-switch`         | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-os-trust`              | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-pg-bundle`             | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-instance-service`      | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-key-custody`           | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-docker-import`         | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-import-screen`         | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-docker-export`         | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase8-inventory`             | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase8-pending-jobs`          | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase8-pending-jobs-controls` | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase8-rollback`              | Excluded from this static/DB rerun | Historical rollback-only workflow; [F50 owner ruling](2026-12-12-phase8-no-rollback-f50.md). Fresh-attempt fencing/refusal remains required separately |
| `test:rust-phase8-rollback-after-writes` | Excluded from this static/DB rerun | Historical rollback-only workflow; [F50 owner ruling](2026-12-12-phase8-no-rollback-f50.md). Fresh-attempt fencing/refusal remains required separately |
| `test:rust-phase8-rollback-reconcile`    | Excluded from this static/DB rerun | Historical rollback-only workflow; [F50 owner ruling](2026-12-12-phase8-no-rollback-f50.md). Fresh-attempt fencing/refusal remains required separately |
| `test:rust-phase8-parity`                | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase8-fixtures`              | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase8-rehearsal-copy-unit`   | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase8-rehearsal-unit`        | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase8-first-start-ui`        | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase8-job-dispositions`      | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase8-job-schedules`         | Repeat on final build              | Host cutover/static test; no VM. Use the registered package command                                                                                    |
| `test:rust-phase7-backup`                | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-backup-screens`        | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-phase7-restore`               | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-app-runtime-routing`          | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-linux-runtime`                | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-linux-creation`               | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-linux-desktop`                | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-native-bundle`                | Repeat in owning final-build lane  | Owning runner supplies the selected platform/package, disposable system or source/receipt inputs; not qualified by F64                                 |
| `test:rust-wellness-fixtures`            | Repeat on final build              | Integration fixture check; generated app map and verify-gate throwaway Postgres                                                                        |
| `test:rust-phase6-offline-bundle`        | Repeat on final build              | Task-owned Cargo target and full rustup; mutates refusal guards, so run alone                                                                          |
| `test:rust-phase6-registry-artifacts`    | Repeat on final build              | Publisher artifact/check runner; full toolchain and task-owned target                                                                                  |
| `test:rust-module-publisher`             | Repeat on final build              | Publisher artifact/check runner; full toolchain and task-owned target                                                                                  |

| Excluded script                    | Reason                              |
| ---------------------------------- | ----------------------------------- |
| `test:rust-meetings-oracle-write`  | Writes oracle fixtures; not a check |
| `test:rust-memory-oracle-write`    | Writes oracle fixtures; not a check |
| `test:rust-recording-oracle-write` | Writes oracle fixtures; not a check |

## Additional ignored-test database gates: not run

The package-script and CI inventories above are **not an exhaustive mapping
of ignored test attributes to runners**. The saved attribute inventory has
529 ignored tests; that coverage audit remains unfinished. These four
additional database gates were identified during review and must be repeated
on the final build. Merely repeating the 165 Rust package scripts cannot
qualify every ignored database test.

Each command below uses the same exported scratch target/full toolchain and
load rules as the other runs, followed by
`scripts/run-gate.sh wait --follow --log <printed-log>`. File-path gates use
the owning README's documented verify-gate entry point. None has a passing
F64 receipt.

| Exact launch command                                                                                 | Prerequisites / coverage                                                                                                                                                                                        | F64 result |
| ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| `scripts/run-gate.sh start --no-sweep --gate test:module-enqueue-options`                            | Registered enqueue-options database fixture; full toolchain and own throwaway database                                                                                                                          | Not run    |
| `scripts/run-gate.sh start --no-sweep --gate rust-spike/module-host/tools/account-contracts-gate.sh` | Real-component account contracts, account isolation and DST checks; full toolchain and own throwaway database                                                                                                   | Not run    |
| `scripts/run-gate.sh start --no-sweep --gate rust-spike/module-host/tools/transaction-gate.sh`       | Transactional guest commit/rollback fixtures; full toolchain and own throwaway database                                                                                                                         | Not run    |
| `scripts/run-gate.sh start --no-sweep --gate rust-spike/module-host/tools/people-gate.sh`            | Build the People component and set `JS50_PEOPLE_COMPONENT`; **unset `JS50_PEOPLE_SUITE`** to run every suite. `test:rust-people-large` selects only `people_guest_database` and does not replace this full gate | Not run    |

The already-listed network/platform gate paths and root session-invalidation
test also remain unrun. Complete the attribute-to-runner mapping before
calling any final run “all ignored database gates.”

## Other static and non-Rust scope

`pnpm check:external-modules` is a registered type check outside
`verify:static` and CI. It was **not run** in F64 and must be repeated on the
final build; the 13-component static table does not cover it.

The plain foundation/integration command does not exercise opt-in
`MOSS_FINANCE_LIVE=1` or negative-control variants, `test:memory:local`, or
`test:spike*`. Those non-Rust variants are outside this brief's named full-gate
command scope; no pass for them is implied.

Final-build evidence must record its actual revision/fingerprint, exact
commands, terminal exit codes and any solo load-flake reruns anew. F64 closes
no ledger item and changes no row-7 totals.
