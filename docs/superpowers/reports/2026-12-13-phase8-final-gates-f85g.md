# F85g: pinned module gate receipts

JS-652, 2026-12-13. **In progress; this checkpoint is not a completed gate inventory.**
No source, test budget, ledger or runbook is changed.

## Source and execution

- Test input: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. The task branch was newer, so commands use an exact Git archive of that commit in the task-assigned scratch directory, with its own HEAD and index. The source starts clean; object storage is read through an alternate. The report is committed separately in the task worktree.
- `$F85G_SCRATCH` denotes the brief's scratch folder. All Cargo outputs, temporary mutation copies, helper scripts and gate logs stay below it. Each source snapshot has its own targets; module guest and encoder targets are separated where the owning script supports them.
- Database commands use the repository's `verify-gate` skill: `scripts/run-gate.sh start --no-sweep --gate <script>`, then `scripts/run-gate.sh wait --follow --log <log>`. Each invocation provisions and removes its own disposable pgvector server. No production or live development database is used.
- Cargo uses full Rust 1.95.0, locked/offline dependencies, `nice -n 10` and four build jobs. A renamed scratch wrapper checks at most two other exact `cargo` processes and at least 12 GiB available before admission, following the coordinator exception. Gates run sequentially. No third-party tool was installed.
- Completed gate receipts identify a clean pinned tree, fingerprint `05758529728f7f3476e01e00c3f97308dad4bfbc3518106d75806a1964e405c3`, Node `v22.22.2`, pnpm `10.6.2` and PostgreSQL `17.12`.
- Printed totals below count executions, including prerequisites and doctests; repeated tests are not unique cases. Expected negative-control failures do not make a successful protection-control driver red. A missing receipt is not a pass.

## Setup and required check

| Command                                    | Exit | Result                                                     |
| ------------------------------------------ | ---- | ---------------------------------------------------------- |
| `pnpm install --frozen-lockfile --offline` | 0    | Only lockfile dependencies installed in the scratch source |
| `pnpm build:app-map`                       | 0    | Built before disposable database gates                     |
| `pnpm test:rust-phase8-rehearsal-unit`     | 0    | 78 tests passed                                            |

### Partial chat live prerequisites

`CARGO_HOME`, `CARGO_TARGET_DIR`, `TMPDIR`, `JARVIS_GATE_DIR` and all guest targets are task-owned scratch paths. `RUSTUP_HOME` uses the full installed toolchain; `PLAYWRIGHT_BROWSERS_PATH` is preserved and inherited `INVOCATION_ID` is cleared.

Before the chat live commands, the pinned source builds `moss-server`, `moss-network`, all agents binaries (including `moss-tool-gateway`), release `ui-bindgen`, the release shell UI for `wasm32-unknown-unknown` in a separate target, and the Meetings component. The repository asset builders generate the web directory; the server and web files are copied into a scratch dist. These direct build commands exit **0**, but omit the compiled default-module bundle required by the standard native dist. This is an incomplete debug dist with real web assets, not an installer qualification or a complete prerequisite pass.

`CHAT_SAVED_DIST` and `CHAT_ATTACHMENTS_DIST` point to that dist; output folders and `CHAT_SAVED_RUNNER_BASE` stay in scratch. `CHAT_SAVED_MEET_TARGET` defaults to the host target holding the real Meetings component at `module.wasm`. Fixtures use synthetic accounts and local model/agent stand-ins, never real account credentials.

## Commands

| Command                                | Receipt  | Exit | Totals / result                                                                                                                                                                                                          |
| -------------------------------------- | -------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `pnpm test:rust-approvals`             | `bq9Hdb` | 0    | 2 protected-suite PASS markers and 6 removal-control PASS markers; successful inner numeric test summaries are not printed by this driver                                                                                |
| `pnpm test:rust-backtrack-live`        | `FeUo9C` | 0    | Rust: 1 passed / 0 failed / 0 ignored; installed Backtrack package over the real server, with the real Memory package                                                                                                    |
| `pnpm test:rust-briefings-live`        | `ONrH9J` | 0    | Rust: 1 passed / 0 failed / 0 ignored; real server, two-account definitions/runs privacy and Briefings/Email/Calendar source switches; local model stand-in                                                              |
| `pnpm test:rust-briefings-today-proof` | —        | —    | Pending at this checkpoint; no result claimed                                                                                                                                                                            |
| `pnpm test:rust-calendar`              | `l6StAD` | 0    | Rust: 139 passed / 0 failed / 0 ignored; Vitest: 4 files and 4 tests passed; includes repeated check prerequisites, installed read/settings/operation comparisons and three tool cases                                   |
| `pnpm test:rust-calendar-check`        | `SEGfci` | 0    | Rust: 132 passed / 0 failed / 0 ignored; Vitest: 4 files and 4 tests passed; comparisons: 12 duration, 90 event-range, 36 toolbar-range, 121 data and 242 settings cases                                                 |
| `pnpm test:rust-calendar-review-live`  | `UF0JNt` | 101  | Rust: 0 passed / 1 failed / 0 ignored; installed Connectors/Calendar review fixture reaches API write-path checks, then browser sign-in gets connection refused on the public origin                                     |
| `pnpm test:rust-calendar-server`       | `HP9M6J` | 101  | Rust: 2 passed / 1 failed / 0 ignored; two Tasks prerequisites pass, then installed Calendar server fixture fails when authenticated sharing setup returns `app_firewall_refused`, reason `declined`                     |
| `pnpm test:rust-chat-archive-live`     | `1G1W1H` | 1    | Startup assertion fails: `module host never came up`; no browser-flow PASS markers or numeric test totals; scratch server lacks the compiled default-module bundle                                                       |
| `pnpm test:rust-chat-attachments-live` | `9AlX4g` | 0    | One end-to-end PASS marker; PDF/DOCX upload, on-demand reads, invalid-document control, attachment-only send, PostgreSQL reload, fresh-runner replay, exact bytes, image/text retention; no numeric test counter printed |
| `pnpm test:rust-chat-bridge`           | `yh8RdG` | 101  | Rust: 386 passed / 1 failed / 91 ignored before early exit; module-host checks pass, then the agents runner home-overlap unit test fails; shell workspace and final Scratchpad gate are not reached                      |
| `pnpm test:rust-chat-bridge-live`      | —        | —    | Pending at this checkpoint; no result claimed                                                                                                                                                                            |
| `pnpm test:rust-chat-followups-live`   | —        | —    | Pending at this checkpoint; no result claimed                                                                                                                                                                            |
| `pnpm test:rust-chat-saved-live`       | —        | —    | Pending at this checkpoint; no result claimed                                                                                                                                                                            |
| `pnpm test:rust-chat-summary-live`     | —        | —    | Pending at this checkpoint; no result claimed                                                                                                                                                                            |
| `pnpm test:rust-chat-voice-live`       | —        | —    | Pending at this checkpoint; no result claimed                                                                                                                                                                            |
| `pnpm test:rust-commitments`           | `20wS8E` | 0    | Rust: 41 passed / 0 failed / 0 ignored; Node TAP: 9 passed / 0 failed / 0 skipped                                                                                                                                        |

## Isolated reruns

Both failed commands reran separately on the same clean pinned source, with no other task gate running:

| Command                               | Initial receipt / exit | Isolated receipt / exit | Rerun totals and outcome                                                                                                          |
| ------------------------------------- | ---------------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-calendar-review-live` | `UF0JNt` / 101         | `EYzlRY` / 101          | Rust: 0 passed / 1 failed / 0 ignored; same single installed Connectors testcase fails at browser sign-in with connection refused |
| `pnpm test:rust-calendar-server`      | `HP9M6J` / 101         | `scH1Wc` / 101          | Rust: 2 prerequisite tests passed / 1 installed-server test failed / 0 ignored; same `app_firewall_refused`, reason `declined`    |

Neither failure becomes a pass when run alone. No deadline or assertion is loosened.

Chat bridge's single failing unit test also reran alone, using:

```sh
cargo +1.95.0 test --manifest-path rust-spike/agents/Cargo.toml --lib runner::tests::the_runners_own_home_needs_the_explicit_setting -- --exact --nocapture --test-threads=1
```

Receipt `chat-runner-alone`: exit **101**, Rust **0 passed / 1 failed / 0 ignored / 51 filtered out**. This unit test does not touch a database; it uses the same scratch source and Cargo admission wrapper directly. The assertion at `rust-spike/agents/src/runner.rs:899` expects `SignInOverlap` after allowing the person's home. Its fixture creates its data root under `CARGO_MANIFEST_DIR` and explicitly assumes that root is under `HOME`; the required scratch checkout is outside `HOME`. The same assertion fails in both runs. No environment relocation or source workaround is applied.

The review fixture writes saved `sharing: true` without the authenticated `/api/network` setup. Server startup validates the owned firewall rule and falls back to loopback when no such rule exists. Its browser then attempts the public origin and gets connection refused (`review-write-browser.ts:215`, `connectors_calendar/mod.rs:275`). This is consistent with stale fixture setup; the Calendar write-path UI is not proven.

The Calendar server fixture does call the authenticated sharing route. It fails at `calendar_server.rs:351` because local firewall authorization is declined. No OS permissions are granted, source changed or timeout loosened here.

### Archive setup failure

Archive's first run (`1G1W1H`, exit **1**) times out at `chat-archive-live.ts:128` before browser actions. Its server log says `waiting for owner setup or module installation`. The direct developer build has an empty release bundle (`module_bootstrap.rs:16`); the normal `rust-spike/shell/build.sh:16–25` generates all declared first-party packages and supplies `MOSS_COMPILED_BUNDLE` before building the server. That step was missing from this scratch dist. This is an incomplete prerequisite, not evidence of an archive product regression. The same flow reran alone (`yjvQ1g`): exit **1**, the same startup assertion, no browser-flow PASS markers or numeric test totals. No timeout is changed.

The repository's native-bundle builder creates separate reproducible guest/UI targets for every declared package; it cannot reuse these module gate artifacts directly. That full prerequisite remains unfinished at this session boundary.

## Skipped

No assigned command has yet been classified as requiring real accounts, providers, the Mac, VMs or physical devices. The two held-open proof launchers need explicit browser work and completion markers; server readiness alone will not be reported as browser proof.

## Not run / not proven

All commands without a final receipt above remain Not run or in progress. This checkpoint does not close the full-suite ledger row, qualify an installer, prove real providers or accounts, or establish GitHub CI status.
