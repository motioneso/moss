#!/usr/bin/env python3
"""F96 host driver: Finance, Meals and Wellness writes on a moved private copy of real data.

Needs a finished part 8 rehearsal run in --scratch (stages source, import and import-checks, which
leave run<N>/live.qcow2). Boots a fresh throwaway layer over live.qcow2, so the moved server comes
back by itself the way it does after a reboot, runs f96_real_writes_guest.py in the VM and stops
the VM. The layer is deleted unless --keep-layer is given. Output is the guest's one JSON line,
which carries counts, statuses and pass/fail only.
"""
import argparse
import json
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "parity"))
import phase8_rehearsal as p8  # noqa: E402
from vm import expect, say  # noqa: E402

LAYER = "writes.qcow2"
# The VM takes 8 GiB and the guest tools need headroom beside the other agents' work.
MIN_FREE_GIB = 12


def free_gib():
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemAvailable:"):
            return int(line.split()[1]) / 2**20
    return 0.0


def wait_for_memory(minutes=60):
    end = time.monotonic() + minutes * 60
    while free_gib() < MIN_FREE_GIB:
        expect(time.monotonic() < end, f"{MIN_FREE_GIB} GiB of memory became free before the VM start")
        time.sleep(30)


def ship_f96(vm):
    p8.ship_tools(vm)
    for p in (HERE / "guest_rehearsal_gaps.py", HERE / "f96_real_writes_guest.py", HERE.parent / "parity" / "job_rows.py"):
        vm.put(p, f"{p8.GUEST}/tools/{p.name}")


def run_writes(run, result_file):
    expect((run.folder / "live.qcow2").exists(), "the import-checks stage left live.qcow2 on this run")
    wait_for_memory()
    run.overlay(LAYER, "live.qcow2")
    vm = run.vm(LAYER, name=f"js665-run{run.n}")
    run.step("boot a fresh layer over the moved copy", False, vm.start)
    try:
        ship_f96(vm)
        p8.probe(vm, "before the writes", run)
        back = run.step("moved server back after boot", False,
                        lambda: p8.guest(vm, "reboot-state", str(run.app_port)))
        expect(back["https"] in ("2xx", "3xx"), "the moved server comes back by itself")
        expect(not any(back["oldRunning"].values()), "the old containers stay stopped")
        r = run.step("F96 writes and controls", False, lambda: vm.run(
            "python3", "-I", f"{p8.GUEST}/tools/f96_real_writes_guest.py", check=False, step="f96"))
        text = r.stdout.decode().strip()
        line = text.splitlines()[-1] if text else "{}"
        result = json.loads(line)
        result["exitCode"] = r.returncode
        result_file.write_text(json.dumps(result, indent=1, sort_keys=True))
        p8.probe(vm, "after the writes", run)
        return result
    finally:
        vm.stop()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scratch", required=True)
    ap.add_argument("--part7", required=True)
    ap.add_argument("--run", type=int, required=True)
    ap.add_argument("--app-port", type=int, required=True)
    ap.add_argument("--import-port", type=int, required=True)
    ap.add_argument("--keep-layer", action="store_true")
    o = ap.parse_args()
    p8.PART7 = Path(o.part7)
    run = p8.Run(o.scratch, o.run, o.app_port, o.import_port)
    out = Path(o.scratch) / f"f96-result-{int(time.time())}.json"
    try:
        result = run_writes(run, out)
    finally:
        if not o.keep_layer:
            (run.folder / LAYER).unlink(missing_ok=True)
    say(f"f96 writes: {'PASS' if result.get('pass') else 'FAIL'} (result in {out.name})")
    return 0 if result.get("pass") else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as e:  # noqa: BLE001
        print(f"f96_run_writes: FAIL: {e}", file=sys.stderr)
        sys.exit(1)
