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
import time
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


def open_tunnel(host, guest_port, model_port):
    tunnel = subprocess.Popen(['ssh', *SSH, '-N', '-o', 'ExitOnForwardFailure=yes',
                               '-R', f'127.0.0.1:{guest_port}:127.0.0.1:{model_port}', host], stdin=subprocess.DEVNULL)
    end = time.monotonic() + 60
    while ssh(host, f'timeout 2 bash -c "echo > /dev/tcp/127.0.0.1/{guest_port}"', check=False).returncode != 0:
        assert tunnel.poll() is None and time.monotonic() < end, 'the model fixture tunnel did not come up'
        time.sleep(1)
    return tunnel


def repeat_kills(o, url):
    """Stops the chat runner o.kills times in a row on the same install, chatting after each.
    Each result goes to ~/recover-kill-N.json. A failure also saves the service state and runner log."""
    for i in range(o.kills):
        guest(o.a, f'recover --step kill --out ~/recover-kill-{i}.json --model-url {url}')
        row = json.loads(ssh(o.a, f'cat ~/recover-kill-{i}.json').stdout)
        if row['status'] != 'pass':
            diag = ssh(o.a, 'systemctl --user status "moss-server-*" --no-pager -l; pgrep -a -x moss-runner;'
                            ' tail -n 40 ~/.local/share/moss/servers/default/runner.log; journalctl --user --no-pager -n 60',
                       check=False).stdout
            (Path(o.out) / f'kill-{i}-diag.txt').write_text(diag)


def recover(o, port, tunnel):
    """Stops the chat runner, then restarts the whole machine. Each time chat has to work again by itself.
    Results go to ~/recover-kill.json and ~/recover-reboot.json on machine A and are copied beside the main results."""
    url = f'http://127.0.0.1:{port}'
    if o.kills:
        return repeat_kills(o, url)
    guest(o.a, f'recover --step kill --out ~/recover-kill.json --model-url {url}')
    ssh(o.a, 'sudo loginctl enable-linger "$USER"')
    tunnel.terminate()
    tunnel.wait(10)
    ssh(o.a, 'sudo systemctl reboot', check=False)
    time.sleep(20)
    end = time.monotonic() + 300
    while ssh(o.a, 'true', check=False).returncode != 0:
        assert time.monotonic() < end, 'machine A did not come back after the restart'
        time.sleep(5)
    # The model fixture belongs to the host, so it stays up while the machine restarts.
    tunnel = open_tunnel(o.a, port, o.model_port)
    try:
        guest(o.a, f'recover --step reboot --out ~/recover-reboot.json --model-url {url}')
    finally:
        tunnel.terminate()
        tunnel.wait(10)


def run_with_model(o):
    """Runs the checklist on machine A with the local model fixture reachable on the guest's loopback."""
    if o.no_model:
        return guest(o.a, 'run --out ~/results.json')
    sys.path.insert(0, str(HERE))
    import proof_fixtures
    model = proof_fixtures.Model()
    port = proof_fixtures.MODEL_PORT
    if o.negative == 'model-stopped':
        model.up = False
    o.model_port = model.port
    tunnel = open_tunnel(o.a, port, model.port)
    try:
        extra = f' --negative {o.negative}' if o.negative == 'no-agent' else ''
        result = guest(o.a, f'run --out ~/results.json --model-url http://127.0.0.1:{port}{extra}')
        if o.recover:
            recover(o, port, tunnel)
        return result
    finally:
        tunnel.terminate()
        tunnel.wait(10)
        model.up = False


def main():
    ap = argparse.ArgumentParser()
    for n in ('a', 'package-a', 'fixture-a', 'out'):
        ap.add_argument('--' + n, required=True)
    for n in ('b', 'package-b', 'fixture-b'):
        ap.add_argument('--' + n)
    ap.add_argument('--single', action='store_true', help='machine A only: no second machine, so the restore row stays open')
    ap.add_argument('--negative', choices=('model-stopped', 'no-agent'),
                    help='leave out one piece of the chat turn so the chat row has to fail')
    ap.add_argument('--recover', action='store_true', help='after the run, stop the chat runner, then restart machine A, and chat again each time')
    ap.add_argument('--kills', type=int, default=0, help='with --recover, stop the runner this many times in a row and skip the restart')
    ap.add_argument('--no-model', action='store_true', help='start no model fixture; the chat row then fails')
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    machines = [(o.a, o.package_a, o.fixture_a)] + ([] if o.single else [(o.b, o.package_b, o.fixture_b)])
    for host, pkg, fx in machines:
        push(host, Path(pkg), Path(fx))
        r = guest(host, f'setup --package ~/p/{Path(pkg).name} --fixture ~/p/instance-fixture')
        assert r.returncode == 0, f'setup failed on {host}: {r.stdout[-300:]}'
    run = run_with_model(o)
    results = json.loads(ssh(o.a, 'cat ~/results.json').stdout)
    if o.recover and o.kills:
        for i in range(o.kills):
            row = json.loads(ssh(o.a, f'cat ~/recover-kill-{i}.json').stdout)
            row['id'] += f'-{i}'
            results['rows'].append(row)
    elif o.recover:
        for step in ('kill', 'reboot'):
            results['rows'].append(json.loads(ssh(o.a, f'cat ~/recover-{step}.json').stdout))
    bid = ssh(o.a, 'cat ~/backup-id').stdout.strip()
    if bid and not o.single:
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
