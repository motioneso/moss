#!/usr/bin/env python3
"""phase8_parity_windows: the parity run on a fresh Windows 11 machine as a standard user (phase 8 part 6b).

Runs on the host. It starts the model fixture, sends the guest driver to the machine, runs setup
and the rows there, and copies the results file back. Files reach the guest and commands run there
through `--exec`, a program that takes one PowerShell command, runs it on the guest as the standard
user and prints the output (the VM harness provides it). `--serve` is the base address the guest
fetches files from.

Steps: pack, send, setup, run, results, uninstall. The guest needs a Python (the embeddable zip is
enough), the installer and instance-fixture.exe in one folder, and nothing else.
"""
import argparse
import json
import subprocess
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))
import proof_fixtures  # noqa: E402

TREE = ('rust-spike/cutover/parity', 'rust-spike/backup/data')
GUEST_RUN = r'$env:USERPROFILE\run'
GUEST_DIR = GUEST_RUN + r'\tree\rust-spike\cutover\parity'
PY = GUEST_RUN + r'\py\python.exe'


def pack(out):
    """The driver, its data and the module manifests in the repo layout the rows expect. Tests and notes stay behind."""
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        for folder in TREE:
            for f in sorted((ROOT / folder).iterdir()):
                if f.is_file() and not f.name.startswith('test_') and f.suffix != '.md':
                    z.write(f, f.relative_to(ROOT))
        # The checklist builds the module rows from these manifests, as on Linux.
        for m in sorted((ROOT / 'modules').glob('*/moss.module.json')):
            z.write(m, m.relative_to(ROOT))
    return out


def guest_step(step, model_url=None, negative=None):
    """The PowerShell for one driver step, run from the guest driver folder."""
    cmd = f'cd {GUEST_DIR}; & {PY} guest_windows.py {step}'
    if step == 'setup':
        cmd += rf' --inputs {GUEST_RUN}\in'
    else:
        cmd += rf' --out {GUEST_RUN}\{"uninstall" if step == "uninstall" else "results"}.json'
    if model_url and step == 'run':
        cmd += f' --model-url {model_url}'
    if negative and step == 'run':
        cmd += f' --negative {negative}'
    return cmd + ' 2>&1 | select -Last 40'


def prepare(serve, python, installer, fixture):
    """PowerShell that gives the guest a clean run folder with Python, the installer and the fixture."""
    get = lambda name, dest: f'iwr {serve}/{name} -OutFile {dest}'
    return (f"$ProgressPreference='SilentlyContinue'; Remove-Item {GUEST_RUN} -Recurse -Force -ErrorAction SilentlyContinue; "
            f"New-Item -ItemType Directory -Force {GUEST_RUN}\\in | Out-Null; cd {GUEST_RUN}; "
            f"{get(python, 'py.zip')}; Expand-Archive py.zip py -Force; "
            f"{get(installer, 'in\\' + installer)}; {get(fixture, 'in\\' + fixture)}; 'prepared'")


def guest(exec_path, command, timeout=1800):
    r = subprocess.run([str(exec_path), command, str(timeout)], capture_output=True, text=True, timeout=timeout + 60)
    return r.stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--exec', required=True, help='program that runs one PowerShell command on the guest')
    ap.add_argument('--serve', required=True, help='base address the guest fetches files from')
    ap.add_argument('--serve-dir', required=True, type=Path, help='folder that address serves')
    ap.add_argument('--host-address', default='10.0.2.2', help='how the guest reaches this host')
    ap.add_argument('--out', required=True, type=Path)
    ap.add_argument('--python', default='py.zip', help='embeddable Python zip in the served folder')
    ap.add_argument('--installer', default='Moss-7.0.0-setup.exe', help='installer in the served folder')
    ap.add_argument('--fixture', default='instance-fixture.exe', help='instance fixture in the served folder')
    ap.add_argument('--negative')
    ap.add_argument('--skip-setup', action='store_true')
    o = ap.parse_args()
    o.out.mkdir(parents=True, exist_ok=True)
    pack(o.serve_dir / 'parity.zip')
    if not o.skip_setup:
        print(guest(o.exec, prepare(o.serve, o.python, o.installer, o.fixture)))
    print(guest(o.exec, f"$ProgressPreference='SilentlyContinue'; cd {GUEST_RUN}; Remove-Item tree -Recurse -Force -ErrorAction SilentlyContinue; "
                        f"iwr {o.serve}/parity.zip -OutFile parity.zip; Expand-Archive parity.zip tree -Force; 'sent'"))
    if not o.skip_setup:
        print(guest(o.exec, guest_step('setup')))
    model = proof_fixtures.Model()
    try:
        url = f'http://{o.host_address}:{model.port}'
        print(guest(o.exec, guest_step('run', url, o.negative)))
    finally:
        model.up = False
    text = guest(o.exec, f'[IO.File]::ReadAllText("{GUEST_RUN}\\results.json")')
    (o.out / 'results.json').write_text(text)
    verdict = json.loads(text)['verdict']
    print('verdict', verdict)
    return {'pass': 0, 'fail': 1}.get(verdict, 3)


if __name__ == '__main__':
    sys.exit(main())
