#!/usr/bin/env python3
"""phase8_setup_writes (part 6n): the notes, mail and web research rows on one fresh VM.

  phase8_setup_writes_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --out DIR \\
      --mail-imap-port N --mail-smtp-port N [--negative no-notes-folder|wrong-mail-password|private-address]
      [--skip-setup]

The runner does the setup the rows need. Notes: a folder inside the account's notes root. Mail:
the GreenMail test server from infra/docker-compose.yml runs on this machine, and an SSH reverse
tunnel puts it on the guest's own 127.0.0.1:1143 and 1025, the address the Proton preset already
uses, so the release package needs no test-only mail setting. Web research: one read of a stable
public page. Each --negative flag breaks one piece and that row must fail, so the run exits 1.
--skip-setup reuses the instance a first run made. Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402

SSH = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']
GUEST = 'python3 ~/p/rust-spike/cutover/parity/'
WANTED = ('module:notes:write', 'module:connectors:write', 'module:web:write')


class Vm:
    def __init__(self, host, port):
        self.host, self.port = host, str(port)

    def ssh(self, cmd, check=True, timeout=3600):
        return subprocess.run(['ssh', *SSH, '-p', self.port, self.host, cmd], check=check, text=True,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)

    def scp(self, src, dst):
        subprocess.run(['scp', '-q', *SSH, '-P', self.port, str(src), f'{self.host}:{dst}'], check=True)

    def tunnel(self, imap, smtp):
        """Puts the host's GreenMail on the guest's loopback, where the Proton preset looks."""
        return subprocess.Popen(['ssh', *SSH, '-p', self.port, '-N', '-o', 'ExitOnForwardFailure=yes',
                                 '-R', f'127.0.0.1:1143:127.0.0.1:{imap}', '-R', f'127.0.0.1:1025:127.0.0.1:{smtp}',
                                 self.host], stdin=subprocess.DEVNULL)


def main():
    ap = argparse.ArgumentParser()
    for n in ('vm', 'package', 'fixture', 'out', 'mail-imap-port', 'mail-smtp-port'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--negative', choices=('no-notes-folder', 'wrong-mail-password', 'private-address'))
    ap.add_argument('--skip-setup', action='store_true')
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, o.port)
    pkg, fixture = Path(o.package), Path(o.fixture)

    if not o.skip_setup:
        vm.ssh('mkdir -p ~/p/rust-spike/cutover/parity')
        for f in HERE.glob('*.py'):
            vm.scp(f, '~/p/rust-spike/cutover/parity/')
        vm.ssh('mkdir -p ~/p/rust-spike/backup/data')
        vm.scp(core.CLASSIFICATION, '~/p/rust-spike/backup/data/')
        for m in sorted((core.ROOT / 'modules').glob('*/moss.module.json')):
            vm.ssh(f'mkdir -p ~/p/modules/{m.parent.name}')
            vm.scp(m, f'~/p/modules/{m.parent.name}/')
        vm.scp(pkg, '~/p/')
        vm.scp(fixture, '~/p/instance-fixture')
        vm.ssh('chmod +x ~/p/instance-fixture')
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_setup_writes.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
    else:
        for f in HERE.glob('*.py'):
            vm.scp(f, '~/p/rust-spike/cutover/parity/')

    tunnel = vm.tunnel(o.mail_imap_port, o.mail_smtp_port)
    try:
        time.sleep(3)
        assert tunnel.poll() is None, 'the mail tunnel did not start'
        flag = f' --negative {o.negative}' if o.negative else ''
        r = vm.ssh(f'{GUEST}guest_setup_writes.py rows --out ~/rows.json{flag}', check=False)
    finally:
        tunnel.terminate()
    (out / 'run.txt').write_text(r.stdout + r.stderr)
    got = vm.ssh('cat ~/rows.json', check=False)
    rows = json.loads(got.stdout) if got.returncode == 0 else []
    (out / 'rows.json').write_text(json.dumps(rows, indent=1))
    statuses = {x['id']: x['status'] for x in rows}
    ok = sorted(statuses) == sorted(WANTED) and all(s == core.PASS for s in statuses.values())
    verdict = core.PASS if ok else core.FAIL if r.returncode == 1 else core.INCOMPLETE
    (out / 'results.json').write_text(json.dumps({'negative': o.negative, 'verdict': verdict, 'rows': rows}, indent=1))
    print(r.stdout.strip())
    print(verdict)
    return core.EXIT[verdict]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:  # a broken VM is incomplete, never a verdict
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
