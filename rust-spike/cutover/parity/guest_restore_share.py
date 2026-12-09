"""Linux guest driver for part 6o: restore through the desktop restore screen, and phone sharing.

a-prepare   machine A, after guest_linux setup: owner account, then a backup.
a-sharing   machine A: turn sharing on or off through the server's own route, as the owner.
b-prepare   machine B: node and a browser for the restore screen test.
b-restore   machine B: run the restore screen against the real restore flow and the copied backup.
b-probe     machine B: reach machine A as a second machine would.
Recovery words stay in files with mode 600 and reach node on stdin only.
"""
import argparse
import json
import os
import secrets
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_linux as gl  # noqa: E402
import parity_core as core  # noqa: E402

HOME = gl.HOME
FOLDER = gl.FOLDER
WORK = HOME / 'restore-run'
PLAYWRIGHT = '1.60.0'


def client(origin=None):
    origin = origin or json.loads((FOLDER / 'running.json').read_text())['origin']
    return core.Client(origin, FOLDER / 'tls/certificate.pem')


def account():
    saved = HOME / '.moss-parity-account'
    if saved.is_file():
        return json.loads(saved.read_text())
    acct = {'name': 'Parity', 'email': 'parity@example.test', 'password': secrets.token_urlsafe(24)}
    saved.write_text(json.dumps(acct))
    saved.chmod(0o600)
    return acct


def a_prepare(args):
    acct, c = account(), client()
    status, _ = c.call('POST', '/api/auth/sign-up/email', acct)
    assert status == 200, f'owner sign-up returned HTTP {status}'
    rows = [core.Row('backup-create', 'backup', ''), core.Row('backup-verify', 'backup', '')]
    bid = core.run_backup(c, rows)
    assert bid and all(r.status == core.PASS for r in rows), [r.as_json() for r in rows]
    (HOME / 'backup-id').write_text(bid)
    print('backup', bid)


def a_sharing(args):
    want = args.state == 'on'
    acct, c = account(), client()
    status, _ = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    assert status == 200, f'owner sign-in returned HTTP {status}'
    status, body = c.call('PUT', '/api/network', {'sharing': want}, timeout=120)
    print(json.dumps({'http': status, 'body': body}))
    return 0 if status == 200 and isinstance(body, dict) and body.get('sharing') is want else 1


def b_prepare(args):
    if not (shutil.which('node') and shutil.which('npm')):
        manager = ['apt-get', 'install', '-y'] if shutil.which('apt-get') else ['dnf', '-y', 'install']
        gl.sh('sudo', *manager, 'nodejs', 'npm', timeout=1800)
    WORK.mkdir(exist_ok=True)
    gl.sh('npm', 'install', '--prefix', WORK, f'@playwright/test@{PLAYWRIGHT}', timeout=1800)
    pw = str(WORK / 'node_modules/.bin/playwright')
    # System libraries need root. The browser itself installs into this account's own cache.
    # Fedora has no apt, so its libraries come from the guest setup step.
    if shutil.which('apt-get'):
        gl.sh('sudo', 'env', f'PATH={os.environ["PATH"]}', pw, 'install-deps', 'chromium', timeout=3600)
    gl.sh(pw, 'install', 'chromium', timeout=3600)
    print('browser ready')


def b_restore(args):
    """Runs restore-dev (the real restore flow behind its screen) and the same browser test the
    desktop restore gate uses. Archive variants are made here from the copied backup."""
    version = (gl.LIB / 'current').read_text().strip()
    install = gl.LIB / 'versions' / version
    data, proof = HOME / 'restore-data', HOME / 'restore-proof'
    gl.sh('rm', '-rf', data, proof)
    data.mkdir(mode=0o700)
    archive = next((HOME / 'restore-archive').glob('*.mossbak'))
    damaged = HOME / 'damaged.mossbak'
    raw = bytearray(archive.read_bytes())
    raw[-1] ^= 1
    damaged.write_bytes(raw)
    words = (HOME / '.moss-parity-words-a').read_text().split()
    if args.wrong_words:
        # Two words swapped. The screen test still sends its own reversed set first.
        words[0], words[-1] = words[-1], words[0]
        assert words != (HOME / '.moss-parity-words-a').read_text().split()
    acct = json.loads((HOME / '.moss-parity-account-a').read_text())
    app_port, server_port = 5301, 5302
    trace = HOME / 'restore.trace'
    trace.unlink(missing_ok=True)
    env = dict(gl.ENV, MOSS_RESTORE_SERVER_PORT=str(server_port))
    log = (HOME / 'restore-dev.log').open('w')
    app = subprocess.Popen([HOME / 'p/restore-dev', data, install, str(app_port), trace],
                           env=env, stdout=log, stderr=log, stdin=subprocess.DEVNULL)
    try:
        end = time.monotonic() + 60
        while True:
            with socket.socket() as sock:
                if sock.connect_ex(('127.0.0.1', app_port)) == 0:
                    break
            assert time.monotonic() < end, 'restore screen server never started'
            time.sleep(1)
        config = {'origin': f'https://127.0.0.1:{app_port}', 'data': str(data), 'trace': str(trace),
                  'archive': str(archive), 'words': words,
                  'sourceName': f'Moss on {args.source_name}', 'name': acct['name'],
                  'email': acct['email'], 'password': acct['password'], 'proof': str(proof)}
        if not args.wrong_words:
            # The damaged-archive step needs the right words. The wrong-words run skips it so the
            # run can only fail at the final restore.
            config['damaged'] = str(damaged)
        result = subprocess.run(['node', str(WORK / 'restore-browser.mjs')], input=json.dumps(config),
                                text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=1500,
                                env=gl.ENV)
    finally:
        app.terminate()
        app.wait(timeout=60)
        gl.sh('pkill', '-f', str(data), check=False)
    Path(args.out).write_text(json.dumps({'returncode': result.returncode,
                                           'stdout': result.stdout[-2000:],
                                           'stderr': result.stderr[-1500:]}))
    print(result.stdout[-600:])
    return result.returncode


def b_probe(args):
    acct = json.loads((HOME / '.moss-parity-account-a').read_text())
    state, detail = core.probe(args.origin, args.cert, acct)
    print(json.dumps({'state': state, 'detail': detail}))
    return 0


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('a-prepare')
    p = sub.add_parser('a-sharing'); p.add_argument('state', choices=['on', 'off'])
    sub.add_parser('b-prepare')
    p = sub.add_parser('b-restore'); p.add_argument('--out', required=True); p.add_argument('--source-name', required=True)
    p.add_argument('--wrong-words', action='store_true')
    p = sub.add_parser('b-probe'); p.add_argument('--origin', required=True); p.add_argument('--cert', required=True)
    args = ap.parse_args()
    fn = {'a-prepare': a_prepare, 'a-sharing': a_sharing, 'b-prepare': b_prepare,
          'b-restore': b_restore, 'b-probe': b_probe}[args.cmd]
    sys.exit(fn(args) or 0)
