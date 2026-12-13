#!/usr/bin/env python3
"""Run four push rows on a prepared debug package of the named commit.

Uses the existing phase8 fixtures push peer. Never installs or replaces a
package: prepare the debug guest with phase8_standins_linux.py first.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import threading

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core
import job_rows_push
from phase8_jobs_linux import Vm
from phase8_parity_linux import open_tunnel
from standins_host import claim_port


def judge(rows):
    ids = [r['id'] for r in rows]
    if len(ids) != len(job_rows_push.ROWS) or set(ids) != job_rows_push.ROWS:
        return core.INCOMPLETE
    states = {r['status'] for r in rows}
    return core.FAIL if core.FAIL in states else core.PASS if states == {core.PASS} else core.INCOMPLETE


def main():
    ap = argparse.ArgumentParser()
    for name in ('vm', 'commit', 'out'):
        ap.add_argument('--' + name, required=True)
    ap.add_argument('--build', choices=['debug'], required=True)
    ap.add_argument('--negative', choices=['no-subscription'])
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, 22)
    for file in HERE.glob('*.py'):
        vm.scp(file, '~/p/rust-spike/cutover/parity/')
    spec = importlib.util.spec_from_file_location('push_fixture', HERE.parent / 'fixtures/fixtures.py')
    fixture = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(fixture)
    port = claim_port('js555-push')
    server = tunnel = None
    try:
        server, state = fixture.serve('push', '127.0.0.1', port, '')
        threading.Thread(target=server.serve_forever, daemon=True).start()
        tunnel = open_tunnel(o.vm, 5399, port)
        vm.ssh('rm -f ~/push-results.json')
        flag = ' --negative no-subscription' if o.negative else ''
        result = vm.ssh('python3 ~/p/rust-spike/cutover/parity/guest_push.py --out ~/push-results.json' + flag, check=False)
        (out / 'run.txt').write_text(result.stdout + result.stderr)
        raw = vm.ssh('cat ~/push-results.json', check=False)
        res = json.loads(raw.stdout) if raw.returncode == 0 else {'rows': []}
        res.update(build=o.build, commit=o.commit, negative=o.negative, verdict=judge(res['rows']))
        res['driverExit'] = result.returncode
        if result.returncode not in (0, 1) or (result.returncode != 0 and res['verdict'] == core.PASS):
            res['verdict'] = core.INCOMPLETE
        (out / 'receipts.json').write_text(json.dumps(state.items, indent=1))
        (out / 'results.json').write_text(json.dumps(res, indent=1))
        print(res['verdict'])
        return core.EXIT[res['verdict']]
    finally:
        if tunnel:
            tunnel.terminate()
            tunnel.wait(10)
        if server:
            server.shutdown()
            server.server_close()
        subprocess.run(['devports', 'release', str(port)], check=True, capture_output=True)


if __name__ == '__main__':
    sys.exit(main())
