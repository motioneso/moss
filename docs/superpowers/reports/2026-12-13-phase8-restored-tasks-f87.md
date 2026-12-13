# Phase 8 F87: Tasks fuel diagnosis and package fix (JS-651)

**Partial delivery.** Linux reproduces the empty Tasks HTTP 400 before any
backup. The compiled component identifies fuel exhaustion, and Tasks 0.1.11
declares the missing execution budget. This does **not** yet establish the cause
of F80's particular Windows failure or qualify native Windows restore.

The Windows installer build was dispatched on this branch at product commit
`d676cc26ff68fa7bd4557f07dba2c0c398f5c3d3`:
[Rust phase7_windows_package, run 49124533261](https://github.com/motioneso/moss/actions/runs/49124533261).
Native Windows restored Tasks readback is **not done** in this delivery. The
ledger and runbook counts remain unchanged: **177 tracked, 143 closed, 4 not
needed, 30 open**; Windows **38 tracked, 32 closed, 6 open**.

## Host reproduction

All data was generated in a disposable account and database under the task's
scratch folder. No shared development database, production service or VM was
used. Reads used the signed-in native server route `GET /api/m/tasks/tasks`.

First, one saved task was read immediately before backup and after the real
backup engine restored to a different instance directory. Both reads returned
HTTP 200 and exactly the same 495 bytes, including the saved task identifier and
title. Before starting the restored server, the source module directory was
renamed out of the way. This excluded accidental reuse of the source package
files in that fixture.

A separate fresh instance then added ordinary tasks through the same route:

| Saved tasks | HTTP status | Response bytes | Read duration |
| ----------- | ----------- | -------------- | ------------- |
| 1           | 200         | 495            | 35 ms         |
| 5           | 200         | 2,431          | 36 ms         |
| 10          | 200         | 4,851          | 39 ms         |
| 20          | 200         | 9,701          | 43 ms         |
| 40          | 400         | 0              | 61 ms         |

Two immediate repeats at forty tasks also returned HTTP 400 with zero bytes.
No backup or restore had happened. Forty is a demonstrated failing fixture,
not a universal threshold: task contents and tags also consume fuel.

A third fresh instance repeated forty ordinary task creates and the empty HTTP 400. As a diagnostic control, only the installed Tasks manifest's `fuelLimit`
in that disposable catalog was set to 200,000,000. The very next read returned
HTTP 200 with all forty tasks and 19,481 bytes. No guest code, task rows,
installed files, paths or host limits changed for that control.

The successful read was immediately followed by backup. The real restore engine
then authenticated the archive, restored and checked the database/files, saved
the restored key and activated a new instance. With the source module directory
renamed out of reach, the same owner read the restored Tasks route: HTTP 200,
19,481 bytes, **byte-identical to the immediate pre-backup read**.

```text
BEFORE BUDGET CONTROL: Tasks HTTP 400 bytes 0 tasks 40
AFTER BUDGET CONTROL, IMMEDIATE BEFORE BACKUP: Tasks HTTP 200 bytes 19481 tasks 40
restore engine completed
AFTER RESTORE: Tasks HTTP 200 bytes 19481 saved title found True
MATCHED TASKS RESTORE PASS
```

This is a real server/backup-engine experiment with a **catalog-only diagnostic
budget override**, not proof of installing or upgrading the signed 0.1.11
package. The package declaration is separately covered by the component and
archive tests. The first forty-task restore attempt was refused before staging
because this harness reused a key-store destination name from the one-task run;
a fresh private keyring allowed the completed run above. That setup failure is
not credited as a Tasks defect or a restore pass.

## Confirmed host cause

Tasks 0.1.10 omitted `fuelLimit` from its manifest. The default host budget is
10,000,000 units (`rust-spike/module-host/src/runtime.rs`, `Limits::default`).
The native server permits manifest requests up to 250,000,000 units
(`rust-spike/shell/app/src/modules.rs`, `DEFAULT_FUEL_CEILING`). Most shipped
data-heavy modules already request 200,000,000 units; Tasks did not.

The regression test runs the actual release-built Tasks Wasm component through
the real metered `Host`, using forty complete saved-task rows and a fixture
implementation of the database/time ports. It does not substitute the native
Tasks handler. Before the declaration was added, the read failed with:

```text
wasm trap: all fuel consumed by WebAssembly
test saved_task_list_fits_the_default_component_budget ... FAILED
test result: FAILED. 0 passed; 1 failed
```

The installed invocation propagates the host error. Server `dispatch` maps that
error to an empty HTTP 400, matching the real HTTP reproduction. The measured
61 ms failure is also consistent with fuel exhaustion rather than the
five-second default call deadline. No request contents or raw server errors
were added to product logs.

This explains a reproducible host failure with F80's symptom. F80 has neither a
matched final source read nor a captured trap, so the evidence cannot establish
that its particular restored Windows instance failed for this same reason.

## Fix and regression control

Tasks **0.1.11** requests **200,000,000** fuel units, matching the existing
data-heavy package convention. The global host default, ceiling, memory limit,
deadline, permission checks and backup format are unchanged. The owning app-map
feature and package changelog describe the change and the older-backup caveat.

The new test, `saved_task_list_fits_the_declared_component_budget`, reads all
forty tasks successfully with the current manifest. It then removes only the
fuel declaration and requires the same component and rows to fail with the
fuel-consumed trap. An earlier version of this test (named
`saved_task_list_fits_the_default_component_budget` in the captured red run) was
observed failing before the fix. The final test passes with the declaration and
requires the removal control to trap. This is a bounded capacity regression, not a promise of unlimited
task-list size.

**Existing backups retain the installed package version.** Bundle bootstrap
explicitly does not replace an already installed module. Restoring an older
backup therefore does not itself upgrade Tasks to 0.1.11; that package needs an
update to receive the new budget. An automatic old-backup repair is not claimed.

## Files, keys and paths investigated

- The instance backup includes the module directory, verified package blobs,
  installed component and module settings. Runtime host/model lock files are
  deliberately omitted by `instance_files`.
- Invocation reads the trusted package by digest and compares every installed
  file with its authenticated package bytes. Installed module paths are derived
  from the current module root and version.
- The compiled-code cache authenticates its contents with an instance key and
  engine compatibility identity. A cache miss or failed authentication rebuilds
  from verified Wasm; a copied compiled cache is not required for correct reads.
- Restore rebinds database connections and restores credential custody. The
  native restore flow also rebases module data and notes paths. The host engine
  probe supplied those two path changes in its prepare callback and regenerated
  its disposable TLS/listener configuration; it did not exercise the native
  desktop restore window.

The one-task readback demonstrates usable restored package files and keys for
that Linux fixture. It does not prove Windows path handling or every module's
external files. F80's missing external test-only mail CA remains a separate
fixture dependency described in F80.

## Checks

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- `pnpm exec vitest run tests/unit/app-map-integrity.test.ts`: **23 passed**.
- Tasks tools native tests `component`, `metadata`, `screen`, `tool_services`:
  **7 passed**, including the real Wasm fuel negative control.
- Tasks tools strict Clippy, `--all-targets -- -D warnings`: **pass**.
- Rust 1.95.0 formatting check of the changed Rust test and `git diff --check`:
  **pass**.

Only the Tasks tools crate has Rust source changes. Its component input was
built from this checkout with Rust 1.95.0 for `wasm32-unknown-unknown` in release
mode and wrapped with the existing Tasks component encoder. Task core Wasm
source is unchanged by the fix; the changed package manifest supplies its budget.

To repeat the component checks from a checkout containing this change, set
`RUSTUP_HOME` explicitly and use task-owned targets. Respect the compile slot
before each command:

```sh
export RUSTUP_HOME="$HOME/.rustup"
export F87_SCRATCH=/mnt/unity-nvme2/work/moss/js-f87
export CARGO_TARGET_DIR="$F87_SCRATCH/target-guest"
nice -n 10 cargo +1.95.0 build --locked --offline --manifest-path modules/tasks/src/Cargo.toml --target wasm32-unknown-unknown --release -j 4
export CARGO_TARGET_DIR="$F87_SCRATCH/target-guest/component-encoder"
nice -n 10 cargo +1.95.0 run --locked --offline --manifest-path modules/tasks/bindings/Cargo.toml --bin tasks-component -j 4 -- "$F87_SCRATCH/target-guest/wasm32-unknown-unknown/release/moss_tasks_module.wasm" "$F87_SCRATCH/tasks.wasm"
export TASKS_COMPONENT="$F87_SCRATCH/tasks.wasm"
export CARGO_TARGET_DIR="$F87_SCRATCH/target-tools"
nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path modules/tasks/tools/Cargo.toml --test component --test metadata --test screen --test tool_services -j 4
nice -n 10 cargo +1.95.0 clippy --locked --offline --manifest-path modules/tasks/tools/Cargo.toml --all-targets -j 4 -- -D warnings
```

## Not proven / not done

- Native Windows Tasks readback immediately before backup and after restore on
  the workflow-built installer, including the actual restored Tasks screen.
- Attribution of F80's specific HTTP 400 to fuel exhaustion.
- Updating an older restored Tasks package through the supported update flow.
- A newly built, same-commit native Linux installer. HTTP probes reused the
  retained F77 Linux runtime at `b55775175152d6f710dbcb24ff1662336f03ea0a`.
  Its Tasks, shell app and module-host sources match the task base, but other
  transitive sources differ. Backup/custody tools and the component checks were
  built from this task's checkout.
- Full Tasks database parity/privacy gates, very large or richly tagged lists,
  the complete Windows matrix, physical hardware or real providers.
- Closure of the fresh full Windows qualification row or runbook row 5.

Recommended next: finish the linked native installer build, use F80's clean-copy
restore recipe with Tasks 0.1.11 and at least forty saved tasks, and record the
matched reads and actual Tasks screen. Separately verify the package update path
for a backup carrying 0.1.10. Keep the existing qualification counts until the
native proof passes.
