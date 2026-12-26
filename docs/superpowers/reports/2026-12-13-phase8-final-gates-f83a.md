# F83a: final-commit JavaScript and database gate receipts

JS-641, 2026-12-13. **Partial evidence; the full static/live-database qualification remains open.**
No ledger or runbook is changed by this report.

## Source and isolation

- Every test ran against **`484fa1e0e171d55992ec75c94dcf4eff02316b58`**. No source or test timeout was edited before or during the runs; the People wrapper uses F79’s explicit fuel setting described below. This report is committed afterward.
- All database commands used the repository's `verify-gate` procedure: `scripts/run-gate.sh start --no-sweep --gate <script-or-wrapper>`, followed by `scripts/run-gate.sh wait --follow --log <log>`. Every invocation had its own disposable pgvector server and migration bootstrap. No production or live development database was used.
- Gate receipts record a clean tree, input fingerprint `1df5e757aa9b3b6cfc5675d56694c9eea3fcfc6a35eca98bc22bf8a4d0f485d6`, Node `v22.22.2`, pnpm `10.6.2`, and PostgreSQL `17.12`.
- `$F83A_SCRATCH` means the task-assigned scratch directory. Cargo targets were fresh, task-owned subfolders there. Cargo used full Rust `1.95.0`, locked/offline dependencies, nice 10 and four build jobs. Renamed wrappers checked at most two other exact `cargo` processes and at least 12 GiB available before launch. The initial wrapper serialized complete Cargo commands; the later scratch-only scheduling change serialized admission and used Cargo's own target build lock, allowing tests and other permitted builds to overlap. The later launcher also supplied the pinned toolchain and locked/offline defaults to gate commands that omit them. Both launcher bodies are retained with the proof. Source, selected suites and test deadlines were unchanged. Guest and encoder targets were separated from the host target. Native tests also inherited `RUST_TEST_THREADS=1`; database selectors retain their explicit single-thread arguments.
- No VM or browser was started. Any fixture-server proof is limited to its scripted HTTP assertions on claimed development ports. A named `installed` test selection is database/component fixture evidence, not desktop or browser qualification. GitHub CI is not claimed green.

## Setup and required rehearsal

| Command                                      | Exit | Result                                                 |
| -------------------------------------------- | ---- | ------------------------------------------------------ |
| `pnpm build:app-map` before dependency setup | 1    | `tsx: not found`; fresh worktree had no `node_modules` |
| `pnpm install --frozen-lockfile --offline`   | 0    | Installed only locked project dependencies             |
| `pnpm build:app-map` after setup             | 0    | App map built before database test commands            |
| `pnpm test:rust-phase8-rehearsal-unit`       | 0    | 78 tests passed                                        |

Foundation's `pnpm verify:static` chain completed with exit 0: `lint`, `format:check`, `check:file-size`, `check:design-tokens`, `check:ui-classes`, `check:migrated-sections`, `check:ui-catalogue`, `check:no-ambient-dates`, `check:no-dev-password`, `check:package-deps`, `check:migration-numbers`, `typecheck` and `build:app-map` all returned 0 in the shell's successful `&&` chain. The following `pnpm test:unit` returned 1. Its later chained migrate, UAT seed and integration stages were not reached. The initial gate bootstrap migration had already passed; independent UAT/integration invocations are listed below.

## Gate commands and totals

Exit codes are the gate's `### FINAL rc=`, not a pipeline result. Receipt suffixes identify the logs in the proof. Rust totals sum printed test binaries and doctests, including repeated prerequisite runs. An ignored count in a prerequisite binary can refer to cases subsequently executed by the selected ignored-test invocation; these are not unique-case counts. Filtered cases are not passes. A scheduled selection without a completed receipt is not green evidence.

| Selection              | Command                                                                         | Receipt | Exit | Printed totals                                                                                                                                                                                                                                                                 |
| ---------------------- | ------------------------------------------------------------------------------- | ------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| foundation             | `pnpm verify:foundation`                                                        | FTmYou  | 1    | Failed command; Test Files: 1 failed / 1748 passed (1749); Tests: 1 failed / 21524 passed / 3 skipped (21528)                                                                                                                                                                  |
| news-repository        | `pnpm $F83A_SCRATCH/news-repository.sh`                                         | n5Wy4J  | 0    | Test Files: 1 passed (1); Tests: 26 passed (26)                                                                                                                                                                                                                                |
| broad-integration      | `pnpm test:integration`                                                         | vz7AVc  | 143  | Partial; No numeric final test total printed                                                                                                                                                                                                                                   |
| uat-seed               | `pnpm test:uat-seed`                                                            | aS7CIg  | 0    | Test Files: 14 passed (14); Tests: 35 passed (35)                                                                                                                                                                                                                              |
| news-installed         | `pnpm test:rust-news` (NEWS_SUITE=installed)                                    | v3SWCe  | 0    | Rust printed stages: 105 passed, 0 failed, 0 ignored; Node TAP stages: 27 passed, 0 failed; test the_installed_routes_answer_like_the_old_routes_step_for_step ... PASS parity: 176 steps matched the old routes; PASS parity: 17 adding-a-source steps matched the old routes |
| meetings-oracle        | `pnpm test:rust-meetings-oracle`                                                | U4VmAq  | 0    | transcript-cases.json matches the old code                                                                                                                                                                                                                                     |
| recording-oracle       | `pnpm test:rust-recording-oracle`                                               | gE5jxX  | 0    | recording-cases.json matches the old code: 6 scenarios, 163 steps                                                                                                                                                                                                              |
| wellness-fixtures      | `pnpm test:rust-wellness-fixtures`                                              | jSiUs2  | 0    | Test Files: 1 passed (1); Tests: 2 passed (2)                                                                                                                                                                                                                                  |
| memory-recording       | `pnpm test:rust-memory` (MEMORY_SUITE=recording, MEMORY_CONTROLS=all)           | lUCofF  | 0    | Rust printed stages: 71 passed, 0 failed, 0 ignored; lifecycle-cases.json matches the old code (37 cases)                                                                                                                                                                      |
| isolated-cli-timeout   | `pnpm $F83A_SCRATCH/cli-timeout-alone.sh`                                       | ofloTZ  | 0    | Test Files: 1 passed (1); Tests: 1 passed / 4 skipped (5)                                                                                                                                                                                                                      |
| memory-index           | `pnpm test:rust-memory-index`                                                   | 90waTu  | 0    | Rust printed stages: 4 passed, 0 failed, 0 ignored                                                                                                                                                                                                                             |
| connectors-package     | `pnpm test:rust-connectors` (CONNECTORS_SUITE=package, CONNECTORS_CONTROLS=all) | eVXHdr  | 0    | Rust printed stages: 200 passed, 0 failed, 0 ignored; PASS 79 route comparisons against the old Connectors routes; PASS 192 grant and health comparisons against the old code                                                                                                  |
| memory-oracle          | `pnpm test:rust-memory-oracle`                                                  | 6y6yLT  | 0    | lifecycle-cases.json matches the old code (37 cases)                                                                                                                                                                                                                           |
| integrations           | `pnpm test:rust-integrations`                                                   | trpjsK  | 0    | Rust printed stages: 10 passed, 0 failed, 0 ignored                                                                                                                                                                                                                            |
| memory-db              | `pnpm test:rust-memory` (MEMORY_SUITE=db, MEMORY_CONTROLS=all)                  | ex3ImZ  | 0    | Rust printed stages: 80 passed, 0 failed, 0 ignored; lifecycle-cases.json matches the old code (37 cases)                                                                                                                                                                      |
| module-host-database   | `pnpm test:rust-module-host-database`                                           | BAtibT  | 0    | Rust printed stages: 7 passed, 0 failed, 0 ignored                                                                                                                                                                                                                             |
| memory-recording-alias | `pnpm test:rust-memory-recording`                                               | sQVfjE  | 0    | Rust printed stages: 71 passed, 0 failed, 0 ignored; lifecycle-cases.json matches the old code (37 cases)                                                                                                                                                                      |
| people                 | `pnpm $F83A_SCRATCH/people.sh`                                                  | bYBM7k  | 0    | Rust printed stages: 11 passed, 0 failed, 0 ignored                                                                                                                                                                                                                            |
| platform               | `pnpm ~/Jarv1s/rust-spike/platform/tools/gate.sh`                               | 9Kt0TH  | 0    | Rust printed stages: 17 passed, 0 failed, 1 ignored                                                                                                                                                                                                                            |
| network                | `pnpm $F83A_SCRATCH/network.sh`                                                 | 83inH9  | 0    | 13 named HTTP checks passed                                                                                                                                                                                                                                                    |

## Required selector matrix

Each selected database suite uses its own gate server. Controls use the `all` tier. Completed prerequisite tests do not qualify an unexecuted selector.

| Command                     | Selector      | Receipt and final exit   |
| --------------------------- | ------------- | ------------------------ |
| `pnpm test:rust-news`       | `installed`   | v3SWCe / exit 0          |
| `pnpm test:rust-memory`     | `db`          | ex3ImZ / exit 0          |
| `pnpm test:rust-memory`     | `dashboard`   | Not run; no final totals |
| `pnpm test:rust-memory`     | `recording`   | lUCofF / exit 0          |
| `pnpm test:rust-memory`     | `reembed`     | Not run; no final totals |
| `pnpm test:rust-memory`     | `account`     | Not run; no final totals |
| `pnpm test:rust-connectors` | `package`     | eVXHdr / exit 0          |
| `pnpm test:rust-connectors` | `registry`    | Not run; no final totals |
| `pnpm test:rust-connectors` | `mail_probe`  | Not run; no final totals |
| `pnpm test:rust-connectors` | `db`          | Not run; no final totals |
| `pnpm test:rust-connectors` | `google_sync` | Not run; no final totals |
| `pnpm test:rust-connectors` | `google`      | Not run; no final totals |
| `pnpm test:rust-connectors` | `imap`        | Not run; no final totals |
| `pnpm test:rust-connectors` | `refresh`     | Not run; no final totals |
| `pnpm test:rust-connectors` | `outlook`     | Not run; no final totals |
| `pnpm test:rust-connectors` | `writes`      | Not run; no final totals |
| `pnpm test:rust-connectors` | `sync_speed`  | Not run; no final totals |

The separately named `pnpm test:rust-memory-recording` alias uses the package script's `MEMORY_SUITES=recording`; it has its own fresh database and receipt in addition to the `MEMORY_SUITE=recording` selection.

The News repository wrapper runs `pnpm test:integration tests/integration/news-personalization-repository.test.ts`. The late-CLI isolated wrapper runs `pnpm test:unit tests/unit/connectors-extract-deps.test.ts -t 'drops a valid final CLI reply that only lands after a caller timeout'`. Both refuse execution without `JARVIS_GATE_RUN=1`.

The People wrapper follows F79's classic component recipe: separate People guest target, `MOSS_HOST_TARGET_DIR` pointing at this snapshot's host target, `JS50_PEOPLE_COMPONENT` pointing at the built component, `JS177_PEOPLE_FUEL=200000000`, and no `JS50_PEOPLE_SUITE` filter. It then runs `rust-spike/module-host/tools/people-gate.sh`; this does not qualify a generated WASI component. The Network wrapper builds this snapshot's `moss-server`, uses the repository shell `index.html` as its minimal HTML fixture, and runs `rust-spike/network/tools/gate.sh`. It does not qualify the real browser UI or an actual OS firewall prompt. Wrapper bodies and launchers accompany the proof; a wrapper named here without a launched receipt remains Not run.

## Failures and isolated reruns

Foundation returned 1 after its full unit stage: **1,748 files passed / 1 failed; 21,524 tests passed / 1 failed / 3 skipped**. The sole failure was `tests/unit/connectors-extract-deps.test.ts`, “drops a valid final CLI reply that only lands after a caller timeout, and still releases the slot cleanly (#2276)”. The fixture's three calls took 125, 107 and 105 ms. The third call timed out where success was expected, against its 100 ms caller timeout; the deliberately slow middle reply waits 250 ms.

The exact single-test rerun on the same clean source returned **0**, **1 passed / 4 filtered/skipped**, case duration 303 ms. This is the observed full-suite timing-sensitive failure and isolated pass under box load. No threshold was widened and no source fix was made. The isolated pass does not make the full unit command green and does not establish a deeper scheduler/slot-release root cause. Historical F79 sanitizer and external-pattern failures were not the failures in this run.

## Explicit session-boundary stops

- `pnpm test:integration` (`vz7AVc`) was explicitly stopped with `scripts/run-gate.sh stop --log <receipt-log>` at the one-session coverage boundary. Its final exit was 143, with no final whole-command test totals. This is **Not done**, not a reproduced test failure. Its disposable container was removed.

## Not run here: remaining F79 command inventory

The following named commands have no launched receipt in this task. This preserves F79's broader inventory for the coordinator; native/package evidence belonging to the other half is not inferred here. Agent-runnable commands remain unfinished, even when a related workspace or selector passed.

- `pnpm test:rust-weather`: Not run here; no exit code or test totals.
- `pnpm test:rust-activity`: Not run here; no exit code or test totals.
- `pnpm test:rust-app-runtime-routing`: Not run here; no exit code or test totals.
- `pnpm test:rust-approvals`: Not run here; no exit code or test totals.
- `pnpm test:rust-backtrack`: Not run here; no exit code or test totals.
- `pnpm test:rust-backtrack-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-briefings`: Not run here; no exit code or test totals.
- `pnpm test:rust-briefings-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-briefings-today-proof`: Not run here; no exit code or test totals.
- `pnpm test:rust-browser-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-calendar`: Not run here; no exit code or test totals.
- `pnpm test:rust-calendar-apply-security`: Not run here; no exit code or test totals.
- `pnpm test:rust-calendar-check`: Not run here; no exit code or test totals.
- `pnpm test:rust-calendar-review-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-calendar-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-activity-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-archive-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-attachments-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-bridge`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-bridge-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-followups-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-host`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-saved`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-saved-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-store`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-summary-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-voice`: Not run here; no exit code or test totals.
- `pnpm test:rust-chat-voice-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-click-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-commitments`: Not run here; no exit code or test totals.
- `pnpm test:rust-commitments-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-commitments-screen`: Not run here; no exit code or test totals.
- `pnpm test:rust-connectors-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-digest-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-digest-live-release`: Not run here; no exit code or test totals.
- `pnpm test:rust-email`: Not run here; no exit code or test totals.
- `pnpm test:rust-email-greenmail-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-email-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-export`: Not run here; no exit code or test totals.
- `pnpm test:rust-finance`: Not run here; no exit code or test totals.
- `pnpm test:rust-finance-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-finance-plaid-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-finance-ui`: Not run here; no exit code or test totals.
- `pnpm test:rust-goals`: Not run here; no exit code or test totals.
- `pnpm test:rust-goals-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-heartbeat-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-heartbeat-settings`: Not run here; no exit code or test totals.
- `pnpm test:rust-install-endpoints`: Not run here; no exit code or test totals.
- `pnpm test:rust-integrations-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-job-retention-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-linux-creation`: Not run here; no exit code or test totals.
- `pnpm test:rust-linux-desktop`: Not run here; no exit code or test totals.
- `pnpm test:rust-linux-runtime`: Not run here; no exit code or test totals.
- `pnpm test:rust-meals`: Not run here; no exit code or test totals.
- `pnpm test:rust-meals-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-meetings`: Not run here; no exit code or test totals.
- `pnpm test:rust-meetings-companion`: Not run here; no exit code or test totals.
- `pnpm test:rust-meetings-companion-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-meetings-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-memory-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-module-ai`: Not run here; no exit code or test totals.
- `pnpm test:rust-module-assembly`: Not run here; no exit code or test totals.
- `pnpm test:rust-module-bootstrap`: Not run here; no exit code or test totals.
- `pnpm test:rust-module-host`: Not run here; no exit code or test totals.
- `pnpm test:rust-module-publisher`: Not run here; no exit code or test totals.
- `pnpm test:rust-native-bundle`: Not run here; no exit code or test totals.
- `pnpm test:rust-news-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-news-reader`: Not run here; no exit code or test totals.
- `pnpm test:rust-notes`: Not run here; no exit code or test totals.
- `pnpm test:rust-notes-ingest`: Not run here; no exit code or test totals.
- `pnpm test:rust-notes-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-notifications-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-people-large`: Not run here; no exit code or test totals.
- `pnpm test:rust-people-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-catalog-and-review`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-catalog-screens`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-exit-journey`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-install-requests`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-install-screens`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-lifecycle-api`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-lifecycle-screens`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-local-isolation`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-local-trust`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-module-policy`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-offline-bundle`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-registry-api`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-registry-artifacts`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-revocation-runtime`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-trust-screens`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase6-update-api`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-app-screens`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-backup`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-backup-screens`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-docker-export`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-docker-import`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-import-screen`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-instance-service`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-key-custody`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-linux-packages`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-mac-package`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-os-trust`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-pg-bundle`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-restore`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-update-feed`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-update-rollback`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-update-switch`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase7-windows-package`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-address-takeover`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-export-notes`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-export-screen`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-inventory`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-pending-jobs`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-pending-jobs-controls`: Not run here; no exit code or test totals.
- `pnpm test:rust-phase8-worker-swap`: Not run here; no exit code or test totals.
- `pnpm test:rust-plaid-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-proactive-feedback`: Not run here; no exit code or test totals.
- `pnpm test:rust-proactive-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-proactive-settings`: Not run here; no exit code or test totals.
- `pnpm test:rust-proactive-settings-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-public-web`: Not run here; no exit code or test totals.
- `pnpm test:rust-scratchpad`: Not run here; no exit code or test totals.
- `pnpm test:rust-scratchpad-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-sports`: Not run here; no exit code or test totals.
- `pnpm test:rust-sports-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-standins`: Not run here; no exit code or test totals.
- `pnpm test:rust-suite-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-tasks`: Not run here; no exit code or test totals.
- `pnpm test:rust-tasks-jobs`: Not run here; no exit code or test totals.
- `pnpm test:rust-tasks-privacy`: Not run here; no exit code or test totals.
- `pnpm test:rust-tasks-server`: Not run here; no exit code or test totals.
- `pnpm test:rust-tasks-ui`: Not run here; no exit code or test totals.
- `pnpm test:rust-today-hero-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-weather-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-weather-preferences`: Not run here; no exit code or test totals.
- `pnpm test:rust-web-research`: Not run here; no exit code or test totals.
- `pnpm test:rust-web-research-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-wellness`: Not run here; no exit code or test totals.
- `pnpm test:rust-wellness-live`: Not run here; no exit code or test totals.
- `pnpm test:rust-wellness-ui`: Not run here; no exit code or test totals.

## Not proven

- A fully green foundation/full-unit/broad-integration plus every agent-runnable database/package/selector command on this commit. Every unfinished command or selector remains open.
- Real signed-in accounts, external AI/provider responses, Google/Outlook/mail/calendar/drive journeys, and real financial-provider consent. Local provider fixtures do not qualify those journeys.
- macOS-only `pnpm test:rust-phase7-mac-package`; clean Mac first-open, Keychain, Gatekeeper and firewall prompts.
- VM proofs, Windows/Linux guest runtime qualification, device permission dialogs and physical microphone/camera/audio behavior. No VM or physical device was exercised.
- Browser end-to-end behavior, the actual installed application and CI.

Unstarted Memory and Connectors selectors are Not done at the one-session coverage boundary. Their queue parents were stopped before another launch; current detached gates were allowed to finish. The selector matrix above records only final receipts. All 20 gates have final sentinels and container-removal receipts; exact-name Docker inspection confirmed that none of their disposable containers remained. Task Cargo targets and generated Network fixtures were deleted after the runs. Scoped report validation and fresh review accompany the proof.
