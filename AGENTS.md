# AGENTS.md — Jarv1s

Project-scoped guidance for Codex (and other non-Claude agents) working in **this repo only**.
Full project rules, invariants, commands, and GitHub-tracking conventions live in
**`CLAUDE.md`** — read it for anything about the codebase itself (architecture, migrations,
RLS, testing, scope guardrails). This file adds agent-coordination capabilities.

## Skill map

Capabilities available while working in this repo. When a request matches a row, read the
linked doc **in full** and follow it.

| When you need to…                                                                                           | Skill                                                                    |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Message or read **another Herdr pane / agent** in this workspace (e.g. the Coordinator or a Claude session) | [`docs/agents/herdr-pane-message.md`](docs/agents/herdr-pane-message.md) |

## Documentation Standards

- Always use `~/Jarv1s` instead of absolute paths (like `/home/<user>/Jarv1s`) in all documentation, specs, and handoff files to prevent exposing local usernames and system architecture.
- Every product change must keep Moss's app map truthful in the same PR. Add, change, or remove the
  matching core declarations in `packages/shared/src/app-map-core.ts` or the owning module
  manifest's `navigation`, `settings`, and `features` metadata, including errors and remediations.

## Finishing Work

- **Leave your worktree clean when you finish.** Commit and push anything worth keeping (docs,
  plans, handoffs), delete everything else you created (scratch scripts, logs, screenshots, test
  output), and stop any server or browser you started. An hourly sweeper removes worktrees whose
  work is merged and whose tree is clean; one stray untracked file keeps the whole worktree alive.
  This applies however you were launched: Claude, Codex, Muse, OpenCode, a pane or a headless run.

## Rust Gate Notes

- Meetings stand-in host tests can accept calls the real host refuses. Check new host calls with
  the database gate.
- Calendar server test fixtures anchor dates to the account zone (`America/Los_Angeles` by
  default), never UTC's today. A UTC anchor fails in Los Angeles evening hours.
- The Sports installed gate reads live ESPN data, so a red run can depend on that night's game
  volume. Rerun near the failing hour before blaming the code.
- `pnpm test:rust-connectors-live` and `pnpm test:rust-calendar-server` need `RUSTUP_HOME` set
  explicitly (`export RUSTUP_HOME=$HOME/.rustup`), or the gate refuses after the whole build.
- Live chat fixture runners need `gateway_bin` pointing at the built `moss-tool-gateway` binary.
- A script that copies the tree for a protection check must also copy `modules/` and use its own
  `CARGO_TARGET_DIR`.
- Guest module cargo tests build under their own `CARGO_TARGET_DIR` subfolder. Sharing the host's
  target folder makes rustc see two `moss_module_sdk` crates.
- Use a separate host `CARGO_TARGET_DIR` for each source snapshot. A shared one mixes crate
  builds and fails with type errors. Weather also needs `WEATHER_GUEST_TARGET_DIR=$CARGO_TARGET_DIR/guest`.
- Calendar deadline fault fixtures set `deadline_ceiling` as well as `deadline`. A manifest call
  budget overrides the fixture default.
- The module publisher CLI is `cargo run --bin moss --manifest-path
rust-spike/module-publisher/Cargo.toml`. Its artifact gate is `pnpm test:rust-phase6-registry-artifacts`.
- `pnpm test:rust-phase6-offline-bundle` removes and restores refusal guards, and refuses to start
  without explicit `RUSTUP_HOME` and an isolated `CARGO_TARGET_DIR`. Never run it beside another
  cargo build.
- CI compares first-party package digests across Linux, macOS and Windows. A package build change
  must stay byte-identical on all three.
- WebKit exposes the native unsent-chat warning as an AT-SPI comment with an empty name. An exact
  accessibility probe must read its Text interface.
- Build the app map before broad integration tests in a fresh worktree. News repository fixtures
  need `dist/app-map.json`.
- Module UI markup tests need `--features ssr`. Backtrack host package tests need
  `--features package-tests` and `BACKTRACK_COMPONENT_WASM` pointing at a built component.
- Format Rust with `cargo +1.95.0 fmt` (rustfmt 1.95.0), not the default toolchain's rustfmt.
- A fresh worktree needs `pnpm install --frozen-lockfile --offline` before a disposable gate
  migrates; without it `tsx` is missing.
- Backup screens need `PLAYWRIGHT_BROWSERS_PATH` preserved and an inherited `INVOCATION_ID`
  cleared; pending-job runners also need a scratch `PLATFORM_CARGO_TARGET_DIR`.
- Windows mutation controls deliberately fail child tests. Judge them by whether the driver
  finishes every mutant build and check, not by each failed assertion.
- The named saved-chat gate runs an ignored job helper without `CHAT_SAVED_OWNER`; browser-live
  also needs a provisioned `MOSS_BROWSER_DIR`.
- Disposable Linux restore fixtures need a fresh private keyring or a distinct destination name;
  an existing master key for that name refuses restore before staging.
- Connectors host native tests include a long sync_speed fuel search; `--nocapture` shows SPEED
  progress, and the assertion checks fuel, not elapsed time.
- Native Windows proof uses rust-phase7-windows-package.yml with `fixture_debug=true`; its
  debug-windows-fixtures artifact has paired-build.json for checking source and installer hashes.
- Notes component builds need the `wasm32-wasip2` target; without it, tell missing-artifact test
  failures apart from source defects.
- Gates need `TASKS_COMPONENT` for tasks-privacy and `NOTIFICATIONS_OUT` for notifications-server;
  isolate usefulness-rules targets and clean debug and release artifacts separately.
- GreenMail server fixtures accept `GREENMAIL_IMAP_PORT` and `GREENMAIL_SMTP_PORT`, but the connectors
  host greenmail reply helper hardcodes ports 3143 and 3025.
- Chat module-worker live gates need a native dist with `MOSS_COMPILED_BUNDLE`; the chat-bridge
  runner-home unit test also assumes its checkout is under HOME.
- Run host native suites serially per `CARGO_TARGET_DIR`, including doctests; use separate task-owned
  targets for overlapping host builds even on the same source snapshot.
- People native UI tests need an executor and SSR; lifecycle fixtures must join startup refresh; WIT
  imports must match declared capabilities; run gates that share module.wasm in sequence.
- Gate PostgreSQL readiness must probe TCP; a socket probe can accept the image's temporary init server before provisioning finishes. Docker export needs `PHASE7_DOCKER_SCRATCH` outside every other container's mounts (for example `/var/tmp`), or its one-writer fence refuses.
- Windows native restore opens the restored instance in a second moss-app window beside the launcher window; UI Automation helpers must select the newest visible moss-app window.
- Real signing keys are made only by Ben with `moss-signing-keys` (rust-spike/app-update); agents run it only against a throwaway folder and a fake `gh`.
- On protected Windows guests, wait about 3 seconds after instance-fixture.exe or service-stop closes PostgreSQL before service-start; Defender scanning fresh database files can cause a transient os error 32.
- Finance import previews return the ledger revision as `view.revision`.
- Browser proof on this box runs `herdr-browser` with
  `AGENT_BROWSER_ARGS='--no-sandbox,--force-prefers-reduced-motion'`.
- Catalog metadata checks read through the signed-in `DataContext`.
- Bundle bootstrap cipher keys must match the host keyring.
- Signed registry fixture files need an `NNN_` numeric prefix.
- On a memory-limited box run cargo with `-j 1` and `--test-threads=1`. An earlyoom SIGTERM
  shows up as cargo exit 101, not as a kill message.
- Each real-server fixture needs a fresh gate database. Backtrack installed tests share one, so
  each test world resets its module jobs and schedules first.
- The phase6-install-requests gate needs a task-owned `CARGO_HOME`, `RUSTUP_HOME` and
  `CARGO_TARGET_DIR`. Copy the registry cache into that `CARGO_HOME` for offline runs.
- Format only the files you changed. A tree-wide format rewrites other lanes' files.
- Browser proof of an opened module enters `iframe.module-screen`, then `iframe#frame`. The
  outer frame is the host bridge.
- A new Rust screen also goes in the expected Rust route list in
  `tests/unit/app-map-integrity.test.ts` ("builds a separate Rust map"). Run that file before
  marking ready.
- `pnpm test:rust-phase6-exit-journey` needs `EXIT_LAN_HOST` when the first non-loopback IPv4 is
  not the LAN or tailnet interface. Owner setup stays on localhost.
- A new CI workflow needs the exact concurrency group that `tests/unit/ci-phase-deadlines.test.ts`
  checks: `${{ github.workflow }}-${{ github.event.pull_request.number || github.ref }}-${{
github.event_name == 'pull_request' && 'pr' || github.run_id }}`.
- Module server CI jobs run on PRs only when their paths change. A change to shared server
  behaviour must make those jobs run on its own PR.
- Tests that need LAN sharing turn it on through the authenticated settings route. Writing
  `"sharing":true` into `network.json` now starts the server loopback-only and paused.
- The `phase7_pg_bundle` runner takes `--postgres` and `--scratch`. Windows CI installs only the
  hash-locked Meson and Ninja requirements; never install them on this box.
- Windows `pg_ctl` proof commands need file-backed output. Inherited capture pipes keep the
  caller waiting after startup.
- Keep one task-owned `CARGO_HOME` for the update-feed negative controls and the real-server
  gate, or shared dependencies rebuild from different registry paths.
- OS-trust fixtures are built before Linux certificate roots are isolated. Windows mutation
  controls keep the source bytes exact.
- The Python update-switch journeys run only on GitHub CI (`rust-phase7-update-switch.yml`) and
  take over 3 hours on Windows. `cargo test` in `rust-spike/update-switch` runs locally.
- Finance tests that filter activity by date need a far-future end date, because activity rows use
  the real clock even when the test fixes its own.
- Windows service gates keep checkout bytes exact, write Task Scheduler XML as UTF-16LE with a
  BOM, resolve exported account names to SIDs and read default privileges through COM.
- Windows supervisor fixtures write instance records as their standard-user owner. The elevated
  parent only changes marked OS rules.
- Windows alternate-user tests use `rust-spike/portability/proof/windows-child.ps1`, which
  rebuilds the child's profile so known-folder lookup and DPAPI use that account.
- Linux restart-limit checks assert the unit reaches the failed state with a stable
  `NRestarts`. `Result` can stay `exit-code`.
- Reading commitments marks a chat as holding outside content.
- Chat proof gate: `pnpm test:rust-connectors-chat-live` via verify-gate; needs Rust env and build lock.
- Set `P4_OUT` to a short path (such as `/tmp/...`) for `test:rust-agents-p4-live`, or `hc server start` fails on long Unix socket paths.
- In the virtual `rust-spike/shell` workspace, format changed files by passing their package (`-p moss-server -p moss-shell-ui`) before `-- <files>`.
- Rust model router database checks: `scripts/run-gate.sh start --gate test:rust-model-router-p1`; full output is in the gate log it names.
