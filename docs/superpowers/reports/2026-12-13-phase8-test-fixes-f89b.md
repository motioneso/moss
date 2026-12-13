# F89b: F85 compile and fixture repairs

JS-656, 2026-12-13. **Partial completion under the brief's one-session exception.**
This report separates repaired fixtures from completed proof. It does not close the full-suite
ledger, qualify an installation, or authorize a production move. No security or privacy assertion
is relaxed. Changes are test setup, gate tooling and equivalent Meetings lint cleanup; no app-map surface changes.

## Failure inventory

| F85 failure                                                             | Classification and cause                                                                                                                                          | Change and current proof                                                                                                                                                                        |
| ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F85b lifecycle API: revision 5 versus 3                                 | **Undetermined.** The reported value mismatch does not establish whether catalog work raced the fixture or an invalid lifecycle request changed state.            | Not fixed; full lifecycle rerun remains Not done. The revision assertion stays intact.                                                                                                          |
| F85b worker swap                                                        | **Gate script.** The worker route moved from `main.rs` to `shell_routes.rs`.                                                                                      | Point the mutation at the owning router. Save and restore the exact original bytes instead of checking a file out of Git. Named gate proof remains pending.                                     |
| F85b pending-job controls                                               | **Gate script.** The job SELECT gained joins; the original tail no longer matches. Receipt matching also now appears twice.                                       | Select the current ORDER BY tail and the specific completion-receipt predicate. All nine mutation anchors match exactly once. This is preflight proof, not nine caught controls.                |
| F85b offline bundle control 2                                           | **Gate script.** Review and install now share the signature expression, so the old mutation is ambiguous. Later admin/name/guest-validation anchors also drifted. | Scope signature, admin and name mutations to installation; follow the moved parallel component validation. All thirteen Rust mutation anchors match once. Full refusal controls remain pending. |
| F85b import screen                                                      | **Undetermined.** Its reported failure is source export before any browser checkpoint.                                                                            | Not fixed; no new rendered-screen proof.                                                                                                                                                        |
| F85b pending-jobs release exit 101                                      | **Gate script.** The restore fixture applies only queue migration 0001, while enqueue now writes retention and expiry columns added later.                        | Apply every numbered queue migration in order. Before run reproduces the exact release failure; corrected full command passes through worker execution and cleanup.                             |
| F85b Docker import                                                      | **Undetermined.** Source export did not succeed; the prior runner deliberately withheld private subprocess output.                                                | Not fixed. No diagnostic containing credentials or recovery words was opened.                                                                                                                   |
| F85d proactive-feedback, proactive-settings, meetings-companion compile | **Gate setup.** The F85d report identified standalone workspace and downstream host artifacts colliding in one target.                                            | Put standalone usefulness rules and their Wasm artifact in a child target before building the host. Clean targets are used here. Named gate proof remains pending.                              |
| F85d meetings-companion-server install                                  | **Stale fixture.** Empty dependency stand-ins inherit Meetings' finished-job retention entries despite removing its jobs.                                         | Clear `jobRetentions` with `jobs`, validate stand-in manifests before packing, and exercise all four dependency manifests in a regression test.                                                 |
| F85d proactive-settings-server                                          | **Stale test.** Automatic email alerts have their own enabled-by-default switch, so the initial schedule count includes email.                                    | Count Tasks schedules by payload source and separately assert the email schedule exists. Keep account isolation, validation, rate limits and task on/off checks. Live proof remains pending.    |
| F85f People host JSON compile                                           | **Stale fixture dependencies.** Shared test support imports `sha2`, but the downstream binary did not declare it.                                                 | Declare the already-locked dependency. Native compilation and the actual binary pass: 283 numeric vectors and three malformed/out-of-range bodies.                                              |
| F85f Sports host compile                                                | **Stale test layout.** Cargo discovers `tests/chat.rs` as a separate crate although it imports the installed-test parent.                                         | Move the child to `tests/support/chat.rs` and retain its include from `installed.rs`. The original chat assertions remain.                                                                      |
| F85f People UI executor panic                                           | **Stale test setup.** Rendering the reactive component requires an initialized executor; HTML output also needs SSR.                                              | Initialize the native test executor and enable SSR in dev dependencies. Native tests and strict Clippy pass.                                                                                    |
| F85h commitments-live and commitments-screen sharing 409                | **Gate setup, not a demonstrated product defect.** Declined OS authorization must keep sharing off.                                                               | The shared fixture helper uses the existing debug-only approval seam and a task-owned fake ufw on local Linux; CI retains real firewall operations. Full live/screen proof remains pending.     |
| F85g calendar-server sharing 409                                        | **Same gate setup cause as Commitments.**                                                                                                                         | Uses the same shared helper fix. The production sharing route and ownership/read-back checks are unchanged. Full named gate proof remains pending.                                              |
| F85g calendar-review-live connection refused                            | **Stale fixture.** Writing a saved sharing flag cannot authorize a public listener.                                                                               | Start on loopback, then enable sharing through the owner's authenticated network route; supply the shared local firewall fixture to the Connectors host. No browser proof yet.                  |
| F85g chat-bridge runner-home unit test                                  | **Stale fixture.** Its data-root overlap assertion assumes the checkout lies below the current HOME.                                                              | Create the test data root under HOME explicitly. The same exact test fails before and passes after with a HOME outside the checkout; full agents native tests and strict Clippy pass.           |

## Isolation and commands

Work stays in the task worktree. `$F89B_SCRATCH` denotes the assigned scratch folder; all Cargo
artifacts, cache copies, temporary files and proof files live there. Cargo admission checks at
most two other exact Cargo processes and at least 12 GiB available, then runs nice 10 with four
jobs. The full 1.95.0 toolchain supplies format and Clippy. No VM is started. Production, its
containers/volumes and the live development database are not touched.

Database commands use `.claude/skills/verify-gate/SKILL.md` and fresh disposable containers through
`scripts/run-gate.sh start --no-sweep --gate <selection>` plus sentinel-based `wait --follow`.
A successful compile is not counted as a live gate pass. Component targets are separate from hosts.

| Command                                                                                                                                                                                      | Result from this work                                                                             |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `pnpm install --frozen-lockfile --offline`                                                                                                                                                   | Pass; existing lockfile dependencies only.                                                        |
| `pnpm build:app-map`                                                                                                                                                                         | Pass.                                                                                             |
| `pnpm test:rust-phase8-rehearsal-unit`                                                                                                                                                       | Pass: 78 tests.                                                                                   |
| `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/agents/Cargo.toml`                                                                                                         | Pass: 59 tests across library/integration binaries; no failures.                                  |
| `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/agents/Cargo.toml --all-targets -- -D warnings`                                                                          | Pass.                                                                                             |
| `cargo +1.95.0 test --locked --offline --manifest-path modules/people/ui/Cargo.toml`                                                                                                         | Pass: two tests.                                                                                  |
| `cargo +1.95.0 clippy --locked --offline --manifest-path modules/people/ui/Cargo.toml --all-targets -- -D warnings`                                                                          | Pass.                                                                                             |
| `cargo +1.95.0 test --offline --manifest-path modules/people/tools/host-json/Cargo.toml`                                                                                                     | Pass; binary test harness compiles, zero unit cases.                                              |
| `cargo +1.95.0 run --locked --offline --manifest-path modules/people/tools/host-json/Cargo.toml`                                                                                             | Pass: 283 numeric vectors and three refusal bodies through real installed dispatch.               |
| `pnpm test:rust-phase8-pending-jobs` before repair                                                                                                                                           | Fail, exit 1: same release operation exit 101 after mapping assertions. Receipt `HJP4fb`.         |
| `pnpm test:rust-phase8-pending-jobs` after repair                                                                                                                                            | Pass, exit 0: import, activation, real worker and cleanup; receipt `QxW7dm`.                      |
| `cargo +1.95.0 test --locked --offline --manifest-path rust-spike/module-host/Cargo.toml --no-run`                                                                                           | Pass: every native test target compiles, including proactive cards and the named server fixtures. |
| `cargo +1.95.0 clippy --locked --offline --manifest-path rust-spike/module-host/Cargo.toml --all-targets -- -D warnings`                                                                     | Pass.                                                                                             |
| `cargo +1.95.0 clippy --locked --offline --manifest-path modules/people/tools/host-json/Cargo.toml --all-targets -- -D warnings`                                                             | Pass.                                                                                             |
| `cargo +1.95.0 clippy --locked --offline --manifest-path modules/sports/host/Cargo.toml --all-targets -- -D warnings`                                                                        | Pass.                                                                                             |
| `cargo +1.95.0 clippy --locked --offline --keep-going --manifest-path modules/meetings/host/Cargo.toml --all-targets -- -D warnings`                                                         | Pass after equivalent library/test lint cleanup.                                                  |
| `MEETINGS_COMPONENT_WASM=$F89B_SCRATCH/artifacts/meetings.wasm cargo +1.95.0 test --locked --offline --manifest-path modules/meetings/host/Cargo.toml`                                       | Pass after lint cleanup: eight native tests; 53 database/server tests stay ignored and unproven.  |
| `SPORTS_COMPONENT_WASM=$F89B_SCRATCH/artifacts/sports.wasm $CARGO_TARGET_DIR/debug/deps/package-75afcc41fff9421e --test-threads=1`                                                           | Pass: seven package tests, including real host dispatch.                                          |
| `MEETINGS_COMPONENT_WASM=$F89B_SCRATCH/artifacts/meetings.wasm $CARGO_TARGET_DIR/debug/deps/package-c6fe91165e697995 --test-threads=1`                                                       | Pass: eight package tests, including all four dependency stand-ins.                               |
| `cargo +1.95.0 test --locked --offline --manifest-path modules/meetings/host/Cargo.toml --test package dependency_stand_ins_declare_only_their_own_jobs_and_retention -- --exact`            | Pass: all four dependency stand-ins validate.                                                     |
| `pnpm exec eslint rust-spike/module-host/tools/firewall-approval.ts modules/connectors/tools/live-gate.ts`                                                                                   | Pass.                                                                                             |
| `pnpm exec tsc --ignoreConfig --types node --noEmit --strict --skipLibCheck --module NodeNext --moduleResolution NodeNext --target ES2022 rust-spike/module-host/tools/firewall-approval.ts` | Pass.                                                                                             |

The corrected pending-jobs run used a fresh disposable database and ended with `### FINAL rc=0`
(receipt `QxW7dm`). It proved one record per source job/schedule, no retained history payload,
no work before activation, exactly-once release/execution, and removal of disposable resources.
The earlier receipt `HJP4fb` ended with `### FINAL rc=1` at the reported release operation.

The report is intentionally partial. Full module-host native execution and the named gates not
listed as passing remain unproven; compiling their targets is not execution proof.
Sports package execution with its built component passes all seven tests. Meetings package
execution with its built component passes all eight tests. These direct test executables came
from this work's task target; they are separate from the ignored installed/server gates.

Meetings strict Clippy initially found nine library lints (eight needless borrows and one
needless `Ok(...?)`), then unused shared support and two leftover test expressions. The fix
removes only equivalent wrappers/borrows, calls the existing registry helper explicitly,
uses a literal SQL query and drops the earlier duplicate, unused normalization closure.
The later normalization closure and every replay/privacy assertion remain. Strict all-target
Clippy now passes; an existing Memory dependency dead-field warning remains outside this crate.

## Not proven / Not done

- Lifecycle revision mismatch, Docker source export/import and import-screen root causes remain unresolved.
- Named gate reruns not explicitly recorded as passing above are not qualified, including the full chat bridge, worker swap, offline-bundle controls, pending controls, proactive/Meetings server paths and Calendar/Commitments browser paths.
- The local fake firewall exercises fixture wiring; it does not prove OS authorization, a real firewall change, installer behavior or release-build firewall behavior.
- No real provider/account, Mac, Windows, VM, physical device or GitHub CI qualification is claimed.

## Independent review

Round 1 reviewed committed `52155c3ea` with a fresh Claude Sonnet 5.5 session, read-only.
No blocker or major was found. Syntax and anchor checks were independently confirmed; native,
Clippy and live results were supplied by the author and not rerun by the reviewer.

The one minor observation suggested a direct Connectors public-host run could miss the seam.
No change was made: `connectors_server.rs` derives its public origin solely from
`MOSS_CALENDAR_PUBLIC_HOST`, and `live-gate.ts` supplies the seam whenever that same variable
is nonempty. An absent variable leaves the fixture on loopback. The final review follows the
completed proof inventory.

The private firewall fixture was exercised without an OS firewall: it refuses calls outside the
gate marker, creates a unique directory for each caller, round-trips only its own rule, refuses
ports outside the development range and non-Moss comments, and removes only its private record.
A scratch executable dispatching the unchanged `moss_network::firewall::command` then passed
against that manager: missing-marker refusal, add/read-back, changed-marker check refusal,
byte-for-byte preservation of a foreign rule during cleanup, removal of its own rule, and
post-removal check refusal. The first proof mistakenly expected foreign-rule cleanup to return
an error; the existing contract returns success without deleting anything. The corrected proof
asserts preservation, without changing product code. The full sharing-route/browser gates remain
unproven. No real OS firewall command ran.
