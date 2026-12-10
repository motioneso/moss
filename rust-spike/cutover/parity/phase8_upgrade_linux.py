#!/usr/bin/env python3
"""phase8_upgrade (parts 6u31 and 6u32): the scheduled update check and its notice on one fresh VM.

  phase8_upgrade_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --tool MOSS_APP_UPDATE \\
      --commit SHA --out DIR [--negative NAME] [--skip-setup]

The guest makes a signed release feed, serves it over https on its own loopback, and runs both rows against
the installed server. The check must store the offered version, the notice must be made once, and a second
check of the same release must add no second notice. Controls: stop-release-feed (the feed is gone) and
older-release (the feed offers a version older than the one running) and feed-error (the feed answers 503, which
the check skips quietly). Each must fail both rows.
Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
import job_rows_upgrade as rows_mod  # noqa: E402
from phase8_jobs_linux import Vm  # noqa: E402

GUEST = 'python3 ~/p/rust-spike/cutover/parity/'


CHECK_ROW = 'job:host:system.upgrade-check'


def judge(rows, negative):
    """Verdict from the guest's rows. Pure, so the controls are unit-testable."""
    by = {r['id']: r['status'] for r in rows}
    if set(by) != rows_mod.ROWS:
        return core.INCOMPLETE, 'the guest did not report both rows'
    if negative:
        if all(s == core.FAIL for s in by.values()):
            # A stopped feed is a failed run that retries. A 503 is skipped quietly: the run finishes.
            want = 'never finished' if negative == 'stop-release-feed' else 'run completed'
            check = next(r for r in rows if r['id'] == CHECK_ROW)
            if want not in (check.get('reason') or ''):
                return core.INCOMPLETE, f'control failed for a different reason than expected ({want!r})'
            return core.FAIL, 'control failed both rows, as it must'
        return core.INCOMPLETE, 'control did not fail both rows'
    if all(s == core.PASS for s in by.values()):
        return core.PASS, ''
    if any(s == core.FAIL for s in by.values()):
        return core.FAIL, 'a row failed'
    return core.INCOMPLETE, 'a row did not run'


def main():
    ap = argparse.ArgumentParser()
    for n in ('vm', 'package', 'fixture', 'tool', 'commit', 'out'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--negative', choices=rows_mod.CONTROLS)
    ap.add_argument('--skip-setup', action='store_true')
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
    vm.scp(o.tool, '~/p/moss-app-update')
    vm.ssh('chmod +x ~/p/moss-app-update')
    for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
        vm.scp(f, '~/p/rust-spike/cutover/parity/')
    if not o.skip_setup:
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_upgrade.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
    vm.ssh('rm -f ~/upgrade-out.json')
    flag = f' --negative {o.negative}' if o.negative else ''
    r = vm.ssh(f'{GUEST}guest_upgrade.py rows --out ~/upgrade-out.json --tool ~/p/moss-app-update{flag}', check=False)
    (out / 'run.txt').write_text(r.stdout + r.stderr)
    got = vm.ssh('cat ~/upgrade-out.json', check=False)
    res = json.loads(got.stdout) if got.returncode == 0 else {}
    if not res:
        verdict, note = core.INCOMPLETE, 'the guest did not finish'
    else:
        verdict, note = judge(res['rows'], o.negative)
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
