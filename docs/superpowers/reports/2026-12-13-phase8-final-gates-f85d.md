# F85d: pinned named module gate receipts

JS-647, 2026-12-13. **In progress; this checkpoint does not establish the full static/live-database qualification.** No ledger or runbook is changed.

## Source and isolation

- Test source: **`1cf8ea244f44a3030577b05e41d8904fae4b3c27`**. A clean `git archive` snapshot with its own Git index runs under the task-assigned scratch folder. The report is committed separately in the owning task worktree, whose starting commit is `29d171bd1dc01a579a38c61df1b981ca1b92229a`. No product source is changed.
- `$F85D_SCRATCH` means the task-assigned scratch folder. Every database command uses the repository `verify-gate` skill, a fresh disposable pgvector server, and the gate sentinel for its verdict. Production and live development databases are excluded.
- Task-owned Cargo home, host and guest targets; Rust 1.95.0; locked offline dependencies; nice 10; four build jobs; one test thread. A renamed admission wrapper requires at most two other exact Cargo processes and at least 12 GiB available. No two heavy compiles from this shard run together.
- The guest target uses an existing Rust 1.95.0 home with `wasm32-wasip2`; no toolchain or third-party tool was installed. PostgreSQL fixtures use a task-owned copy of an existing staged bundle.

## Completed setup

| Command | Exit | Result |
| --- | --- | --- |
| `pnpm install --frozen-lockfile --offline` | 0 | Existing lockfile dependencies only |
| `pnpm build:app-map` | 0 | Built before database gates |
| `pnpm test:rust-phase8-rehearsal-unit` | 0 | 78 tests passed |

## Command receipts

The assigned inventory is still running. Final command exits, printed totals, isolated reruns, skipped commands and Not run commands will replace this checkpoint before review. No incomplete command is claimed green.
