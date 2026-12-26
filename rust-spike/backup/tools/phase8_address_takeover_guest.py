#!/usr/bin/env python3
"""Runs inside the phase8_address_takeover VM. Reuses the one-writer stack, adds the takeover run.

Commands: everything phase8_one_writer_guest.py has (setup, plant, unplant, refence, teardown),
plus `take --bin B --expect refuse|take` which runs the real takeover test against the saved receipt.
"""
import os
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import phase8_one_writer_guest as base  # noqa: E402

TEST = "docker_import::takeover_vm_proof::phase8_takeover_uses_the_live_fence_and_serves_the_old_port"


def take(binary, want):
    state = base.load()
    env = {**os.environ, "PHASE8_RECEIPT": state["receipt"], "PHASE8_EXPECT": want}
    r = subprocess.run([binary, "--ignored", "--exact", "--nocapture", TEST], capture_output=True, env=env)
    out = r.stdout.decode(errors="replace")
    line = next((l for l in out.splitlines() if l.startswith("PHASE8")), "")
    print(f"takeover expected to {want}: {'PASS' if r.returncode == 0 else 'FAIL'} {line}", flush=True)
    if r.returncode:
        print((r.stderr.decode(errors='replace') + out)[-700:], file=sys.stderr)
        sys.exit(1)


if len(sys.argv) > 1 and sys.argv[1] == "take":
    take(sys.argv[sys.argv.index("--bin") + 1], sys.argv[sys.argv.index("--expect") + 1])
else:
    sys.argv[0] = "phase8_one_writer_guest.py"
    base.main()
