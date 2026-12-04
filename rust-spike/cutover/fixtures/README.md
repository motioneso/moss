# Phase 8 fixtures (part 6h)

A local model server and a push test peer for the fresh-install VMs. Part 7 reuses them on the
rehearsal network. Plain Python, no dependencies, no real credentials, nothing reaches outside.

| File                       | Job                                                                          |
| -------------------------- | ---------------------------------------------------------------------------- |
| `fixtures.py`              | The two servers. Each call writes a receipt (body hash only, never content). |
| `smoke_guest.py`           | Runs inside a VM. Calls both fixtures and writes a result file.              |
| `phase8_fixtures_linux.py` | Host runner. Starts the fixtures, smoke-calls from the VM, stops them.       |
| `test_fixtures.py`         | Loopback tests with negative controls (`pnpm test:rust-phase8-fixtures`).    |

The model fixture speaks the OpenAI chat protocol. A user message `CALL_TOOL <name> <json>` returns
that tool call when the request offers the tool. Point a Moss provider at it as an OpenAI-compatible
base URL; the receipt records the model the server selected.

## Run on a fresh VM

```
python3 -I rust-spike/cutover/fixtures/phase8_fixtures_linux.py --vm USER@HOST --tunnel --out DIR --model-port N --push-port N
```

Claim both ports with `devports claim` first. `--tunnel` keeps the fixtures on loopback and carries the VM's calls over an SSH reverse tunnel, so
the host firewall needs no change. Without it, pass `--bind ADDR` for an address the VM reaches (not exercised in the VM proof).
The run does three smoke calls: both up (pass), model stopped (only the model call fails), push
stopped (only the push call fails). Exit 0 only when all three behave so.
