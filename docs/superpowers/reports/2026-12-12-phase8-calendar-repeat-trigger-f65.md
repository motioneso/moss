# F65: repeated morning briefings exhaust Calendar's default Wasm fuel

JS-622, 2026-12-12. The fresh repeat-trigger failure is a product bug. Calendar
inherits a ten-million-instruction budget, which is insufficient as automatic
planning reads and extends an existing day plan. Calendar 0.35.2 requests a
bounded 200-million-instruction budget. The historical F27 timeout remains
unattributed; its original failed state is unavailable.

## Reproduction and retained inner cause

Native Calendar auto-plan/execution and Briefings auto-plan/follow-through/morning
tests passed first: **63 tests**. Those test doubles do not consume Wasm fuel.
The actual failure was then reproduced on a disposable copy of the moved F14
installation, using the installed F63 release and local synthetic provider/model
peers. No result row, plan or operation was planted.

| Control                                                                                               | Observed result                                                                                                                                                                       |
| ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Fresh manual morning-briefing baseline, planning and automatic modes enabled                          | Saved briefing and reservation in **6.851 s**, including provider/sync/definition setup                                                                                               |
| Three additional fresh manual definitions, accumulating source events and day-plan state              | First two saved and reserved; third exhausted **four handler attempts**, saved no briefing and reserved nothing. Observation expired at **256.485 s**; **10** model receipts retained |
| Trigger the failed definition again, without adding a source event                                    | Again `failed:4`, saved briefing count `0`                                                                                                                                            |
| Same failed definition and source state, changing only Calendar's effective fuel limit to 200 million | `completed:1`; saved briefing with operation ID `69beeeac-6ecb-4375-a51a-c0c14e604636` in **2.049 s** after enqueue                                                                   |

The repeated-trigger experiment runs through the serial module worker. It is
not a concurrent-worker or load benchmark. The successful budget control edits
only the disposable fixture's activation-catalog manifest; signed package files
and release executable remain exact. It proves the changed execution budget on
the moved installation, **not a normal signed-package upgrade or final-installer
qualification**. The before and after timing boundaries differ; these numbers
are observations, not a speedup measurement.

Before cleanup, retained both the user journal and the application's actual
worker log (`worker-journal.log`, `worker-server.log`, `worker-runner.log`). The
worker reports only `module_worker_pass_failed`; the queue records `handler`.
Neither includes the nested cause. Therefore this run also kept a kernel uprobe
trace of the installed executable, rather than stopping at that generic code.

The probe mapping matches executable SHA-256
`c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64`.
Call entry/return probes identify the active nested components and the first
64 payload bytes. On the repeated failures, the active call stack was:

```text
Briefings job                  component bytes: 2579701
  Calendar API reserveAutoPlan  component bytes: 2049168
    Wasmtime StoreInner::out_of_gas
    Wasmtime runtime trap
Briefings guest error: "Briefings invocation failed" (27 bytes)
```

`inner-errors.trace` retains the raw events; `fuel-stack.json`, `probe-map.json`
and the probe-definition files retain attribution and decoding. Guest error
strings are decoded using their recorded length: a kernel `ustring` alone reads
beyond a Rust string's end. This evidence identifies **instruction exhaustion**,
not a Calendar wall-clock timeout, a one-per-day guard, a model failure, or a
legitimate empty reservation result.

## Code path and fix

- `modules/briefings/src/run_job.rs`: the one-per-local-day guard applies only to
  scheduled fires. These manual triggers mint fresh run IDs. Composition, the
  deadline check and automatic planning precede persistence, explaining the
  missing briefing row after the nested error.
- `modules/calendar/src/auto_plan.rs`: reservation reads the day's plan, matches
  source events, appends fresh blocks and reserves an apply batch. Different
  manual definitions produce different stable block IDs, so earlier blocks
  remain in the plan. Reading/serializing that state increases Wasm work.
- `rust-spike/module-host/src/runtime.rs`: absent `fuelLimit` uses **10,000,000**
  fuel. This is distinct from `callLimitMs`. Nested host failures become generic
  public errors, and Briefings maps its failure to `Briefings invocation failed`.
- `modules/calendar/moss.module.json` previously requested a thirty-second call
  budget but no fuel budget. Calendar **0.35.2** now requests **200,000,000** fuel,
  matching Briefings' existing request and below the installed shell's default
  **250,000,000** ceiling. Memory, wall-clock and administrator ceiling settings
  still bound execution. This is a finite capacity fix, not a claim that
  arbitrarily large plans are now supported.

The owning manifest's app-map feature and package changelog describe repeated
manual planning. No migration, database authorization or provider-write policy
changes.

`modules/calendar/host/tests/repeat_budget.rs` runs freshly built Calendar Wasm
through the real module host, with the production fuel ceiling and an in-memory
typed-query port. Six manual-definition calls each add six automatic blocks to
one day plan. It checks six reservations and 36 retained blocks. Before the fix,
the shipped-manifest test failed with:

```text
repeated_manual_briefings_reserve_with_the_shipped_calendar_budget ... FAILED
Caused by:
    wasm trap: all fuel consumed by WebAssembly
test result: FAILED. 1 passed; 1 failed
```

After the manifest change it passes, and the old-default negative control still
exhausts fuel. The standard Calendar check script includes both tests. This
stand-in does not prove database isolation or provider writes; the moved-fixture
control exercises the real worker, nested installed modules and persisted
reservation.

## Checks and evidence

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- Locked/offline Rust 1.95.0 native Calendar and Briefings suites: **63 passed**.
- Real Calendar Wasm budget regression: **2 passed**, including the old-budget
  negative control, which requires the first call to succeed before a later call
  exhausts fuel; retained failing-before output as above.
- Calendar host crate, `--lib --tests`: **6 passed, 7 ignored**. Database suites
  are explicitly gated and were not enabled. Its package test used the unchanged
  UI assets retained from the installed fixture and the freshly built core.
- `pnpm test:unit tests/unit/app-map-integrity.test.ts`: **23 passed**.
- Rust formatting scoped to the changed file, shell syntax and `git diff --check`.

Run the Wasm regression from `~/Jarv1s` with a task-owned `CARGO_TARGET_DIR`,
`RUSTUP_HOME` pointing at the full 1.95.0 toolchain, and `CALENDAR_CORE_WASM`
pointing at the release Calendar core built with the shared-memory linker flags
in `modules/calendar/tools/check.sh`. Then run:

```sh
nice -n 10 cargo +1.95.0 test --locked --offline \
  --manifest-path modules/calendar/host/Cargo.toml -j 4 \
  --test repeat_budget -- --test-threads=1
```

Private task scratch `js-f65` retains reproduction adapters, baseline/repeated
run and queue JSON, model receipts, worker logs, raw trace, mapping and command
logs. The fixture needs the retained F14 disks and private adapters; this report
is not a standalone fixture kit. Raw private evidence is excluded from commits.

## Disposition and not proven

The fresh F63 repeat-trigger inner cause is established and fixed in the package
manifest, with a failing-before/passing-after Wasm test and a successful budget
control on the moved fixture. **Keep the ledger's historical exact-cause row
open and its counts unchanged.** Original F27's `briefing reserved no plan`
exception was its 240-second observation deadline, not a recorded inner timeout.
Fuel exhaustion is compatible with that symptom, but the missing original
run/queue/plan state prevents attributing it to this cause. F63's deliberately
slow-model control is a separate injected condition, not evidence of fuel
exhaustion in F27.

Not proven:

- Original F27's exact cause or the artificially slow model's inner failure.
- Normal signed-package upgrade, newly built installer, other operating systems,
  physical second device or real provider/model services.
- Unlimited plan capacity or a performance improvement; other ledger rows are
  outside this task.

No production service or live development database was used. Both copied disks
passed image checks before boot; originals were never booted. The single owned
server guest kept its management MAC, synchronized clock, outbound seal,
preloaded Docker images and offline mode. A twelve-GiB memory guard ran.

The task peers and installed service were stopped, task probes removed, the owned
guest shut down and both claimed host ports released. `cleanup-result.json`
records these checks. Copied disks, guest key and build targets are removed after
review; retained evidence is not part of the commit.
