# Phase 8 parity runner

Drives a real packaged Moss server over its own HTTP interface and reports one row per
checklist item. No responses are intercepted or faked.

## Parts

| File                                                   | Job                                                                                                            |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `parity_core.py`                                       | OS-independent rows. Needs only an origin, a CA cert file and an account.                                      |
| `guest_linux.py`                                       | Linux guest driver: install, key store, start the service, run the core.                                       |
| `phase8_parity_linux.py`                               | Host orchestrator for two fresh VMs (`phase8_parity_linux` in the plan).                                       |
| `test_parity.py`                                       | Unit tests with negative controls (`pnpm test:rust-phase8-parity`).                                            |
| `phase8-job-dispositions.json`                         | One row per job kind: Rust counterpart, trigger, planted data, fixture, result.                                |
| `phase8-e8-rulings.json`                               | Ben's E8 drop rulings. The checklist drops a host row only for a ruled drop.                                   |
| `phase8_job_dispositions.py`                           | Fails on an unmapped TypeScript queue or a server kind with no row (`pnpm test:rust-phase8-job-dispositions`). |
| `phase8-job-schedules.json`, `phase8_job_schedules.py` | Port plan 3.3: each TypeScript schedule against its Rust one (`pnpm test:rust-phase8-job-schedules`).          |

Parts 6b (Windows) and 6c (Mac) add their own guest driver and orchestrator and import
`parity_core` unchanged.

## Checklist

The checklist comes from the module manifests and `rust-spike/backup/data/phase8-classification.json`.
A server job kind with no row fails the run. The Linux guest passes the kinds its shipped manifests declare, or a file given with `--server-kinds`. Known gap: the driver does not yet fetch the running server's own kinds (host queues included), so a real run cannot catch a kind added only on the server. The 6e status route supplies that list, and the driver must then pass it. The ported rows only prove the kind is declared, not that the Rust handler does the same work. Rows: sign-in, chat with tools, one read and one
write per module, one row per job kind, backup create and verify, restore on a second machine,
real Today, phone access over sharing.

## Outcomes and exit codes

| Outcome    | Exit |
| ---------- | ---- |
| pass       | 0    |
| fail       | 1    |
| incomplete | 3    |

Fail beats incomplete. A row that never ran is incomplete. Rows that need an outside service
with no fixture are reported incomplete, never faked and never given a created account.

## Run

```
python3 -I rust-spike/cutover/parity/phase8_parity_linux.py --a USER@HOST --b USER@HOST \
  --package-a PKG --package-b PKG --fixture-a BIN --fixture-b BIN --out DIR
```

Run it twice, swapping the machines, for the two Linux pairings. Recovery words travel between
the guests through a pipe and never reach the host disk or the results file.
