#!/usr/bin/env python3
"""phase8_install_bundled (part 6f): install the six bundled optional modules on a fresh VM with no network.

One scenario per run, each on a fresh instance of the real package.

  phase8_install_bundled_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --out DIR \\
      --scenario clean|tamper|history [--digest SHA256] [--registry-folder DIR --registry-id ID --registry-root-key KEY]

clean    the owner installs the six optional modules through the install screen. Each module row
         (read and write with read-back) must pass.
tamper   one cached package is changed first. That module must not install. The other five still do.
history  a registry is added, confirmed, refreshed and removed first. No cached module may install.
The outbound network is blocked after the package is installed, and a failed outbound request is recorded.
Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402

SSH = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']
GUEST = 'python3 ~/p/rust-spike/cutover/parity/'
BLOCK = ("sudo nft add table inet moss_block && "
         "sudo nft 'add chain inet moss_block out { type filter hook output priority 0; policy accept; }' && "
         "sudo nft add rule inet moss_block out oif lo accept && "
         # Connection tracking only starts once a rule uses it, so the already-open ssh
         # session is untracked and its replies would hit the drop rule. Allow sshd replies.
         "sudo nft add rule inet moss_block out tcp sport 22 accept && "
         "sudo nft add rule inet moss_block out ct state established,related accept && "
         "sudo nft add rule inet moss_block out ip daddr 10.0.0.0/8 accept && "
         "sudo nft add rule inet moss_block out drop")


class Vm:
    def __init__(self, host, port):
        self.host, self.port = host, str(port)

    def ssh(self, cmd, check=True, timeout=3600):
        return subprocess.run(['ssh', *SSH, '-p', self.port, self.host, cmd], check=check, text=True,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)

    def scp(self, src, dst):
        subprocess.run(['scp', '-q', *SSH, '-P', self.port, str(src), f'{self.host}:{dst}'], check=True)

    def push(self, files):
        self.ssh('mkdir -p ~/p/rust-spike/cutover/parity')
        for f in HERE.glob('*.py'):
            self.scp(f, '~/p/rust-spike/cutover/parity/')
        self.scp(HERE / 'install-bundled-browser.mjs', '~/')
        for src in files:
            self.scp(src, '~/p/')


def main():
    ap = argparse.ArgumentParser()
    for n in ('vm', 'package', 'fixture', 'out', 'scenario'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--digest')
    ap.add_argument('--registry-folder')
    ap.add_argument('--registry-id')
    ap.add_argument('--registry-root-key')
    ap.add_argument('--registry-fingerprint')
    ap.add_argument('--tampered-module', default='news')
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, o.port)
    pkg = Path(o.package)
    mods = list(core.OPTIONAL)
    rows = {}

    vm.push([pkg, o.fixture])
    vm.ssh('chmod +x ~/p/' + Path(o.fixture).name)
    # Every run installs the same version number, so a program folder left by an earlier run would be reused.
    vm.ssh('F=~/.local/share/moss/servers/default; L=~/.local/lib/moss; V=$(cat $L/current 2>/dev/null); '
           '[ -n "$V" ] && $L/versions/$V/moss-launcher service-stop $F; sudo nft delete table inet moss_block 2>/dev/null; '
           'sudo dpkg -r moss-launcher; rm -rf $L ~/.local/share/moss ~/.config/systemd/user/moss-server-*.service; true', check=False)
    r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/{Path(o.fixture).name} --test-rule', check=False)
    assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
    r = vm.ssh(f'{GUEST}guest_install_bundled.py owner', check=False)
    assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'

    # Block the network, then prove it is blocked from the guest itself.
    assert vm.ssh(BLOCK, check=False).returncode == 0, 'could not block the network'
    probe = vm.ssh('curl -sS -m 8 -o /dev/null -w "%{http_code}" https://example.com', check=False)
    blocked = probe.returncode != 0
    (out / 'outbound-probe.txt').write_text(f'exit {probe.returncode}\n{probe.stdout}\n{probe.stderr}\n')
    assert blocked, 'the guest still reaches the internet'

    expect_install = list(mods)
    expect_refuse = []
    if o.scenario == 'tamper':
        assert o.digest, '--digest is needed for tamper'
        vm.ssh(f'{GUEST}guest_install_bundled.py tamper {o.digest}')
        expect_install = [m for m in mods if m != o.tampered_module]
        expect_refuse = [o.tampered_module]
    elif o.scenario == 'history':
        subprocess.run(f'tar -C {o.registry_folder} -cf - . | ssh {" ".join(SSH)} -p {o.port} {o.vm} '
                       '"rm -rf ~/registry; mkdir ~/registry; tar -C ~/registry -xf -"', shell=True, check=True)
        r = vm.ssh(f'{GUEST}guest_install_bundled.py registry --id {o.registry_id} --folder /home/gate/registry '
                   f'--root-key {o.registry_root_key} --fingerprint {o.registry_fingerprint}', check=False)
        (out / 'registry-cycle.txt').write_text(r.stdout + r.stderr)
        assert r.returncode == 0, f'registry cycle failed: {r.stdout[-300:]}'
        expect_install, expect_refuse = [], list(mods)

    outcome = {'scenario': o.scenario, 'outboundBlocked': blocked}
    ok = True
    if expect_install:
        r = vm.ssh(f'{GUEST}guest_install_bundled.py install {" ".join(expect_install)}', check=False)
        outcome['install'] = {'exit': r.returncode, 'out': r.stdout[-800:]}
        ok &= r.returncode == 0
        r = vm.ssh(f'{GUEST}guest_install_bundled.py rows --out ~/rows.json {" ".join(expect_install)}', check=False)
        outcome['rows'] = {'exit': r.returncode, 'out': r.stdout[-1200:]}
        ok &= r.returncode == 0
    if expect_refuse:
        r = vm.ssh(f'{GUEST}guest_install_bundled.py refuse {" ".join(expect_refuse)}', check=False)
        outcome['refuse'] = {'exit': r.returncode, 'out': r.stdout[-800:]}
        ok &= r.returncode == 0
    for name in ('browser-install.json', 'browser-refuse.json', 'rows.json'):
        got = vm.ssh(f'cat ~/{name}', check=False)
        if got.returncode == 0:
            (out / name).write_text(got.stdout)
    outcome['verdict'] = core.PASS if ok else core.FAIL
    (out / 'results.json').write_text(json.dumps(outcome, indent=1))
    print(json.dumps(outcome, indent=1))
    return core.EXIT[outcome['verdict']]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:  # a broken VM is incomplete, never a verdict
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
