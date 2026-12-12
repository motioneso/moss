#!/usr/bin/env python3
"""phase8_restore_share_linux (part 6o): restore-second-vm and phone-sharing on two fresh VMs.

Machine A gets the package, an instance, a backup and sharing set-up. Machine B gets the package
with no instance, a browser, and the restore screen. Both rows pass or fail on their own.
A pre-approval rule for the system permission prompt is written on both machines as explicit
test setup (guest_linux.allow_test_prompts). Addresses and keys come from arguments only.

  phase8_restore_share_linux.py --a USER@HOST --b USER@HOST --ip-a ADDR --package PKG \\
      --fixture BIN --restore-dev BIN --out DIR [--negative wrong-words|sharing-off]

--negative wrong-words  the final restore uses recovery words with two swapped; restore-second-vm must fail.
--negative sharing-off  sharing is never turned on; phone-sharing must fail.
Exit 0 both pass, 1 any fail, 3 otherwise incomplete.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402

SSH = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']
PORT = 5199
GUEST = 'python3 ~/p/rust-spike/cutover/parity/'


def ssh(host, cmd, check=True, timeout=3600):
    return subprocess.run(['ssh', *SSH, host, cmd], check=check, text=True, stdin=subprocess.DEVNULL,
                          capture_output=True, timeout=timeout)


def scp(host, src, dst):
    subprocess.run(['scp', '-q', *SSH, str(src), f'{host}:{dst}'], check=True)


def pipe(src, dst, read, write):
    """Moves a file machine to machine in one pipe. Nothing is written on this host."""
    flags = ' '.join(SSH)
    subprocess.run(f'ssh {flags} {src} "{read}" | ssh {flags} {dst} "{write}"', shell=True, check=True)


def push(host, files):
    ssh(host, 'mkdir -p ~/p/rust-spike/cutover/parity ~/p/rust-spike/backup/data')
    for f in HERE.glob('*.py'):
        scp(host, f, '~/p/rust-spike/cutover/parity/')
    for src in files:
        scp(host, src, '~/p/')


def main():
    ap = argparse.ArgumentParser()
    for n in ('a', 'b', 'ip-a', 'package', 'fixture', 'restore-dev', 'out'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--package-b', help='package for machine B when it runs another distro (default: --package)')
    ap.add_argument('--negative', choices=['wrong-words', 'sharing-off'])
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    pkg = Path(o.package)
    rows = {r: core.Row(r, 'backup' if r.startswith('restore') else 'access', r)
            for r in ('restore-second-vm', 'phone-sharing')}

    push(o.a, [pkg, o.fixture])
    pkg_b = Path(o.package_b) if o.package_b else pkg
    push(o.b, [pkg_b, o.restore_dev])
    ssh(o.b, 'chmod +x ~/p/restore-dev')
    for host, extra in ((o.a, f'--fixture ~/p/{Path(o.fixture).name} --share-ip {o.ip_a}'),
                        (o.b, f'--fixture none --no-instance')):
        r = ssh(host, f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{(pkg_b if host == o.b else pkg).name} --test-rule {extra}', check=False)
        assert r.returncode == 0, f'setup failed on {host}: {r.stdout[-300:]}{r.stderr[-300:]}'
    r = ssh(o.b, f'{GUEST}guest_restore_share.py b-prepare', check=False)
    assert r.returncode == 0, f'browser setup failed: {r.stderr[-400:]}'
    ssh(o.b, 'mkdir -p ~/restore-run')
    scp(o.b, ROOT / 'rust-spike/backup/tools/restore-browser.mjs', '~/restore-run/')

    r = ssh(o.a, f'{GUEST}guest_restore_share.py a-prepare', check=False)
    assert r.returncode == 0, f'owner and backup failed on A: {r.stdout[-300:]}{r.stderr[-300:]}'
    # The service has no HOSTNAME variable, so the backup names its source by the instance folder.
    source_name = 'default'
    ssh(o.b, 'rm -rf ~/restore-archive; mkdir -p ~/restore-archive')
    pipe(o.a, o.b, 'tar -C ~/.local/share/moss/servers/default/backups -cf - .', 'tar -C ~/restore-archive -xf -')
    for name in ('.moss-parity-words', '.moss-parity-account'):
        pipe(o.a, o.b, f'cat ~/{name}', f'umask 077; cat > ~/{name}-a')
    pipe(o.a, o.b, 'cat ~/.local/share/moss/servers/default/tls/certificate.pem', 'cat > ~/a-cert.pem')

    origin = f'https://{o.ip_a}:{PORT}'

    def probe():
        p = ssh(o.b, f'{GUEST}guest_restore_share.py b-probe --origin {origin} --cert ~/a-cert.pem')
        got = json.loads(p.stdout.strip().splitlines()[-1])
        print('probe', got['state'], got['detail'])
        return got['state'], got['detail']

    def sharing(state):
        p = ssh(o.a, f'{GUEST}guest_restore_share.py a-sharing {state}', check=False)
        print('sharing', state, 'exit', p.returncode, p.stdout.strip()[-200:])
        return p.returncode

    before = probe()
    turned_on = 'skipped'
    if o.negative != 'sharing-off':
        turned_on = sharing('on')
    on = probe()
    if sharing('off') != 0:
        print('owner could not turn sharing off')
    after = probe()
    core.judge_sharing(rows['phone-sharing'], before, on, after)
    if turned_on not in ('skipped', 0):
        rows['phone-sharing'].set(core.FAIL, 'the owner could not turn sharing on')

    flag = ' --wrong-words' if o.negative == 'wrong-words' else ''
    rc = ssh(o.b, f'{GUEST}guest_restore_share.py b-restore --out ~/restore.json --source-name {source_name}{flag}',
             check=False).returncode
    detail = ''
    try:
        res = json.loads(ssh(o.b, 'cat ~/restore.json').stdout)
        lines = [l.strip() for l in res['stderr'].splitlines() if l.strip() and not l.startswith('Node.js')]
        detail = ' / '.join(lines[-3:])
    except (ValueError, subprocess.CalledProcessError):
        pass
    core.judge_restore(rows['restore-second-vm'], rc, detail[:160])

    results = {'negative': o.negative, 'verdict': core.verdict(list(rows.values())),
               'rows': [r.as_json() for r in rows.values()]}
    (out / 'results.json').write_text(json.dumps(results, indent=1))
    print(json.dumps(results, indent=1))
    return core.EXIT[results['verdict']]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:  # a broken VM is incomplete, never a verdict on either row
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
