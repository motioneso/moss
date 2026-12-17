# F78: scoped full-gate findings follow-up

JS-636, 2026-12-12. Input: `940c8431c`. Work runs in the task worktree (`~/Jarv1s`). This is a focused repair and rerun, not a full-suite or final-installer qualification. The full-gates ledger row stays open.

## Findings and fixes

- **Agents:** Reproduced the three library diagnostics. Guard the non-retry error match, return the Unix connection expression, and group the bridged turn's tools/host/fresh-conversation options without changing call order. The next all-target pass exposed two binary diagnostics: collapse the tool-list notification condition and retain required `accounts` deserialization under an intentionally unused field; account setup still comes from the separate account parser.
- **Host Jobs:** F76's later snapshot already superseded the original 14 diagnostics. Current source passes strict Clippy unchanged. Native tests rerun; ignored database tests remain separate coverage.
- **Integrations:** Use the equivalent strict byte-budget comparison and simplified route-word predicate. Integrations Host's four diagnostics also reproduce: remove the redundant fingerprint closure, box the two large saved-row enum variants, and pass the existing `Prepared` value into the save function. SQL, result contents and transaction order are unchanged.
- **Meetings:** The first strict check reports 18 diagnostics, including the voice age range. Equivalent range, boolean, divisibility and lifetime expressions and one unused helper removal resolve them. The following all-target check reaches a needless borrow in the privacy fixture; remove only that borrow. Inclusive voice freshness limits and future/missing capture behavior are preserved.
- **Network:** The same real-server HTTP repro returns 409 with `app_firewall_refused`, `reason: declined`, and `sharing: false`. The fixture assumed OS authorization would be granted in an unattended process. The app is correct. Linux automated network tests now script the debug-only OS consent boundary using an isolated server PATH: first decline and check 409/unchanged setting/closed remote listener, then approve and run all existing HTTPS/auth/sharing assertions. No system firewall is changed. Browser proof retains the real OS prompt. This gate does not prove OS firewall rules; the separate `phase7_sharing_firewall.py` runner owns those. The default server executable now follows `CARGO_TARGET_DIR`.
- **Platform:** This Phase 2 parity registry only serves the gate harness. It constructs the TypeScript app's projection. The TypeScript builder filters core entries by runtime; the Rust parity registry previously copied every core entry. Thus the Rust-only notification error and retry appeared in only one projection. Filter core arrays by the same default TypeScript runtime, keeping the complete parity comparison. The mixed-runtime registry regression fails before and passes after the filter. The authoritative Rust notification declarations remain intact and app-map integrity still verifies them. The harness now resolves its server under the external target directory, without a compatibility symlink.
- **Weather:** No source workaround. Run the complete native/component/package gate with a fresh target that no other source snapshot uses and `WEATHER_GUEST_TARGET_DIR=$CARGO_TARGET_DIR/guest`.

## Execution

All Cargo builds run through a task-local launcher that renames its process before checking load, waits for at most two other Cargo processes and at least 12 GiB available, serializes this task's builds, and invokes `nice -n 10 cargo ... -j 4`. Rust/Clippy/rustfmt use the full 1.95.0 toolchain under `$HOME/.rustup`. Incremental and debug information are disabled. Tests use `--test-threads=1`. Targets are task-owned: the main target, a separate native Meetings target, a fresh Integrations Host target with its own guest, and a fresh Weather target with a guest subfolder. No VM was started.

Every database gate uses `scripts/run-gate.sh start --no-sweep --gate <script>` and `scripts/run-gate.sh wait --follow --log <printed-log>`, each with its own disposable database. No live dev or production database is used. Script path arguments below are expanded absolute paths at launch; paths are shown relative to `~/Jarv1s` here.

## Commands and results

`F78_SCRATCH` below denotes the task scratch folder. Before any Cargo or gate command, export `RUSTUP_HOME=$HOME/.rustup` and a task-owned `CARGO_TARGET_DIR`; the launcher described above supplies priority, concurrency and resource checks.

```sh
cargo +1.95.0 clippy --locked --offline --manifest-path "$manifest" --workspace --all-targets -- -D warnings
cargo +1.95.0 test --locked --offline --manifest-path "$manifest" --workspace -- --test-threads=1
```

| Manifest                                      | Strict Clippy         | Native tests              |
| --------------------------------------------- | --------------------- | ------------------------- |
| `rust-spike/agents/Cargo.toml`                | 0                     | 0; 59 passed              |
| `rust-spike/host-jobs/Cargo.toml` (unchanged) | 0                     | 0; 115 passed, 62 ignored |
| `rust-spike/integrations/Cargo.toml`          | 0                     | 0; 1 passed               |
| `rust-spike/integrations/host/Cargo.toml`     | 0, isolated target    | 0; 9 passed, 6 ignored    |
| `modules/meetings/src/Cargo.toml`             | 0                     | 0; 175 passed             |
| `rust-spike/platform/Cargo.toml`              | See extra probe below | 0; 16 passed, 1 ignored   |

- `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/platform/registry/Cargo.toml --all-targets -- -D warnings`: **0**, the changed parity-registry crate.
- `rustfmt +1.95.0 --edition 2021 --check <changed Rust files>`: **0**, only changed files.
- `pnpm test:rust-phase8-rehearsal-unit`: **0**, 78 tests.
- `pnpm exec vitest run tests/unit/app-map-integrity.test.ts`: **0**, 23 tests.
- `pnpm typecheck`: **0**, including tests, web and external modules.
- `pnpm exec eslint rust-spike/network/tools/live.ts rust-spike/platform/tools/run.ts`: **0**.
- `pnpm exec prettier --check <changed TypeScript and Markdown files>`: **0**.

| Disposable gate argument                     | Gate / wait exit | Evidence                                                                                                                              |
| -------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `~/Jarv1s/rust-spike/network/tools/gate.sh`  | 0 / 0            | Final rebuilt server; all 13 printed checks pass, including 409 refusal, second-address TLS sign-in and sharing off.                  |
| `~/Jarv1s/rust-spike/platform/tools/gate.sh` | 0 / 0            | Native tests, selected ignored DB test, boundary checks and the complete nested app-map parity comparison pass.                       |
| `test:rust-weather`                          | 0 / 0            | Fresh `$F78_SCRATCH/weather-target`, guest `$CARGO_TARGET_DIR/guest`; 22 native tests, real component build and 6 package tests pass. |
| `test:rust-integrations`                     | 0 / 0            | Both stored TypeScript oracles, the built Wasm self-test, host parity and all 6 selected ignored database tests pass.                 |

The final network gate launches on clean runtime commit `a4a9158824a8e5ef47cb6c0c15725abbaea6cf35`, fingerprint `726fe3f0510c`; its server was rebuilt after the source repairs. Earlier Weather and platform gates launch on `940c8431c` with dirty task-source fingerprints `ad94af12aa4b` and `0b1b106a83d7` respectively; these are focused task receipts, not qualification of a frozen final tree. The registry regression has a current failing-before receipt (2 screens where 1 is expected) and passing-after receipt; app-map integrity separately preserves the Rust declarations.

Setup failures are retained as failures: an initial gate argument containing spaces is treated as one pnpm command (254), then corrected to an executable script path. Integration Host ordinary tests initially encounter duplicate Serde type identities in the target also used by other workspaces (101). Its isolated target compiles without a product-source workaround; the lockfile contains one version of each Serde crate. The first isolated ordinary test run then fails its Wasm test because `INTEGRATIONS_CORE_WASM` is absent; `pnpm test:rust-integrations` builds that prerequisite and passes, including all six selected database tests. The final ordinary test command passes with `CARGO_TARGET_DIR=$F78_SCRATCH/integrations-host-target` and `INTEGRATIONS_CORE_WASM=$CARGO_TARGET_DIR/integrations-guest/wasm32-unknown-unknown/release/moss_integrations.wasm`.

An **additional, unrequested** strict probe of the entire platform workspace still fails (101) in the unchanged adapter test helper `counts`, whose nested tuple triggers `clippy::type_complexity`. The changed registry crate passes strict Clippy, and the requested full platform parity gate passes. This pre-existing adapter lint is recorded for the later workspace sweep rather than expanding this repair.

## Remaining work

The long full unit, integration and foundation gates were deliberately not run. F71's uncompleted inventory, other ignored/installed/provider/cross-platform selections, selected-final-source and signed-installer qualification remain for the later full-gates task. Network proof here uses scripted OS consent and fixture HTML, not browser or OS-firewall proof. No ledger row closes.

The requested setup note is supplied through `herdr-task ready --agents-md`, per the task's instruction not to commit AGENTS.md directly: separate target folders for different source snapshots; Weather also sets `WEATHER_GUEST_TARGET_DIR=$CARGO_TARGET_DIR/guest`.
