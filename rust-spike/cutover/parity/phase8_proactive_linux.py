#!/usr/bin/env python3
"""phase8_proactive (part 6u28a): the scheduled proactive scan and the refresh button on one fresh VM.

  phase8_proactive_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --commit SHA --out DIR
      [--negative quiet-hours] [--expect-fail] [--skip-setup]

The guest plants one owner with the tasks source on and one task due in two hours, opens the app so the scan
schedule is saved, makes it due, and waits for the one run. The cards route must then list one card for the task.
Refresh is pressed on a clean slate and must also produce a card. `--negative quiet-hours` plants a quiet window
around the run, so the card is held back. `--expect-fail` is for the build from before this part, where refresh
queued into a table nothing read.
Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
import job_rows_proactive as rows_mod  # noqa: E402
from phase8_jobs_linux import Vm  # noqa: E402

GUEST = 'python3 ~/p/rust-spike/cutover/parity/'


def judge(rows, negative, expect_fail=False):
    """Verdict from the guest's rows. Pure, so the controls are unit-testable."""
    by = {r['id']: r['status'] for r in rows}
    if set(by) != rows_mod.ROWS:
        return core.INCOMPLETE, 'the guest did not report the scan row'
    if negative or expect_fail:
        if all(s == core.FAIL for s in by.values()):
            return core.FAIL, 'control failed the row, as it must'
        return core.INCOMPLETE, 'control did not fail the row'
    if all(s == core.PASS for s in by.values()):
        return core.PASS, ''
    if any(s == core.FAIL for s in by.values()):
        return core.FAIL, 'the row failed'
    return core.INCOMPLETE, 'the row did not run'


def main():
    ap = argparse.ArgumentParser()
    for n in ('vm', 'package', 'fixture', 'commit', 'out'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--negative', choices=rows_mod.CONTROLS)
    ap.add_argument('--skip-setup', action='store_true')
    ap.add_argument('--expect-fail', action='store_true', help='run against the build from before this part')
    o = ap.parse_args()
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, o.port)
    pkg = Path(o.package)
    if not o.skip_setup:
        vm.ssh('mkdir -p ~/p/rust-spike/cutover/parity ~/p/rust-spike/backup/data')
        vm.scp(core.CLASSIFICATION, '~/p/rust-spike/backup/data/')
        for m in sorted((core.ROOT / 'modules').glob('*/moss.module.json')):
            vm.ssh(f'mkdir -p ~/p/modules/{m.parent.name}')
            vm.scp(m, f'~/p/modules/{m.parent.name}/')
        vm.scp(pkg, '~/p/')
        vm.scp(o.fixture, '~/p/instance-fixture')
        vm.ssh('chmod +x ~/p/instance-fixture')
    for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
        vm.scp(f, '~/p/rust-spike/cutover/parity/')
    if not o.skip_setup:
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_proactive.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
    vm.ssh('rm -f ~/proactive-out.json')
    flag = f' --negative {o.negative}' if o.negative else ''
    r = vm.ssh(f'{GUEST}guest_proactive.py rows --out ~/proactive-out.json{flag}', check=False)
    (out / 'run.txt').write_text(r.stdout + r.stderr)
    got = vm.ssh('cat ~/proactive-out.json', check=False)
    res = json.loads(got.stdout) if got.returncode == 0 else {}
    if not res:
        verdict, note = core.INCOMPLETE, 'the guest did not finish'
    else:
        verdict, note = judge(res['rows'], o.negative, o.expect_fail)
    (out / 'results.json').write_text(json.dumps({'commit': o.commit, 'negative': o.negative, 'verdict': verdict, 'note': note,
                                                  'rows': res.get('rows', []), 'detail': res.get('detail', {})}, indent=1))
    print(r.stdout.strip())
    print(verdict, note)
    return core.EXIT[verdict]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
