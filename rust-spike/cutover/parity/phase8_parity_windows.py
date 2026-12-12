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
import job_rows_model  # noqa: E402
import job_rows_model_features  # noqa: E402
import parity_core as core  # noqa: E402

TREE = ('rust-spike/cutover/parity', 'rust-spike/cutover/fixtures', 'rust-spike/backup/data')
EXTRA_FILES = ('rust-spike/backup/tools/restore-browser.mjs',)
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
        for extra in EXTRA_FILES:
            z.write(ROOT / extra, extra)
        # The checklist builds the module rows from these manifests, as on Linux.
        for m in sorted((ROOT / 'modules').glob('*/moss.module.json')):
            z.write(m, m.relative_to(ROOT))
    return out


def guest_step(step, model_url=None, negative=None, overlay=False):
    """The PowerShell for one driver step, run from the guest driver folder."""
    if step == 'jobs':
        cmd = f'cd {GUEST_DIR}; & {PY} guest_windows_jobs.py rows --out {GUEST_RUN}\\jobs.json'
        if negative:
            cmd += f' --negative {negative}'
        return cmd + ' 2>&1 | select -Last 40'
    cmd = f'cd {GUEST_DIR}; & {PY} guest_windows.py {step}'
    if step == 'setup':
        cmd += rf' --inputs {GUEST_RUN}\in'
        if overlay:
            cmd += rf' --overlay {GUEST_RUN}\in\overlay'
    else:
        cmd += rf' --out {GUEST_RUN}\{"uninstall" if step == "uninstall" else "results"}.json'
    if model_url and step == 'run':
        cmd += f' --model-url {model_url}'
    if negative and step == 'run':
        cmd += f' --negative {negative}'
    return cmd + ' 2>&1 | select -Last 40'


def prepare(serve, python, installer, fixture, overlay=None, node=None, node_modules=None):
    """PowerShell that gives the guest a clean run folder with Python, the installer and the fixture."""
    get = lambda name, dest: f'iwr -UseBasicParsing {serve}/{name} -OutFile {dest}'
    overlay_cmd = (f"{get(overlay, 'overlay.zip')}; Expand-Archive overlay.zip in\\overlay -Force; " if overlay else '')
    node_cmd = ''
    if node:
        # The node zip holds one versioned folder. It is flattened to run\\node, and the playwright-core
        # package from the repo's own pinned dependency goes beside it for the Today browser script.
        node_cmd = (f"{get(node, 'node.zip')}; Expand-Archive node.zip nodetmp -Force; "
                    f"Move-Item (Get-ChildItem nodetmp | select -First 1).FullName node; ")
        if node_modules:
            node_cmd += f"{get(node_modules, 'nm.zip')}; Expand-Archive nm.zip . -Force; "
    return (f"$ProgressPreference='SilentlyContinue'; Remove-Item {GUEST_RUN} -Recurse -Force -ErrorAction SilentlyContinue; "
            f"New-Item -ItemType Directory -Force {GUEST_RUN}\\in | Out-Null; cd {GUEST_RUN}; "
            f"{get(python, 'py.zip')}; Expand-Archive py.zip py -Force; "
            f"{get(installer, 'in\\' + installer)}; {get(fixture, 'in\\' + fixture)}; {overlay_cmd}{node_cmd}'prepared'")


def guest(exec_path, command, timeout=1800):
    r = subprocess.run([str(exec_path), command, str(timeout)], capture_output=True, text=True, timeout=timeout + 60)
    r.check_returncode()
    return r.stdout


def combine(results, jobs, errors=None, build_flavor='msvc'):
    """Replace the core's placeholder job rows, retaining every checklist row on driver failure."""
    errors = errors or {}
    rows = core.build_checklist()
    for source, payload in (('core', results), ('jobs', jobs)):
        supplied = payload.get('rows', [])
        by = {r['id']: r for r in supplied}
        assert len(by) == len(supplied), f'duplicate {source} rows'
        for row in rows:
            if row.id.startswith('job:') != (source == 'jobs'):
                continue
            found = by.get(row.id)
            if found and found.get('status') in core.EXIT:
                row.set(found['status'], found.get('reason', ''))
            else:
                row.set(core.INCOMPLETE, errors.get(source) or f'{source} driver returned no result for this row')
    kinds = jobs.get('kinds')
    kind_status = core.FAIL if isinstance(kinds, str) else core.PASS if kinds else core.INCOMPLETE
    rows.append(core.Row('windows-job-kinds', 'jobs', 'server job kinds match the checklist').set(
        kind_status, kinds if isinstance(kinds, str) else '' if kinds else errors.get('jobs', 'job kinds were not returned')))
    isolation = jobs.get('isolation') or {}
    rows.append(core.Row('windows-job-isolation', 'jobs', 'job status owner isolation').set(
        isolation.get('status', core.INCOMPLETE), isolation.get('reason', errors.get('jobs', 'isolation probe did not finish'))))
    return {**core.report(rows), 'buildFlavor': build_flavor, 'msvcRerunRequired': build_flavor == 'gnu',
            'driverErrors': errors, 'jobInstallErrors': jobs.get('installErrors', {})}


def run_rows(exec_path, out, model_url, negative=None, job_negative=None, build_flavor='msvc'):
    """Run both drivers even when one fails. Keep their raw output beside the combined report."""
    payloads, errors = {}, {}
    for source, step, flag, filename in (('core', 'run', negative, 'results.json'),
                                          ('jobs', 'jobs', job_negative, 'jobs.json')):
        try:
            log = guest(exec_path, guest_step(step, model_url, flag))
            (out / f'{source}-run.txt').write_text(log)
            raw = guest(exec_path, f'[IO.File]::ReadAllText("{GUEST_RUN}\\{filename}")')
            (out / f'{source}.json').write_text(raw)
            payload = json.loads(raw)
            if not isinstance(payload, dict) or not isinstance(payload.get('rows'), list):
                raise ValueError('receipt is not an object with rows')
            if any(not isinstance(row, dict) or not isinstance(row.get('id'), str)
                   or row.get('status') not in core.EXIT for row in payload['rows']):
                raise ValueError('invalid receipt row')
            payloads[source] = payload
        except (OSError, subprocess.SubprocessError, ValueError) as exc:
            errors[source] = f'{source} driver did not finish: {type(exc).__name__}'
            payloads[source] = {}
    result = combine(payloads['core'], payloads['jobs'], errors, build_flavor)
    (out / 'results.json').write_text(json.dumps(result, indent=1))
    return result


VOICE_ROW = 'job:host:chat.voice-request'
MODEL_ROWS = sorted([*job_rows_model.ROWS, *job_rows_model_features.ROWS])


def model_jobs(exec_path, out, serve, seal, host_address, negative=None, owner=False, skip_show_main=False, voice_break=False):
    """The fifteen F3 model rows on the guest. The host model fixture is relayed to a fixed guest loopback
    port, the server gets an AI key, then the rows run in one pass (or as a removal control)."""
    model = proof_fixtures.Model()
    try:
        note = json.dumps({'modelPort': proof_fixtures.MODEL_PORT, 'hostModel': f'http://{host_address}:{model.port}'})
        print(guest(exec_path, f"$ProgressPreference='SilentlyContinue'; New-Item -ItemType Directory -Force $env:USERPROFILE\\p | Out-Null; "
                               f"iwr -UseBasicParsing {serve}/{seal} -OutFile $env:USERPROFILE\\p\\seal-ai-credential.exe; "
                               f"Set-Content -Path $env:USERPROFILE\\fixtures.json -Value '{note}' -Encoding ascii; 'staged'"))
        jobs = f'cd {GUEST_DIR}; & {PY} guest_windows_jobs.py'
        if owner:
            print(guest(exec_path, f'{jobs} owner 2>&1 | select -Last 20'))
        print(guest(exec_path, f'{jobs} fixtures 2>&1 | select -Last 20'))
        flag = f' --negative {negative}' if negative else ''
        name = ('model-jobs-control' if negative else 'model-jobs-no-show-main' if skip_show_main
                else 'model-jobs-voice-break' if voice_break else 'model-jobs')
        # the voice control makes the drawer show another chat, so only the voice row is judged
        wanted = [VOICE_ROW] if voice_break else MODEL_ROWS
        # the control leaves the chat drawer on whatever an earlier row opened, which is the voice-row cause
        env = "$env:MOSS_PARITY_SKIP_SHOW_MAIN='1'; " if skip_show_main else "$env:MOSS_PARITY_VOICE_BREAK='1'; " if voice_break else ''
        log = guest(exec_path, f'{env}{jobs} rows --fixtures --only "{",".join(wanted)}" --out {GUEST_RUN}\\{name}.json{flag} 2>&1 | select -Last 60')
        (out / f'{name}-run.txt').write_text(log)
        raw = guest(exec_path, f'[IO.File]::ReadAllText("{GUEST_RUN}\\{name}.json")')
        (out / f'{name}.json').write_text(raw)
        rows = {r['id']: r for r in json.loads(raw).get('rows', [])}
    finally:
        model.up = False
    counts = {}
    for i in wanted:
        st = rows.get(i, {}).get('status', core.INCOMPLETE)
        if voice_break and st == core.FAIL and rows[i].get('reason') != job_rows_model.VOICE_DEFERRED:
            st = core.INCOMPLETE
        counts[st] = counts.get(st, 0) + 1
    print(json.dumps(counts))
    return counts


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument('--exec', required=True, help='program that runs one PowerShell command on the guest')
    ap.add_argument('--serve', required=True, help='base address the guest fetches files from')
    ap.add_argument('--serve-dir', required=True, type=Path, help='folder that address serves')
    ap.add_argument('--host-address', default='10.0.2.2', help='how the guest reaches this host')
    ap.add_argument('--out', required=True, type=Path)
    ap.add_argument('--python', default='py.zip', help='embeddable Python zip in the served folder')
    ap.add_argument('--installer', default='Moss-7.0.0-setup.exe', help='installer in the served folder')
    ap.add_argument('--fixture', default='instance-fixture.exe', help='instance fixture in the served folder')
    ap.add_argument('--overlay', help='optional program overlay zip in the served folder, applied before instance creation')
    ap.add_argument('--node', help='node win-x64 zip in the served folder (for the Today browser)')
    ap.add_argument('--node-modules', help='zip holding node_modules/playwright-core in the served folder')
    ap.add_argument('--negative')
    ap.add_argument('--job-negative', choices=('wrong-task', 'guard-removed'))
    ap.add_argument('--build-flavor', choices=('msvc', 'gnu'), required=True,
                    help='GNU results require a separate Microsoft build rerun')
    ap.add_argument('--skip-setup', action='store_true')
    ap.add_argument('--model-jobs', action='store_true', help='run only the fifteen F3 model rows (needs --seal)')
    ap.add_argument('--model-owner', action='store_true', help='sign up the owner first (when no earlier run did)')
    ap.add_argument('--voice-break', action='store_true', help='voice row only, with the drawer showing another chat (voice-row control, must fail)')
    ap.add_argument('--skip-show-main', action='store_true', help='model pass without the drawer reset (voice-row control)')
    ap.add_argument('--seal', default='seal-ai-credential.exe', help='seal helper in the served folder')
    o = ap.parse_args(argv)
    if o.skip_setup and o.overlay:
        ap.error('--overlay needs setup; it cannot be combined with --skip-setup')
    o.out.mkdir(parents=True, exist_ok=True)
    pack(o.serve_dir / 'parity.zip')
    if not o.skip_setup:
        print(guest(o.exec, prepare(o.serve, o.python, o.installer, o.fixture, o.overlay, o.node, o.node_modules)))
    print(guest(o.exec, f"$ProgressPreference='SilentlyContinue'; cd {GUEST_RUN}; Remove-Item tree -Recurse -Force -ErrorAction SilentlyContinue; "
                        f"iwr -UseBasicParsing {o.serve}/parity.zip -OutFile parity.zip; Expand-Archive parity.zip tree -Force; 'sent'"))
    if not o.skip_setup:
        print(guest(o.exec, guest_step('setup', overlay=bool(o.overlay))))
    if o.model_jobs:
        counts = model_jobs(o.exec, o.out, o.serve, o.seal, o.host_address, o.negative, o.model_owner, o.skip_show_main, o.voice_break)
        if o.voice_break:
            return 0 if counts == {core.FAIL: 1} else 1  # the control must fail, and for no other reason than a failed row
        return 0 if counts.get(core.PASS) == len(MODEL_ROWS) or o.negative else 1
    model = proof_fixtures.Model()
    try:
        url = f'http://{o.host_address}:{model.port}'
        # Discard previous receipts even with --skip-setup. A crashed driver must never reuse them.
        print(guest(o.exec, f'Remove-Item {GUEST_RUN}\\results.json,{GUEST_RUN}\\jobs.json -ErrorAction SilentlyContinue'))
        result = run_rows(o.exec, o.out, url, o.negative, o.job_negative, o.build_flavor)
    finally:
        model.up = False
    verdict = result['verdict']
    print('verdict', verdict)
    return {'pass': 0, 'fail': 1}.get(verdict, 3)


if __name__ == '__main__':
    sys.exit(main())
