#!/usr/bin/env python3
"""phase8_fixtures_linux: start the model fixture and push peer, smoke-call them from a fresh VM.

  phase8_fixtures_linux.py --vm USER@HOST --out DIR --model-port N --push-port N [--tunnel | --bind ADDR]

ADDR is the host address the VM reaches (passed in, never stored in the repo). With --tunnel
the fixtures listen on loopback only and an SSH reverse tunnel carries the VM's calls to them,
so no host firewall change is needed and the VM calls 127.0.0.1. Ports come from `devports claim` (shared dev range), never picked by hand. Three smoke
runs are recorded. Both up must pass. With the model fixture stopped the model call must fail
and the push call must pass. With the push peer stopped the reverse. Exit 0 only when all
three behave so. Both fixtures are stopped and the receipts file is kept in DIR.
"""
import argparse
import json
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
SSH = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']


def start(kind, bind, port, receipts):
    p = subprocess.Popen([sys.executable, '-I', str(HERE / 'fixtures.py'), kind, '--bind', bind,
                          '--port', str(port), '--receipts', str(receipts)])
    end = time.monotonic() + 10
    while time.monotonic() < end:
        if p.poll() is not None:
            raise RuntimeError(f'{kind} fixture exited at start (port busy?)')
        try:
            urllib.request.urlopen(f'http://{bind}:{port}/health', timeout=1).read()
            time.sleep(0.3)
            if p.poll() is not None:
                raise RuntimeError(f'{kind} fixture exited at start (port busy?)')
            return p
        except OSError:
            time.sleep(0.2)
    p.kill()
    raise RuntimeError(f'{kind} fixture did not start')


def stop(p):
    p.terminate()
    p.wait(10)


def smoke(vm, bind, mport, pport):
    cmd = (f'python3 ~/smoke_guest.py --model http://{bind}:{mport} --push http://{bind}:{pport} --out ~/smoke.json')
    r = subprocess.run(['ssh', *SSH, vm, cmd], text=True, stdin=subprocess.DEVNULL, capture_output=True, timeout=120)
    try:
        body = json.loads(r.stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        body = {'model': None, 'push': None, 'errors': [f'no result: {r.stderr[-200:]}']}
    return {'exit': r.returncode, **body}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--vm', required=True)
    ap.add_argument('--bind', default='127.0.0.1')
    ap.add_argument('--tunnel', action='store_true')
    ap.add_argument('--out', required=True)
    ap.add_argument('--model-port', type=int, required=True)
    ap.add_argument('--push-port', type=int, required=True)
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    subprocess.run(['scp', '-q', *SSH, str(HERE / 'smoke_guest.py'), f'{o.vm}:smoke_guest.py'], check=True)
    mrec, prec = out / 'model-receipts.jsonl', out / 'push-receipts.jsonl'
    for f in (mrec, prec):
        f.write_text('')
    tunnel = None
    guest_addr = o.bind
    if o.tunnel:
        o.bind, guest_addr = '127.0.0.1', '127.0.0.1'
        tunnel = subprocess.Popen(['ssh', *SSH, '-N', '-o', 'ExitOnForwardFailure=yes',
                                   '-R', f'{o.model_port}:127.0.0.1:{o.model_port}',
                                   '-R', f'{o.push_port}:127.0.0.1:{o.push_port}', o.vm], stdin=subprocess.DEVNULL)
        time.sleep(2)
    procs = {}
    runs = {}
    try:
        if tunnel and tunnel.poll() is not None:
            raise RuntimeError('ssh tunnel did not stay up')
        procs['model'] = start('model', o.bind, o.model_port, mrec)
        procs['push'] = start('push', o.bind, o.push_port, prec)
        runs['both-up'] = smoke(o.vm, guest_addr, o.model_port, o.push_port)
        stop(procs.pop('model'))
        runs['model-stopped'] = smoke(o.vm, guest_addr, o.model_port, o.push_port)
        procs['model'] = start('model', o.bind, o.model_port, mrec)
        stop(procs.pop('push'))
        runs['push-stopped'] = smoke(o.vm, guest_addr, o.model_port, o.push_port)
    finally:
        for p in procs.values():
            stop(p)
        if tunnel:
            stop(tunnel)
    def failed(r, key):
        return any(e.startswith(key + ':') for e in r['errors'])
    checks = {
        'both-up passes': runs['both-up']['exit'] == 0 and runs['both-up']['model'] and runs['both-up']['push'],
        'stopping model fails the model call only': failed(runs['model-stopped'], 'model') and not failed(runs['model-stopped'], 'push'),
        'stopping push fails the push call only': failed(runs['push-stopped'], 'push') and not failed(runs['push-stopped'], 'model'),
    }
    result = {'runs': runs, 'checks': {k: bool(v) for k, v in checks.items()}, 'verdict': 'pass' if all(checks.values()) else 'fail'}
    (out / 'results.json').write_text(json.dumps(result, indent=1))
    print(result['verdict'], json.dumps(result['checks']))
    return 0 if result['verdict'] == 'pass' else 1


if __name__ == '__main__':
    sys.exit(main())
