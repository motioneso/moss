# F79: long gates on local main

JS-637, 2026-12-12 through 2026-12-13. **Partial evidence; the full-gates ledger row stays open.**
No production move or final installed-package qualification is approved by this report.

## Source and execution boundaries

- Local main at launch: **A = `49e0bf64aa5fec8566bf95ebe727edb6fb725bc0`**.
- **B = `bc0894a3001c2673ec2de9ceb04220c2e7234c1e`** adds only a named reply type in the platform adapter's test helper.
- **C = `db33a5f10ee2a6b2c2f32cd9ec1732a30904e06b`** suppresses unused shared fixture methods only in the Publisher release integration-test target.
- **D = `2cf64f199c796dc14ff7747297731d44ccc5b2a9`** is the network-only lint repair. Runtime source is identical across A, B and C. A later network-only lint patch simplifies equivalent boolean expressions and reorders functions/test modules. Long commands overlap these edits and the app-map build. A launch fingerprint is recorded below; it does **not** establish immutable inputs for the whole command. This is not all gates passing on one final commit.
- Work stayed in the task worktree. `$F79_SCRATCH` means the scratch folder assigned in JS-637. All targets, logs and helper scripts were task-owned; no target was shared with another source snapshot. Weather had a fresh host target and its own guest subfolder; other guest/native builds used separate target subfolders.
- Every database-touching command was launched by `scripts/run-gate.sh start --no-sweep --gate <script-or-wrapper>`, then observed with `scripts/run-gate.sh wait --follow --log <returned-log>`. Each invocation owned a disposable database server; no live database or production container was used. Exit codes below come from `### FINAL rc=`, not a pipeline or process check.
- Cargo used Rust 1.95.0 from the full toolchain, `nice -n 10`, `-j 4`, `--locked --offline`, and an explicit scratch `CARGO_TARGET_DIR`. A renamed wrapper checked at most two other exact `cargo` processes and at least 12 GiB available before starting a build; it serialized commands sharing a target. No new third-party tool was installed.
- No VM, browser or production server was started. The network gate started and stopped its own claimed development port. Host API proof does not qualify a browser, an installed application or an actual OS firewall prompt.

## Database and selected gate receipts

The command column names the real pnpm script, or a wrapper described below. The label disambiguates selector runs. Counts sum printed Rust test binaries, including doctests; they are not a count of every scenario inside aggregated cases. A zero exit without a numeric test summary is reported as such.

| Selection / receipt suffix             | Command                                            | Launch source / tree / fingerprint prefix      | Exit         | Final totals                                                                                                                                                                                                 |
| -------------------------------------- | -------------------------------------------------- | ---------------------------------------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| unit / `B2uaIo`                        | `pnpm test:unit`                                   | `49e0bf64a` / clean / `83324f4fbaf2`           | 1            | Test Files 1 failed / 1748 passed (1749); Tests 1 failed / 21524 passed / 3 skipped (21528)                                                                                                                  |
| integration / `e3mtQy`                 | `pnpm test:integration`                            | `49e0bf64a` / clean / `83324f4fbaf2`           | 143          | Partial output only; No final test totals                                                                                                                                                                    |
| weather / `2igdzM`                     | `pnpm test:rust-weather`                           | `49e0bf64a` / clean / `83324f4fbaf2`           | 0            | 28 passed, 0 failed, 0 ignored (sum of printed test binaries)                                                                                                                                                |
| integrations-owning / `nYqTRc`         | `pnpm test:rust-integrations`                      | `49e0bf64a` / clean / `83324f4fbaf2`           | 0            | 10 passed, 0 failed, 0 ignored (sum of printed test binaries)                                                                                                                                                |
| foundation / `wbCmpb`                  | `pnpm verify:foundation`                           | `49e0bf64a` / clean / `83324f4fbaf2`           | 1            | Test Files 1 failed / 1748 passed (1749); Tests 4 failed / 21521 passed / 3 skipped (21528)                                                                                                                  |
| news-repository-alone / `NTj1wh`       | `pnpm $F79_SCRATCH/news-repository-alone.sh`       | `49e0bf64a` / clean / `83324f4fbaf2`           | 1            | Test Files 1 failed (1); Tests 21 failed / 5 passed (26)                                                                                                                                                     |
| module-host / `VyIeL2`                 | `pnpm test:rust-module-host-database`              | `49e0bf64a` / clean / `83324f4fbaf2`           | 0            | 7 passed, 0 failed, 0 ignored (sum of printed test binaries)                                                                                                                                                 |
| people / `0TDbkM`                      | `pnpm $F79_SCRATCH/people.sh`                      | `49e0bf64a` / dirty (1 files) / `6dbe152dceac` | 101          | No final test totals                                                                                                                                                                                         |
| network / `jZK3ls`                     | `pnpm ~/Jarv1s/rust-spike/network/tools/gate.sh`   | `bc0894a30` / clean / `cbb7ae401fc1`           | 1            | No final test totals                                                                                                                                                                                         |
| people-alone / `DFl4p7`                | `pnpm $F79_SCRATCH/people.sh`                      | `bc0894a30` / clean / `cbb7ae401fc1`           | 101          | No final test totals                                                                                                                                                                                         |
| people-component / `8znA8m`            | `pnpm $F79_SCRATCH/people.sh`                      | `bc0894a30` / clean / `cbb7ae401fc1`           | 0            | 11 passed, 0 failed, 0 ignored (sum of printed test binaries)                                                                                                                                                |
| news-repository-after / `FWFj0v`       | `pnpm $F79_SCRATCH/news-repository-alone.sh`       | `bc0894a30` / clean / `cbb7ae401fc1`           | 0            | Test Files 1 passed (1); Tests 26 passed (26)                                                                                                                                                                |
| integration-final / `YiVDk4`           | `pnpm test:integration`                            | `bc0894a30` / clean / `cbb7ae401fc1`           | Not finished | Partial output only; No final test totals                                                                                                                                                                    |
| platform / `6vsTqz`                    | `pnpm ~/Jarv1s/rust-spike/platform/tools/gate.sh`  | `bc0894a30` / clean / `cbb7ae401fc1`           | 0            | 17 passed, 0 failed, 1 ignored (sum of printed test binaries)                                                                                                                                                |
| network-alone / `rn5roa`               | `pnpm $F79_SCRATCH/network-alone.sh`               | `bc0894a30` / clean / `cbb7ae401fc1`           | 0            | 13 PASS markers printed; no numeric test-binary total                                                                                                                                                        |
| test-rust-memory-index / `t4WUIi`      | `pnpm test:rust-memory-index`                      | `bc0894a30` / dirty (1 files) / `8c719e44cb50` | 0            | 4 passed, 0 failed, 0 ignored (sum of printed test binaries)                                                                                                                                                 |
| test-rust-memory-oracle / `hux5Yl`     | `pnpm test:rust-memory-oracle`                     | `db33a5f10` / clean / `1ced87061946`           | 0            | 37 lifecycle oracle cases matched                                                                                                                                                                            |
| connectors-package / `ojI0m1`          | `pnpm test:rust-connectors`                        | `db33a5f10` / clean / `1ced87061946`           | 0            | 200 passed, 0 failed, 0 ignored (sum of printed test binaries); PASS 79 route comparisons against the old Connectors routes; PASS 192 grant and health comparisons against the old code                      |
| unit-isolated / `hW5P7t`               | `pnpm $F79_SCRATCH/unit-isolated.sh`               | `db33a5f10` / dirty (5 files) / `8e8e9b95eb17` | 0            | Test Files 1 passed (1); Tests 18 passed (18)                                                                                                                                                                |
| foundation-validation-alone / `MDaun9` | `pnpm $F79_SCRATCH/foundation-validation-alone.sh` | `db33a5f10` / dirty (5 files) / `8e8e9b95eb17` | 0            | Test Files 1 passed (1); Tests 26 passed (26)                                                                                                                                                                |
| news-installed-extra / `wAsWUi`        | `pnpm test:rust-news`                              | `2cf64f199` / dirty (3 files) / `fb37e5326e59` | Not finished | Partial output only; 92 passed, 0 failed, 0 ignored (sum of printed test binaries)                                                                                                                           |
| memory-extra-db / `RLTKCO`             | `pnpm test:rust-memory`                            | `2cf64f199` / dirty (3 files) / `fb37e5326e59` | Not finished | Partial output only; 37 lifecycle oracle cases matched                                                                                                                                                       |
| connectors-registry / `P4xrbQ`         | `pnpm test:rust-connectors`                        | `2cf64f199` / dirty (3 files) / `1389b839bb0f` | 0            | 196 passed, 0 failed, 0 ignored (sum of printed test binaries); PASS 79 route comparisons against the old Connectors routes; PASS 192 grant and health comparisons against the old code                      |
| network-after / `4ILADm`               | `pnpm $F79_SCRATCH/network-alone.sh`               | `2cf64f199` / dirty (3 files) / `1389b839bb0f` | 0            | 13 PASS markers printed; no numeric test-binary total                                                                                                                                                        |
| connectors-mail_probe / `1Vvsur`       | `pnpm test:rust-connectors`                        | `2cf64f199` / dirty (3 files) / `cde1ecbb357b` | 0            | 200 passed, 0 failed, 0 ignored (sum of printed test binaries); PASS 79 route comparisons against the old Connectors routes; PASS 192 grant and health comparisons against the old code                      |
| connectors-db / `64jnFT`               | `pnpm test:rust-connectors`                        | `2cf64f199` / dirty (3 files) / `8b205382c0b6` | 0            | 204 passed, 0 failed, 9 ignored (sum of printed test binaries); PASS 79 route comparisons against the old Connectors routes; PASS 192 grant and health comparisons against the old code                      |
| connectors-google_sync / `NKKqdg`      | `pnpm test:rust-connectors`                        | `2cf64f199` / dirty (3 files) / `8b205382c0b6` | Not finished | Partial output only; 195 passed, 0 failed, 6 ignored (sum of printed test binaries); PASS 79 route comparisons against the old Connectors routes; PASS 192 grant and health comparisons against the old code |

### Required selector matrix

| Script                      | Selector      | F79 result                   |
| --------------------------- | ------------- | ---------------------------- |
| `pnpm test:rust-connectors` | `package`     | exit 0 (`ojI0m1`)            |
| `pnpm test:rust-connectors` | `registry`    | exit 0 (`P4xrbQ`)            |
| `pnpm test:rust-connectors` | `mail_probe`  | exit 0 (`1Vvsur`)            |
| `pnpm test:rust-connectors` | `db`          | exit 0 (`64jnFT`)            |
| `pnpm test:rust-connectors` | `google_sync` | exit Not finished (`NKKqdg`) |
| `pnpm test:rust-connectors` | `google`      | **Not run**                  |
| `pnpm test:rust-connectors` | `imap`        | **Not run**                  |
| `pnpm test:rust-connectors` | `refresh`     | **Not run**                  |
| `pnpm test:rust-connectors` | `outlook`     | **Not run**                  |
| `pnpm test:rust-connectors` | `writes`      | **Not run**                  |
| `pnpm test:rust-connectors` | `sync_speed`  | **Not run**                  |
| `pnpm test:rust-memory`     | `db`          | exit Not finished (`RLTKCO`) |
| `pnpm test:rust-memory`     | `dashboard`   | **Not run**                  |
| `pnpm test:rust-memory`     | `recording`   | **Not run**                  |
| `pnpm test:rust-memory`     | `reembed`     | **Not run**                  |
| `pnpm test:rust-memory`     | `account`     | **Not run**                  |
| `pnpm test:rust-news`       | `installed`   | exit Not finished (`wAsWUi`) |

For Connector selections the invocation is `CONNECTORS_SUITE=<selection> CONNECTORS_CONTROLS=all pnpm test:rust-connectors`; Memory selections use `MEMORY_SUITE=<selection> MEMORY_CONTROLS=all pnpm test:rust-memory`. Each selection gets a fresh gate database. Installed News uses `NEWS_SUITE=installed pnpm test:rust-news`. A scheduled selection without a receipt is not executed evidence.

Wrapper bodies, after the gate-run guard (`JARVIS_GATE_RUN=1`), were:

```bash
# News repository repro, before and after building app-map
pnpm test:integration tests/integration/news-personalization-repository.test.ts

# Unregistered People, documented classic component builder
export MOSS_HOST_TARGET_DIR="$CARGO_TARGET_DIR"
CARGO_TARGET_DIR="$F79_SCRATCH/people-guest-target" \
  modules/people/tools/build-component.sh "$F79_SCRATCH/people.wasm"
export JS50_PEOPLE_COMPONENT="$F79_SCRATCH/people.wasm"
export JS177_PEOPLE_FUEL=200000000
unset JS50_PEOPLE_SUITE
bash rust-spike/module-host/tools/people-gate.sh

# Network isolated retry: actual gate, minimal repository HTML asset
export JS44_SERVER_BIN="$CARGO_TARGET_DIR/debug/moss-server"
export JS44_WEB="$F79_SCRATCH/network-web-fixture"
mkdir -p "$JS44_WEB"
cp rust-spike/shell/assets/index.html "$JS44_WEB/index.html"
bash rust-spike/network/tools/gate.sh
```

The People component SHA-256 was `7b22852def762e53fed062dc5058c14edaec968984c25f93842e05286b22ec55`.
The successful gate selected all ten suites (11 printed passing cases). It does not prove the generated WASI component.

## Native and strict Clippy sweep

Sweep coverage: 53 of 155 pending commands completed; 36 exited 0 on the first attempt. The remaining 102 were not run. Focused corrections and isolated reruns are separate receipts below.

The F76 inventory contains 78 manifests with unfinished native tests or strict Clippy. The exact default commands were:

```bash
cargo +1.95.0 clippy --locked --offline --manifest-path <manifest> --workspace --all-targets -- -D warnings
cargo +1.95.0 test --locked --offline --manifest-path <manifest> --workspace -- --test-threads=1
```

The wrapper adds `-j 4` before `--` and launches Cargo at nice 10. Ordinary native tests leave ignored tests ignored; selected database gates above are separate evidence. The first eight sweep commands began across A/B before per-invocation source receipts were added. Later commands have launch commit/status receipts in the proof bundle. No sweep row is presented as a frozen final-commit qualification. A dash means F76 had already completed that cell; **Not run** means it was still outstanding here. At the one-session coverage boundary, the current command was allowed to finish, then the launcher declined later sweep commands with exit 125 **without starting Cargo**. Those cells remain Not run.

| Manifest                                          | Strict Clippy exit                           | Native exit and printed totals                                     |
| ------------------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------ |
| `rust-spike/integrations/host/Cargo.toml`         | —                                            | 101; 8 passed, 1 failed, 6 ignored (sum of printed test binaries)  |
| `rust-spike/module-host/Cargo.toml`               | 101                                          | 0; 341 passed, 0 failed, 91 ignored (sum of printed test binaries) |
| `rust-spike/module-host/probes/plaid/Cargo.toml`  | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/module-publisher/Cargo.toml`          | 101                                          | 0; 63 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `rust-spike/module-sdk/Cargo.toml`                | 0                                            | 0; 5 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/module-ui/Cargo.toml`                 | 0                                            | 101; 0 passed, 1 failed, 0 ignored (sum of printed test binaries)  |
| `rust-spike/network/Cargo.toml`                   | 101                                          | 0; 62 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `rust-spike/on-device/Cargo.toml`                 | 101                                          | 0; 10 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `rust-spike/platform/Cargo.toml`                  | 101                                          | 0; 16 passed, 0 failed, 1 ignored (sum of printed test binaries)   |
| `rust-spike/push/Cargo.toml`                      | 0                                            | 0; 5 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/shell/Cargo.toml`                     | 0                                            | 0; 268 passed, 0 failed, 10 ignored (sum of printed test binaries) |
| `rust-spike/shell/native-check/Cargo.toml`        | 101                                          | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/standins/Cargo.toml`                  | 101                                          | 0; 52 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `rust-spike/ui/bindgen/Cargo.toml`                | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/ui/dioxus/Cargo.toml`                 | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/ui/leptos/Cargo.toml`                 | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/update-switch/Cargo.toml`             | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `rust-spike/zone/Cargo.toml`                      | 0                                            | 0; 3 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `modules/backtrack/bindings/Cargo.toml`           | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `modules/backtrack/host/Cargo.toml`               | 0                                            | 101; 1 passed, 6 failed, 17 ignored (sum of printed test binaries) |
| `modules/backtrack/src/Cargo.toml`                | 101                                          | 0; 54 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `modules/briefings/bindings/Cargo.toml`           | 0                                            | 0; 0 passed, 0 failed, 0 ignored (sum of printed test binaries)    |
| `modules/briefings/host/Cargo.toml`               | 101                                          | 101; 2 passed, 5 failed, 13 ignored (sum of printed test binaries) |
| `modules/briefings/src/Cargo.toml`                | 101                                          | 0; 188 passed, 0 failed, 0 ignored (sum of printed test binaries)  |
| `modules/calendar/host/Cargo.toml`                | 101                                          | 101; 2 passed, 2 failed, 2 ignored (sum of printed test binaries)  |
| `modules/calendar/src/Cargo.toml`                 | 101                                          | 0; 99 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `modules/calendar/ui/Cargo.toml`                  | 0                                            | 0; 26 passed, 0 failed, 0 ignored (sum of printed test binaries)   |
| `modules/commitments/bindings/Cargo.toml`         | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/commitments/host/Cargo.toml`             | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/commitments/src/Cargo.toml`              | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/connectors/host/Cargo.toml`              | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/connectors/src/Cargo.toml`               | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/connectors/ui/Cargo.toml`                | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/email/host/Cargo.toml`                   | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/email/src/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/email/ui/Cargo.toml`                     | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/finance/bindings/Cargo.toml`             | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/finance/host/Cargo.toml`                 | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/finance/src/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/goals/bindings/Cargo.toml`               | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/goals/host/Cargo.toml`                   | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/goals/src/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/meals/bindings/Cargo.toml`               | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/meals/host/Cargo.toml`                   | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/meals/src/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/meetings/bindings/Cargo.toml`            | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/meetings/host/Cargo.toml`                | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/meetings/src/Cargo.toml`                 | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/memory/host/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/memory/src/Cargo.toml`                   | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/news/bindings/Cargo.toml`                | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/news/host/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/news/reader/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/news/reader/tools/wasm-check/Cargo.toml` | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/news/src/Cargo.toml`                     | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/notes/src/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/notes/tools/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/people/src/Cargo.toml`                   | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/people/tools/host-json/Cargo.toml`       | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/people/ui/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/scratchpad/bindings/Cargo.toml`          | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/scratchpad/host/Cargo.toml`              | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/scratchpad/src/Cargo.toml`               | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/sports/bindings/Cargo.toml`              | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/sports/host/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/sports/src/Cargo.toml`                   | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/tasks/bindings/Cargo.toml`               | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/tasks/src/Cargo.toml`                    | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/tasks/tools/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/weather/bindings/Cargo.toml`             | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/weather/host/Cargo.toml`                 | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/weather/src/Cargo.toml`                  | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/web-research/bindings/Cargo.toml`        | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/web-research/host/Cargo.toml`            | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/web-research/src/Cargo.toml`             | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/wellness/bindings/Cargo.toml`            | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/wellness/host/Cargo.toml`                | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |
| `modules/wellness/src/Cargo.toml`                 | **Not run** (launcher 125: session boundary) | **Not run** (launcher 125: session boundary)                       |

## Isolated reruns, prerequisites and small fixes

1. **Missing app map:** the first broad integration run hit `ENOENT dist/app-map.json`. An isolated News repository selection reproduced 21 failed / 5 passed (exit 1). `pnpm build:app-map` exited 0; the same isolated command then passed 26/26 (exit 0). The initial broad run was explicitly stopped (143) and restarted after this prerequisite. This is a fresh-worktree setup failure; no runtime repair was made.
2. **Platform adapter strict lint:** the full Module Host all-target lint found `type_complexity` in `usage_tests::counts`. The adapter-only all-target lint reproduced exit 101. B names the existing tuple type; the helper behavior is unchanged. The same adapter lint and the full Module Host strict all-target lint then exited 0. Seven adapter native tests and scoped format checking passed.
3. **Publisher strict lint:** the all-target lint found unused methods from a shared fixture imported into `phase6_release`. The isolated `--test phase6_release` lint reproduced exit 101. C applies the existing neighboring-target convention, `#[allow(dead_code)]` on that test's `mod support`, without suppressing production lint. Full Publisher strict all-target lint, four release integration tests and scoped format checking then passed.
4. **Integrations native prerequisite:** the ordinary host workspace test failed with `INTEGRATIONS_CORE_WASM is not set`. The owning `pnpm test:rust-integrations` built the artifact and passed all ten printed tests. The ordinary host workspace command was rerun alone with `INTEGRATIONS_CORE_WASM=$CARGO_TARGET_DIR/integrations-guest/wasm32-unknown-unknown/release/moss_integrations.wasm` and exited 0.
5. **People generated toolchain:** two isolated generated-component attempts failed with E0463, missing `core` for `wasm32-wasip2`, including the alternate build-only Rust home. The full toolchain manifest listed that target but its core library was absent. After those two failures, the documented classic builder was used successfully. No toolchain installation or production change was made. Generated-component proof remains missing.
6. **Network web prerequisite:** the default network invocation exited 1 because its configured web directory had no build. The isolated retry explicitly used the freshly built server and a task-owned copy of the repository shell HTML asset. The real network gate exited 0 with all 13 printed checks passing. Its scripted consent path does not prove a real OS prompt or full UI build.
7. **Module UI native prerequisite:** the default native command and isolated `--test markup` both exited 101: `AnyAttribute` rendering requires `ssr`. The README explicitly requires `--features ssr` for native rendering. The corrected workspace rerun is recorded below; no source change was made.
8. **Full unit run:** 1,748 files passed and one failed; 21,524 tests passed, one failed and three were skipped (21,528 total). The sole failure was the one-million-field logging sanitizer wall-clock budget: 1,035.65 ms against 1,000 ms. The same file rerun alone passed all 18 tests. This suggests load sensitivity but does not turn the red broad run into a pass; no timing threshold was loosened.
9. **Foundation:** `verify:static` completed successfully, then the full unit stage finished with 1,748 passing files / one failing file and 21,521 passed / four failed / three skipped tests (21,528 total). All four failures were external-pattern validation time budgets. The same `tests/unit/mcp-gateway-validation.test.ts` selection passed all 26 tests alone. Foundation exited 1 at that unit stage, so its later `db:migrate`, `test:uat-seed` and `test:integration` stages did **not** run. The gate's initial disposable-database migrations are separate setup, not those skipped foundation stages.
10. **Network strict lint:** the sweep and isolated retry both exited 101, on `nonminimal_bool`, `bool_comparison` and `items_after_test_module`. The narrow patch keeps the boolean truth conditions and moves the existing functions before tests. Its first intermediate lint invocation caught a stray documentation comment introduced during that move (101); the comment was moved with its function before the final corrected checks. This transient edit error is retained in the focused receipts.
11. **Other strict-lint findings:** the on-device workspace reports `manual_checked_ops` in download-percentage arithmetic (`rust-spike/on-device/src/lib.rs:246`); Platform reports `too_many_arguments` for the eight-argument `schedule` and `ensure_schedule` methods (`rust-spike/platform/jobs/src/lib.rs:223`, `:249`). The isolated all-target rerun results are below. These existing production API/arithmetic sites are reported for follow-up; no broad API refactor or blanket lint suppression was made.
12. **Further isolated strict-lint findings:** Shell native-check's included desktop identity file exposes unused `install_id` and `Action` declarations (`rust-spike/shell/connect/src/desktop/identity.rs:2`, `:12`). Standins reports a large error return in `src/google.rs:321` and a useless format in `src/imap.rs:86`. Both all-target Clippy commands reproduce exit 101 alone. Their native commands pass; no API/enum redesign or broad dead-code suppression was made.
13. **Backtrack prerequisites/lint:** the ordinary host package target reports a missing built component (`modules/backtrack/host/tests/package.rs:8` asks for `modules/backtrack/tools/check.sh`); the guest privacy-test fixture has an unnecessary borrow of `format!` (`modules/backtrack/tests/privacy.rs:15`). Isolated results are recorded below. The missing component is setup coverage, not an established product failure; the owning Backtrack package gate remains unrun.

Focused Cargo checks use the same locked/offline strict-lint or ordinary-native template above, substituting the manifest named here. Adapter checks use `rust-spike/platform/adapters/Cargo.toml`; Publisher checks use `rust-spike/module-publisher/Cargo.toml`; Network uses `rust-spike/network/Cargo.toml`; other manifests are named explicitly. The isolated Publisher lint and native release check add `--test phase6_release`; the isolated Module UI repro adds `--test markup`, and its corrected workspace run adds `--features ssr`. Format checks use `cargo +1.95.0 fmt --manifest-path <manifest> --check`. Per-invocation launch commits/status are retained where captured; early focused checks without them remain A/B/C-span evidence, not immutable final-source receipts.

| Focused command / receipt                                                                                | Exit | Printed totals                 |
| -------------------------------------------------------------------------------------------------------- | ---- | ------------------------------ |
| Adapter strict all-target lint before B (`adapter-lint-alone-before`)                                    | 101  | No numeric test total printed  |
| Same adapter lint after B (`adapter-lint-alone-after`)                                                   | 0    | No numeric test total printed  |
| Adapter workspace native tests after B (`adapter-tests-after`)                                           | 0    | 7 passed; 0 failed; 0 ignored  |
| Adapter scoped cargo fmt --check (`adapter-format-after`)                                                | 0    | No numeric test total printed  |
| Module Host workspace strict all-target lint after B (`module-host-clippy-after`)                        | 0    | No numeric test total printed  |
| Publisher isolated phase6_release strict lint before C (`publisher-lint-alone-before`)                   | 101  | No numeric test total printed  |
| Publisher full workspace strict all-target lint after C (`publisher-lint-after`)                         | 0    | No numeric test total printed  |
| Publisher native --test phase6_release after C (`publisher-release-after`)                               | 0    | 4 passed; 0 failed; 0 ignored  |
| Publisher scoped cargo fmt --check (`publisher-format-after`)                                            | 0    | No numeric test total printed  |
| Integrations Host native with explicit INTEGRATIONS_CORE_WASM (`integrations-host-native-rerun`)         | 0    | 9 passed; 0 failed; 6 ignored  |
| Module UI native --test markup without ssr, isolated (`module-ui-markup-alone`)                          | 101  | 0 passed; 1 failed; 0 ignored  |
| Module UI workspace native --features ssr (`module-ui-ssr-after`)                                        | 0    | 1 passed; 0 failed; 0 ignored  |
| Network strict all-target lint, isolated before patch (`network-clippy-alone`)                           | 101  | No numeric test total printed  |
| Network intermediate lint, stray doc comment (`network-clippy-after`)                                    | 101  | No numeric test total printed  |
| Network strict all-target lint after correcting move (`network-clippy-corrected`)                        | 0    | No numeric test total printed  |
| Network full workspace native after lint patch (`network-native-after`)                                  | 0    | 62 passed; 0 failed; 0 ignored |
| Network scoped cargo fmt --check (`network-format-after`)                                                | 0    | No numeric test total printed  |
| On-device strict all-target lint, isolated (`on-device-clippy-alone`)                                    | 101  | No numeric test total printed  |
| Platform strict all-target lint, isolated (`platform-clippy-alone`)                                      | 101  | No numeric test total printed  |
| Shell native-check strict all-target lint, isolated (`shell-native-check-clippy-alone`)                  | 101  | No numeric test total printed  |
| Standins strict all-target lint, isolated (`standins-clippy-alone`)                                      | 101  | No numeric test total printed  |
| Backtrack isolated native --test package, component prerequisite absent (`backtrack-host-package-alone`) | 101  | 1 passed; 6 failed; 0 ignored  |
| Backtrack guest strict all-target lint, isolated (`backtrack-src-clippy-alone`)                          | 101  | No numeric test total printed  |
| pnpm build:app-map (`app-map-build`)                                                                     | 0    | No numeric test total printed  |
| Shell cargo build --bin moss-server (`network-server-build`)                                             | 0    | No numeric test total printed  |

### Later sweep failures rerun individually

These use the same exact workspace command template and target as the first attempt. The queue source is D; no further runtime edits were made. Missing component artifacts are setup gaps. A reproduced compiler/lint failure is not a claim about installed runtime behavior.

| Manifest / command                             | Isolated exit | First actionable diagnostic                                                                  |
| ---------------------------------------------- | ------------- | -------------------------------------------------------------------------------------------- |
| `modules/briefings/host/Cargo.toml` / `clippy` | 101           | error: variable does not need to be mutable                                                  |
| `modules/briefings/host/Cargo.toml` / `test`   | 101           | Run modules/briefings/tools/check.sh to build the component: NotPresent                      |
| `modules/briefings/src/Cargo.toml` / `clippy`  | 101           | error: unused import: `chrono_tz::Tz`                                                        |
| `modules/calendar/host/Cargo.toml` / `clippy`  | 101           | error: this expression creates a reference which is immediately dereferenced by the compiler |
| `modules/calendar/host/Cargo.toml` / `test`    | 101           | Run modules/calendar/tools/check.sh to build the real Rust guest: NotPresent                 |
| `modules/calendar/src/Cargo.toml` / `clippy`   | 101           | error: this block may be rewritten with the `?` operator                                     |

## Remaining package inventory

This is every `pnpm test:rust-*` command F76 listed as Not done. **Executed** only means a receipt exists above; it is not a claim that all selectors, controls, ignored tests or provider flows passed. Other commands remain **Not run**, even if a related native workspace passed. Real accounts/providers, Mac-only execution and physical-device checks are intentionally excluded; other unrun agent-runnable commands still need a later session.

| F76 command                                   | F79 disposition                                                                                          |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-activity`                     | **Not run**                                                                                              |
| `pnpm test:rust-app-runtime-routing`          | **Not run**                                                                                              |
| `pnpm test:rust-approvals`                    | **Not run**                                                                                              |
| `pnpm test:rust-backtrack`                    | **Not run**                                                                                              |
| `pnpm test:rust-backtrack-live`               | **Not run**                                                                                              |
| `pnpm test:rust-briefings`                    | **Not run**                                                                                              |
| `pnpm test:rust-briefings-live`               | **Not run**                                                                                              |
| `pnpm test:rust-briefings-today-proof`        | **Not run**                                                                                              |
| `pnpm test:rust-browser-live`                 | **Not run**                                                                                              |
| `pnpm test:rust-calendar`                     | **Not run**                                                                                              |
| `pnpm test:rust-calendar-apply-security`      | **Not run**                                                                                              |
| `pnpm test:rust-calendar-check`               | **Not run**                                                                                              |
| `pnpm test:rust-calendar-review-live`         | **Not run**                                                                                              |
| `pnpm test:rust-calendar-server`              | **Not run**                                                                                              |
| `pnpm test:rust-chat-activity-live`           | **Not run**                                                                                              |
| `pnpm test:rust-chat-archive-live`            | **Not run**                                                                                              |
| `pnpm test:rust-chat-attachments-live`        | **Not run**                                                                                              |
| `pnpm test:rust-chat-bridge`                  | **Not run**                                                                                              |
| `pnpm test:rust-chat-bridge-live`             | **Not run**                                                                                              |
| `pnpm test:rust-chat-followups-live`          | **Not run**                                                                                              |
| `pnpm test:rust-chat-host`                    | **Not run**                                                                                              |
| `pnpm test:rust-chat-saved`                   | **Not run**                                                                                              |
| `pnpm test:rust-chat-saved-live`              | **Not run**                                                                                              |
| `pnpm test:rust-chat-store`                   | **Not run**                                                                                              |
| `pnpm test:rust-chat-summary-live`            | **Not run**                                                                                              |
| `pnpm test:rust-chat-voice`                   | **Not run**                                                                                              |
| `pnpm test:rust-chat-voice-live`              | **Not run**                                                                                              |
| `pnpm test:rust-click-live`                   | **Not run**                                                                                              |
| `pnpm test:rust-commitments`                  | **Not run**                                                                                              |
| `pnpm test:rust-commitments-live`             | **Not run**                                                                                              |
| `pnpm test:rust-commitments-screen`           | **Not run**                                                                                              |
| `pnpm test:rust-connectors`                   | exit 0 (`ojI0m1`); exit 0 (`P4xrbQ`); exit 0 (`1Vvsur`); exit 0 (`64jnFT`); exit Not finished (`NKKqdg`) |
| `pnpm test:rust-connectors-live`              | **Not run**                                                                                              |
| `pnpm test:rust-digest-live`                  | **Not run**                                                                                              |
| `pnpm test:rust-digest-live-release`          | **Not run**                                                                                              |
| `pnpm test:rust-email`                        | **Not run**                                                                                              |
| `pnpm test:rust-email-greenmail-live`         | **Not run**                                                                                              |
| `pnpm test:rust-email-live`                   | **Not run**                                                                                              |
| `pnpm test:rust-export`                       | **Not run**                                                                                              |
| `pnpm test:rust-finance`                      | **Not run**                                                                                              |
| `pnpm test:rust-finance-live`                 | **Not run**                                                                                              |
| `pnpm test:rust-finance-plaid-live`           | **Not run**                                                                                              |
| `pnpm test:rust-finance-ui`                   | **Not run**                                                                                              |
| `pnpm test:rust-goals`                        | **Not run**                                                                                              |
| `pnpm test:rust-goals-live`                   | **Not run**                                                                                              |
| `pnpm test:rust-heartbeat-server`             | **Not run**                                                                                              |
| `pnpm test:rust-heartbeat-settings`           | **Not run**                                                                                              |
| `pnpm test:rust-install-endpoints`            | **Not run**                                                                                              |
| `pnpm test:rust-integrations`                 | exit 0 (`nYqTRc`)                                                                                        |
| `pnpm test:rust-integrations-live`            | **Not run**                                                                                              |
| `pnpm test:rust-job-retention-live`           | **Not run**                                                                                              |
| `pnpm test:rust-linux-creation`               | **Not run**                                                                                              |
| `pnpm test:rust-linux-desktop`                | **Not run**                                                                                              |
| `pnpm test:rust-linux-runtime`                | **Not run**                                                                                              |
| `pnpm test:rust-meals`                        | **Not run**                                                                                              |
| `pnpm test:rust-meals-live`                   | **Not run**                                                                                              |
| `pnpm test:rust-meetings`                     | **Not run**                                                                                              |
| `pnpm test:rust-meetings-companion`           | **Not run**                                                                                              |
| `pnpm test:rust-meetings-companion-server`    | **Not run**                                                                                              |
| `pnpm test:rust-meetings-live`                | **Not run**                                                                                              |
| `pnpm test:rust-meetings-oracle`              | **Not run**                                                                                              |
| `pnpm test:rust-memory`                       | exit Not finished (`RLTKCO`)                                                                             |
| `pnpm test:rust-memory-index`                 | exit 0 (`t4WUIi`)                                                                                        |
| `pnpm test:rust-memory-live`                  | **Not run**                                                                                              |
| `pnpm test:rust-memory-oracle`                | exit 0 (`hux5Yl`)                                                                                        |
| `pnpm test:rust-memory-recording`             | **Not run**                                                                                              |
| `pnpm test:rust-module-ai`                    | **Not run**                                                                                              |
| `pnpm test:rust-module-assembly`              | **Not run**                                                                                              |
| `pnpm test:rust-module-bootstrap`             | **Not run**                                                                                              |
| `pnpm test:rust-module-host`                  | **Not run**                                                                                              |
| `pnpm test:rust-module-host-database`         | exit 0 (`VyIeL2`)                                                                                        |
| `pnpm test:rust-module-publisher`             | **Not run**                                                                                              |
| `pnpm test:rust-native-bundle`                | **Not run**                                                                                              |
| `pnpm test:rust-news`                         | exit Not finished (`wAsWUi`)                                                                             |
| `pnpm test:rust-news-live`                    | **Not run**                                                                                              |
| `pnpm test:rust-news-reader`                  | **Not run**                                                                                              |
| `pnpm test:rust-notes`                        | **Not run**                                                                                              |
| `pnpm test:rust-notes-ingest`                 | **Not run**                                                                                              |
| `pnpm test:rust-notes-server`                 | **Not run**                                                                                              |
| `pnpm test:rust-notifications-server`         | **Not run**                                                                                              |
| `pnpm test:rust-people-large`                 | **Not run**                                                                                              |
| `pnpm test:rust-people-server`                | **Not run**                                                                                              |
| `pnpm test:rust-phase6-catalog-and-review`    | **Not run**                                                                                              |
| `pnpm test:rust-phase6-catalog-screens`       | **Not run**                                                                                              |
| `pnpm test:rust-phase6-exit-journey`          | **Not run**                                                                                              |
| `pnpm test:rust-phase6-install-requests`      | **Not run**                                                                                              |
| `pnpm test:rust-phase6-install-screens`       | **Not run**                                                                                              |
| `pnpm test:rust-phase6-lifecycle-api`         | **Not run**                                                                                              |
| `pnpm test:rust-phase6-lifecycle-screens`     | **Not run**                                                                                              |
| `pnpm test:rust-phase6-local-isolation`       | **Not run**                                                                                              |
| `pnpm test:rust-phase6-local-trust`           | **Not run**                                                                                              |
| `pnpm test:rust-phase6-module-policy`         | **Not run**                                                                                              |
| `pnpm test:rust-phase6-offline-bundle`        | **Not run**                                                                                              |
| `pnpm test:rust-phase6-registry-api`          | **Not run**                                                                                              |
| `pnpm test:rust-phase6-registry-artifacts`    | **Not run**                                                                                              |
| `pnpm test:rust-phase6-revocation-runtime`    | **Not run**                                                                                              |
| `pnpm test:rust-phase6-trust-screens`         | **Not run**                                                                                              |
| `pnpm test:rust-phase6-update-api`            | **Not run**                                                                                              |
| `pnpm test:rust-phase7-app-screens`           | **Not run**                                                                                              |
| `pnpm test:rust-phase7-backup`                | **Not run**                                                                                              |
| `pnpm test:rust-phase7-backup-screens`        | **Not run**                                                                                              |
| `pnpm test:rust-phase7-docker-export`         | **Not run**                                                                                              |
| `pnpm test:rust-phase7-docker-import`         | **Not run**                                                                                              |
| `pnpm test:rust-phase7-import-screen`         | **Not run**                                                                                              |
| `pnpm test:rust-phase7-instance-service`      | **Not run**                                                                                              |
| `pnpm test:rust-phase7-key-custody`           | **Not run**                                                                                              |
| `pnpm test:rust-phase7-linux-packages`        | **Not run**                                                                                              |
| `pnpm test:rust-phase7-mac-package`           | **Skipped: requires macOS** (`sys.platform == "darwin"` guard)                                           |
| `pnpm test:rust-phase7-os-trust`              | **Not run**                                                                                              |
| `pnpm test:rust-phase7-pg-bundle`             | **Not run**                                                                                              |
| `pnpm test:rust-phase7-restore`               | **Not run**                                                                                              |
| `pnpm test:rust-phase7-update-feed`           | **Not run**                                                                                              |
| `pnpm test:rust-phase7-update-rollback`       | **Not run**                                                                                              |
| `pnpm test:rust-phase7-update-switch`         | **Not run**                                                                                              |
| `pnpm test:rust-phase7-windows-package`       | **Not run**                                                                                              |
| `pnpm test:rust-phase8-address-takeover`      | **Not run**                                                                                              |
| `pnpm test:rust-phase8-export-notes`          | **Not run**                                                                                              |
| `pnpm test:rust-phase8-export-screen`         | **Not run**                                                                                              |
| `pnpm test:rust-phase8-inventory`             | **Not run**                                                                                              |
| `pnpm test:rust-phase8-pending-jobs`          | **Not run**                                                                                              |
| `pnpm test:rust-phase8-pending-jobs-controls` | **Not run**                                                                                              |
| `pnpm test:rust-phase8-worker-swap`           | **Not run**                                                                                              |
| `pnpm test:rust-plaid-live`                   | **Not run**                                                                                              |
| `pnpm test:rust-proactive-feedback`           | **Not run**                                                                                              |
| `pnpm test:rust-proactive-server`             | **Not run**                                                                                              |
| `pnpm test:rust-proactive-settings`           | **Not run**                                                                                              |
| `pnpm test:rust-proactive-settings-server`    | **Not run**                                                                                              |
| `pnpm test:rust-public-web`                   | **Not run**                                                                                              |
| `pnpm test:rust-recording-oracle`             | **Not run**                                                                                              |
| `pnpm test:rust-scratchpad`                   | **Not run**                                                                                              |
| `pnpm test:rust-scratchpad-live`              | **Not run**                                                                                              |
| `pnpm test:rust-sports`                       | **Not run**                                                                                              |
| `pnpm test:rust-sports-live`                  | **Not run**                                                                                              |
| `pnpm test:rust-standins`                     | **Not run**                                                                                              |
| `pnpm test:rust-suite-live`                   | **Not run**                                                                                              |
| `pnpm test:rust-tasks`                        | **Not run**                                                                                              |
| `pnpm test:rust-tasks-jobs`                   | **Not run**                                                                                              |
| `pnpm test:rust-tasks-privacy`                | **Not run**                                                                                              |
| `pnpm test:rust-tasks-server`                 | **Not run**                                                                                              |
| `pnpm test:rust-tasks-ui`                     | **Not run**                                                                                              |
| `pnpm test:rust-today-hero-live`              | **Not run**                                                                                              |
| `pnpm test:rust-weather-live`                 | **Not run**                                                                                              |
| `pnpm test:rust-weather-preferences`          | **Not run**                                                                                              |
| `pnpm test:rust-web-research`                 | **Not run**                                                                                              |
| `pnpm test:rust-web-research-live`            | **Not run**                                                                                              |
| `pnpm test:rust-wellness`                     | **Not run**                                                                                              |
| `pnpm test:rust-wellness-fixtures`            | **Not run**                                                                                              |
| `pnpm test:rust-wellness-live`                | **Not run**                                                                                              |
| `pnpm test:rust-wellness-ui`                  | **Not run**                                                                                              |

## Intentionally skipped external and device proof

- `pnpm test:rust-phase7-mac-package`: its runner explicitly requires Darwin. Its own unproven list also names Gatekeeper first-open on a clean Mac account, the desktop window, Keychain prompts and the real macOS firewall prompt.
- Real signed-in Google/Outlook/mail/calendar/drive account journeys, real financial-provider account consent and real external AI-provider responses. No account secret was requested or used. Automated Connector/Plaid commands with local provider fixtures remain agent-runnable work in the table when unexecuted; their names containing `live` do not establish an account prerequisite.
- Physical microphone/camera capture, device permission dialogs and actual speech/audio hardware behavior. Fixture-driven voice tests, native compilation and the Linux host cannot qualify these.

## Not proven and ledger disposition

- A complete green static/unit/integration/foundation plus all agent-runnable live database/package/selector inventory on one selected final commit. Launch fingerprints from different commits or changed build prerequisites cannot be combined into that claim.
- Every **Not run** or **Not finished** cell above. These are unfinished work, not waived requirements. Linux/Windows VM and sealed/offline fixture gates were not exercised; no VM was booted. No account/provider/device/Mac proof is inferred from native compilation.
- Real personal accounts, real external model/provider calls, real mail/calendar/drive services, the Mac, actual desktop permission prompts and physical camera/microphone or other devices. Fixture-driven Connector tests do not qualify those external services.
- The generated People WASI component, browser UI and installed-package end-to-end qualification. Weather's package gate and the network API fixture prove their narrower named scopes only.
- CI: the task explicitly authorizes local checks and review while GitHub CI is stuck; no CI pass is claimed.

`pnpm test:rust-phase8-rehearsal-unit` passed all 78 tests (exit 0) after the code changes. Scoped Rust format checks and the documentation format check are recorded in the proof.

The ledger stays **177 tracked / 141 closed / 4 not needed / 32 open** overall and **133 tracked / 110 closed / 4 not needed / 19 open** for row 7. No item is closed by partial command receipts. Continue from this explicit inventory on one frozen final source after addressing the remaining findings.
