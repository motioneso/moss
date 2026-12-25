# Rust gate and proof notes

Read the section for the platform or proof you are working on. Notes that belong to one gate live in
`scripts/gate-preflight.mjs`, which prints them when that gate starts.

## Building

- Format Rust with `cargo +1.95.0 fmt`, and only the files you changed.
- Guest module tests build under their own `CARGO_TARGET_DIR` subfolder. Sharing the host's folder
  makes rustc see two `moss_module_sdk` crates.
- A script that copies the tree for a protection check also copies `modules/` and uses its own
  `CARGO_TARGET_DIR`.
- Module UI markup tests need `--features ssr`.
- Notes component builds need the `wasm32-wasip2` target. Without it, tests fail on a missing file, so
  check that the file was built before looking for a defect.
- The module publisher is `cargo run --bin moss --manifest-path rust-spike/module-publisher/Cargo.toml`.
  Its artifact gate is `test:rust-phase6-registry-artifacts`.
- CI compares first-party package digests across Linux, macOS and Windows, so package builds stay
  byte-identical on all three.
- Real signing keys are made only by Ben with `moss-signing-keys`. Agents run it against a throwaway
  folder and a fake `gh`.

## Test fixtures

- Each real-server fixture needs a fresh gate database.
- Turn LAN sharing on through the authenticated settings route. Writing `"sharing":true` into
  `network.json` starts the server loopback-only and paused.
- Probe Postgres readiness over TCP. A socket probe can accept the image's temporary init server.
- Bundle bootstrap cipher keys match the host keyring. Signed registry fixtures need an `NNN_` prefix.
- Catalog metadata checks read through the signed-in `DataContext`.
- Finance import previews return the ledger revision as `view.revision`.
- Reading commitments marks a chat as holding outside content.
- News repository fixtures need `dist/app-map.json`, so run `pnpm build:app-map` in a fresh worktree.
- The chat-bridge runner-home unit test assumes its checkout is under HOME.
- Linux restart-limit checks assert the failed state with a stable `NRestarts`. `Result` can stay
  `exit-code`.
- OS-trust fixtures are built before Linux certificate roots are isolated.

## Browser and screen proof

- Run `herdr-browser` with `AGENT_BROWSER_ARGS='--no-sandbox,--force-prefers-reduced-motion'`.
- An opened module is `iframe.module-screen`, then `iframe#frame`. The outer frame is the host bridge.
- WebKit exposes the unsent-chat warning as an AT-SPI comment with an empty name. Read its Text
  interface.

## CI

- Module server jobs run on a pull request only when their paths change. A change to shared server
  behaviour must make those jobs run on its own pull request.

## Windows

- Native proof uses `.github/workflows/rust-phase7-windows-package.yml` with `fixture_debug=true`. Its
  debug-windows-fixtures artifact has `paired-build.json` for checking source and installer hashes.
- Mutation controls fail child tests on purpose and keep source bytes exact. Judge them by whether the
  driver finishes every mutant.
- Service gates keep checkout bytes exact, write Task Scheduler XML as UTF-16LE with a BOM, resolve
  exported account names to SIDs and read default privileges through COM.
- Supervisor fixtures write instance records as their standard-user owner. The elevated parent only
  changes marked OS rules.
- Alternate-user tests use `rust-spike/portability/proof/windows-child.ps1`, which rebuilds the child's
  profile so known-folder lookup and DPAPI use that account.
- `pg_ctl` proof commands need file-backed output. Inherited pipes keep the caller waiting.
- Wait about 3 seconds after `instance-fixture.exe` or `service-stop` closes PostgreSQL before
  `service-start`. Defender can cause a transient os error 32.
- Native restore opens the restored instance in a second moss-app window. UI Automation helpers select
  the newest visible one.
