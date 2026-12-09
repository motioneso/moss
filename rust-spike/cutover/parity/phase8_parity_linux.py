#!/usr/bin/env python3
"""phase8_parity_linux: host-side orchestrator for two fresh Linux VMs.

Machine A runs setup then the shared checklist and makes a backup. Machine B is a second
fresh install that restores A's backup. Run it once per pairing, Ubuntu to Fedora and back.
VM names, addresses and keys come from arguments, never from the repo.

  phase8_parity_linux.py --a USER@HOST --b USER@HOST --package-a PKG --package-b PKG \\
      --fixture-a BIN --fixture-b BIN --out DIR

Exit 0 pass, 1 fail, 3 incomplete (see parity_core.EXIT).
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SSH = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']


def ssh(host, cmd, check=True, **kw):
    return subprocess.run(['ssh', *SSH, host, cmd], check=check, text=True, stdin=subprocess.DEVNULL,
                          capture_output=True, **kw)


def push(host, package, fixture):
    ssh(host, 'mkdir -p ~/p/rust-spike/cutover/parity ~/p/rust-spike/backup/data')
    files = [(f, f'~/p/rust-spike/cutover/parity/') for f in [*HERE.glob('*.py'), *HERE.glob('*.json'), *HERE.glob('*.mjs')]]
    files.append((ROOT / 'rust-spike/backup/data/phase8-classification.json', '~/p/rust-spike/backup/data/'))
    for m in sorted((ROOT / 'modules').glob('*/moss.module.json')):
        ssh(host, f'mkdir -p ~/p/modules/{m.parent.name}')
        files.append((m, f'~/p/modules/{m.parent.name}/'))
    files += [(package, '~/p/'), (fixture, '~/p/instance-fixture')]
    for src, dst in files:
        subprocess.run(['scp', '-q', *SSH, str(src), f'{host}:{dst}'], check=True)
    ssh(host, 'chmod +x ~/p/instance-fixture')


def guest(host, args, timeout=3600):
    return ssh(host, 'python3 ~/p/rust-spike/cutover/parity/guest_linux.py ' + args, check=False, timeout=timeout)


def main():
    ap = argparse.ArgumentParser()
    for n in ('a', 'b', 'package-a', 'package-b', 'fixture-a', 'fixture-b', 'out'):
        ap.add_argument('--' + n, required=True)
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    for host, pkg, fx in ((o.a, o.package_a, o.fixture_a), (o.b, o.package_b, o.fixture_b)):
        push(host, Path(pkg), Path(fx))
        r = guest(host, f'setup --package ~/p/{Path(pkg).name} --fixture ~/p/instance-fixture')
        assert r.returncode == 0, f'setup failed on {host}: {r.stdout[-300:]}'
    run = guest(o.a, 'run --out ~/results.json')
    results = json.loads(ssh(o.a, 'cat ~/results.json').stdout)
    bid = ssh(o.a, 'cat ~/backup-id').stdout.strip()
    if bid:
        folder = '~/.local/share/moss/servers/default'
        # Backup files and words go machine to machine in one pipe. Neither is written on this host.
        subprocess.run(f'ssh {" ".join(SSH)} {o.a} "tar -C {folder} -cf - backups" | '
                       f'ssh {" ".join(SSH)} {o.b} "tar -C {folder} -xf -"', shell=True, check=True)
        subprocess.run(f'ssh {" ".join(SSH)} {o.a} "cat ~/.moss-parity-words" | '
                       f'ssh {" ".join(SSH)} {o.b} "umask 077; cat > ~/.moss-parity-words-a"', shell=True, check=True)
        subprocess.run(f'ssh {" ".join(SSH)} {o.a} "cat ~/.moss-parity-account" | '
                       f'ssh {" ".join(SSH)} {o.b} "umask 077; cat > ~/.moss-parity-account-a"', shell=True, check=True)
        res = guest(o.b, f'restore --id {bid} --words ~/.moss-parity-words-a --account ~/.moss-parity-account-a --out ~/restore.json')
        row = json.loads(ssh(o.b, 'cat ~/restore.json').stdout)
        for r in results['rows']:
            if r['id'] == 'restore-second-vm':
                r.update(status=row['status'], reason=row['reason'])
    sys.path.insert(0, str(HERE))
    import parity_core as core
    statuses = {r['status'] for r in results['rows']}
    results['verdict'] = core.FAIL if core.FAIL in statuses else core.INCOMPLETE if core.INCOMPLETE in statuses else core.PASS
    results['counts'] = {s: sum(1 for r in results['rows'] if r['status'] == s) for s in (core.PASS, core.FAIL, core.INCOMPLETE)}
    (out / 'results.json').write_text(json.dumps(results, indent=1))
    print(json.dumps(results['counts']), results['verdict'])
    return core.EXIT[results['verdict']]


if __name__ == '__main__':
    sys.exit(main())
