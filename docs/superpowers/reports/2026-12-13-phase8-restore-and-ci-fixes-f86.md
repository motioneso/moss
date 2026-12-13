# Phase 8 F86: restore and CI failure triage (JS-650)

**Partial delivery:** fixes the backup unit-test portability mistakes and the stale
Windows private-directory mutation controls. The restored Tasks failure remains
unisolated and unfixed. No fresh Windows installer or VM qualification is claimed.
The 177-row ledger and its Windows qualification text are unchanged.

## Original restore and backup-screen jobs

Read the failed-step logs with:

```sh
gh run view 49114293260 --log-failed
gh run view 49114293236 --log-failed
```

Both workflows fail at **Archive, ledger and retention unit tests**, before the
restore or backup-screen journeys execute. Their failures have the same causes:

| Failure                                                              | Classification and cause                                                                                                                                                                                                    | Change                                                                                                                                                                                                                                                                                       |
| -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| macOS and Windows: `a_69_mib_json_file_audits_in_bounded_memory`     | **Test bug.** `peak_kib` unconditionally opens Linux's `/proc/self/status`. The child panics with `NotFound`; the parent reports the child's failure. This is not a failed credential audit or evidence of a runner change. | Compile the `/proc` probe, its constant and the isolated memory test only on Linux. Keep the portable streaming/whole-document comparison and large-file credential audit on every OS. The latter still checks readable credentials, foreign-key refusal, non-JSON input and non-JSON files. |
| Windows: `collisions_and_overlong_names_are_refused_before_the_stop` | **Test bug.** The fixture has 200 `é` characters: 400 UTF-8 bytes, but only 200 UTF-16 units. The product correctly accepts it on Windows, whose component limit is 255 UTF-16 units.                                       | Use 256 `é` characters for the overlong fixture. Explicitly check that the original 200-character name is accepted on Windows and refused on Unix.                                                                                                                                           |
| Windows: `names_the_target_cannot_hold_are_listed_with_a_reason`     | **Test bug.** The same 200-character fixture incorrectly expects one unportable filename on Windows.                                                                                                                        | Use 256 `é` characters, which exceed both platforms' limits, and retain the named-file and reason assertions.                                                                                                                                                                                |

Filename validation and credential-audit implementation are unchanged. The Linux
memory-growth threshold remains 16 MiB; this change does not substitute a larger
threshold. Peak-memory growth on macOS and Windows is not measured by this test.

## Original Windows lifecycle-lock job

```sh
gh run view 49114293097 --log-failed
```

**Test bug in the mutation driver**, not an observed security regression or an
identified runner change. The apparent rename and ACL test failures are intended
negative controls: the driver temporarily removes a protection, builds the mutant,
and calls `windows-child.ps1 -ExpectFailure`. The log explicitly confirms
`Negative control: expected failure observed.` after each of those test failures.
The hard-link control likewise fails as intended.

The actual step failure is then:

```text
windows-private-negative.ps1:25
Mutation target changed; update the negative control
```

The two ancestor sharing mutations still search for
`.share_mode(FILE_SHARE_READ)`. The current directory implementation passes that
policy through `open_pinned(path, FILE_SHARE_READ, 0)` and applies it using
`.share_mode(share)`. Update the mutations to change the ancestor call's sharing
argument, separately adding write sharing or delete sharing. The rejection tests,
private ACL rules, directory access rights and production code are unchanged.
Enable `workflow_dispatch` on the lifecycle-lock workflow so this branch can run
the requested targeted proof.

A host preflight using the same literal source-target lookup found **9/11** targets
before the fix (both old sharing targets missing) and **11/11** after it. This
preflight proves only that mutation targets exist, not that mutants compile or
that native Windows handle behavior is correct.

The first rerun, [49121168700](https://github.com/motioneso/moss/actions/runs/49121168700),
then exercised the repaired ancestor mutations and confirmed **10 expected test
failures**, including the write-sharing and delete-sharing controls. It exposed a
second **test bug** in the last state-file mutation: replacing every
`Err(error) => return Err(error),` also changes the newer `read_bounded` match,
whose success arm returns a `File`. The replacement returns `()`, so the mutant
cannot compile. The driver correctly refuses to count a build failure as a
successful negative control.

Narrow the last mutation to the unique `match open_file(&target) {` in
`replace_file`, mapping its errors to `NotFound`. That deliberately bypasses the
target-validation refusal while preserving the unrelated bounded-read match.
The original state mutation matches two locations; the corrected one matches
exactly one. Production error handling and rejection tests are unchanged.

## Restored Tasks: not done

[F80](2026-12-12-phase8-windows-full-qualification-f80.md#sequential-clean-copy-restore-and-failed-tasks-readback)
records a restored original owner and Scratchpad read succeeding, while Tasks
returns HTTP 400 with an empty body. It also explicitly lacks a Tasks read
immediately before backup after all source fixture work. Earlier source Tasks and
Wellness requests returned HTTP 400 in a dedicated job run, then passed on repeat;
those observations do not identify the later restored failure's cause.

The current server code in `rust-spike/shell/app/src/modules.rs`, `dispatch`, maps
an installer dispatch error **or a blocking-task join error** to an empty HTTP 400.
Its other empty-400 branch rejects a non-UTF-8 request body. Consequently the
retained HTTP response alone cannot distinguish a module availability or package
integrity error, a guest failure, or another dispatch error. This inspection does
not establish which one happened in F80. No speculative product change is made.

Next work must obtain a matched Tasks request immediately before backup and after
restore, isolate the failing dispatch stage with private diagnostics that do not
expose request contents or backend credentials, reproduce that cause on the host,
and then confirm its fix through a newly built native Windows installer. Do not
credit the CI unit-test fixes below as restored Tasks qualification.

## Checks and dispatched runs

All Cargo commands use a task-owned `CARGO_TARGET_DIR` under task scratch,
`RUSTUP_HOME=$HOME/.rustup`, Rust 1.95.0, `nice -n 10` and `-j 4`. The granted
compile-slot exception was used with sufficient available memory.

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- `cargo +1.95.0 test --locked --manifest-path rust-spike/Cargo.toml -p moss-backup --lib -j 4 -- --test-threads=1`: **65 passed, 2 ignored**. The ignored cases require a separately supplied disposable database or a real VM fence receipt and were not run.
- Changed Rust files: `rustfmt --edition 2021 --check` from the full 1.95.0 toolchain: **pass**.
- `git diff --check`: **pass**.
- `cargo +1.95.0 test --locked --manifest-path rust-spike/Cargo.toml -p portability --lib -j 4 -- --test-threads=1`: **6 passed** on Linux.
- Strict Clippy for both `moss-backup` and `portability`, with `--all-targets -j 4 -- -D warnings`: **pass**.
- `pnpm exec vitest run tests/unit/ci-phase-deadlines.test.ts`: **48 passed**.
- Prettier on the changed workflow and this report: **pass**.

Dispatched these workflows on the branch containing the fixes:

- [Restore run 49121163414](https://github.com/motioneso/moss/actions/runs/49121163414).
- [Backup-screen run 49121166202](https://github.com/motioneso/moss/actions/runs/49121166202).
- [First lifecycle-lock run 49121168700](https://github.com/motioneso/moss/actions/runs/49121168700), which exposed the final mutation build bug.
- [Corrected lifecycle-lock run 49121906680](https://github.com/motioneso/moss/actions/runs/49121906680), dispatched on `e254da5784e4e5d46aa194c3fa620689901d165e`; pending at this report's observation.

The first lifecycle-lock run **failed on Windows** at the final mutation's build,
as described above; its Linux and macOS jobs passed. Restore and backup-screen
runs were still provisioning or building dependencies at the recorded observation.
A dispatch or an in-progress step is not a pass. Full CI completion is not this
partial delivery's gate, as directed in the task brief.

## Not proven

- Cause or fix for restored Tasks; matched immediate pre-backup and post-restore reads.
- Fresh installer build and native Windows restored Tasks UI/readback.
- Successful full Windows qualification on one build; no ledger status or count changed.
- New macOS/Windows execution of the corrected backup tests until the named run reports their result.
- Native execution of all 11 corrected Windows mutation controls until the named run reports their result.
- End-to-end restore and backup screens on macOS or Windows from this branch.
- Peak-memory bounds on macOS or Windows, and the ignored database-backed/session and VM-fence backup tests.

No VM, browser or development server was started for this partial delivery.
