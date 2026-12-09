#!/usr/bin/env python3
"""phase8_standins (part 6s): the mail, Google, Outlook and Plaid job rows on one fresh VM.

  phase8_standins_linux.py --build release|debug --vm USER@HOST [--port N] --package DEB --fixture BIN \\
      --standins-bin DIR --commit SHA --out DIR [--negative NAME] [--skip-setup]

E9: the release package runs the mail rows against GreenMail. Google, Outlook and Plaid rows run on a debug
build of the same commit, because only a debug build accepts those stand-ins. Each run records its build kind
and commit in results.json. Credentials are made per run, sent to the guest in a private file and scanned for
in job payloads, schedules, the server log and the run output. Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import os
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
import standins_host as host  # noqa: E402
import job_rows_standins as rows_mod  # noqa: E402
import proof_fixtures  # noqa: E402
from phase8_jobs_linux import Vm, SSH  # noqa: E402

GUEST = 'python3 ~/p/rust-spike/cutover/parity/'
MAIL_PASS = rows_mod.MAIL_ROWS | {'job:host:connectors.email-refresh-account'}
RELEASE_ROWS = sorted(rows_mod.MAIL_ROWS | {'job:host:connectors.email-refresh-account'} | rows_mod.GOOGLE_ROWS
                      | rows_mod.OUTLOOK_ROWS | rows_mod.PLAID_ROWS)
DEBUG_ROWS = sorted(rows_mod.GOOGLE_ROWS | rows_mod.OUTLOOK_ROWS | rows_mod.PLAID_ROWS)
# Debug-only rows that run only when asked for with --rows, because they need the model fixture or take long.
EXTRA_DEBUG_ROWS = {'job:calendar:calendar-day-plan-apply', 'job:meetings:meetings.recording-notice'}
# Each control names the rows that must fail while the others keep their verdict.
CONTROLS = {
    'wrong-mail-password': ('release', rows_mod.MAIL_ROWS),
    'stop-greenmail': ('release', rows_mod.MAIL_ROWS),
    'wrong-google-secret': ('debug', rows_mod.GOOGLE_ROWS),
    'wrong-plaid-secret': ('debug', rows_mod.PLAID_ROWS),
    'outlook-signed-out': ('debug', rows_mod.OUTLOOK_ROWS),
}


def judge(build, rows, leaks, negative, required=None):
    """Verdict from the guest's rows. Pure, so the controls are unit-testable."""
    by = {r['id']: r for r in rows}
    if leaks:
        return core.FAIL, f'a generated secret was found in: {leaks}'
    if negative:
        build_of, want = CONTROLS[negative]
        right = (build_of == build and all(by.get(i, {}).get('status') == core.FAIL for i in want)
                 and all(r['status'] != core.FAIL for i, r in by.items() if i not in want))
        return (core.FAIL, 'control failed exactly the rows it targets') if right else (core.INCOMPLETE, 'control did not fail as expected')
    fails = [i for i, r in by.items() if r['status'] == core.FAIL]
    if fails:
        return core.FAIL, f'rows failed: {fails}'
    ran = [r for r in rows if r['status'] == core.PASS]
    if not ran:
        return core.INCOMPLETE, 'no row passed'
    required = set(required) if required else (rows_mod.MAIL_ROWS if build == 'release' else set(DEBUG_ROWS))
    if all(by.get(i, {}).get('status') == core.PASS for i in required):
        return core.PASS, ''
    return core.INCOMPLETE, 'some rows did not pass'


def main():
    ap = argparse.ArgumentParser()
    for n in ('build', 'vm', 'package', 'fixture', 'standins-bin', 'commit', 'out'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--negative', choices=sorted(CONTROLS))
    ap.add_argument('--skip-setup', action='store_true')
    ap.add_argument('--seal', help='the seal-ai-credential binary; starts the model fixture and gives the server an AI key in the same restart')
    ap.add_argument('--rows', help='comma-separated row ids to run (debug build); the others are left out of the verdict')
    ap.add_argument('--prepare-only', action='store_true', help='install and create the owner, then stop with the VM left as is')
    o = ap.parse_args()
    assert o.build in ('release', 'debug')
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, o.port)
    pkg, fixture = Path(o.package), Path(o.fixture)
    if not o.skip_setup:
        vm.ssh('mkdir -p ~/p/rust-spike/cutover/parity ~/p/rust-spike/backup/data')
        vm.scp(core.CLASSIFICATION, '~/p/rust-spike/backup/data/')
        for m in sorted((core.ROOT / 'modules').glob('*/moss.module.json')):
            vm.ssh(f'mkdir -p ~/p/modules/{m.parent.name}')
            vm.scp(m, f'~/p/modules/{m.parent.name}/')
        vm.scp(pkg, '~/p/')
        vm.scp(fixture, '~/p/instance-fixture')
        vm.ssh('chmod +x ~/p/instance-fixture')
    for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
        vm.scp(f, '~/p/rust-spike/cutover/parity/')
    if not o.skip_setup:
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_standins.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
    if o.prepare_only:
        print('prepared')
        return 0
    sec = host.make_secrets()
    mail = host.GreenMail(sec, f'js6s-gm-{o.build}-{os.getpid()}')
    stand = host.StandIns(o.standins_bin, sec)
    model = proof_fixtures.Model() if o.seal else None
    tunnels = []
    try:
        stand.mail = mail
        wanted = RELEASE_ROWS if o.build == 'release' else DEBUG_ROWS
        if o.rows:
            wanted = o.rows.split(',')
            unknown = set(wanted) - set(RELEASE_ROWS) - EXTRA_DEBUG_ROWS
            assert not unknown, f'unknown rows: {sorted(unknown)}'
            assert o.build == 'debug' or not (set(wanted) & (rows_mod.GOOGLE_ROWS | rows_mod.PLAID_ROWS | EXTRA_DEBUG_ROWS)), 'those rows need the debug build'
        not_here = {}
        if o.build == 'release':
            for rid in rows_mod.GOOGLE_ROWS | rows_mod.OUTLOOK_ROWS | rows_mod.PLAID_ROWS:
                if rid != 'job:host:connectors.email-refresh-account':
                    not_here[rid] = 'proven on the debug build of the same commit (E9): only a debug build accepts this stand-in'
        cfg = {'build': o.build, 'commit': o.commit, 'rows': wanted, 'notHere': not_here, 'secrets': sec,
               'mailAddress': mail.address, 'guestGoogle': host.GUEST_GOOGLE, 'guestOutlook': host.GUEST_OUTLOOK,
               'guestPlaid': host.GUEST_PLAID, 'modelPort': proof_fixtures.MODEL_PORT if model else None}
        fd, tmp = tempfile.mkstemp(prefix='si-', dir=out)
        with os.fdopen(fd, 'w') as f:
            json.dump(cfg, f)
        vm.scp(tmp, '~/standins.json')
        os.unlink(tmp)
        vm.ssh('chmod 600 ~/standins.json')
        fwd = ['-R', f'127.0.0.1:1143:127.0.0.1:{mail.imap}', '-R', f'127.0.0.1:1025:127.0.0.1:{mail.smtp}', *stand.forwards()]
        if model:
            fwd += ['-R', f'127.0.0.1:{proof_fixtures.MODEL_PORT}:127.0.0.1:{model.port}']
            vm.scp(o.seal, '~/p/seal-ai-credential')
            vm.ssh('chmod +x ~/p/seal-ai-credential')
        import subprocess
        t = subprocess.Popen(['ssh', *SSH, '-p', vm.port, '-N', '-o', 'ExitOnForwardFailure=yes', *fwd, vm.host], stdin=subprocess.DEVNULL)
        tunnels.append(t)
        end = time.monotonic() + 30
        while vm.ssh(f'timeout 2 bash -c "echo > /dev/tcp/127.0.0.1/{host.GUEST_CONTROL}"', check=False).returncode != 0:
            assert t.poll() is None and time.monotonic() < end, 'the stand-in tunnel did not come up'
            time.sleep(1)
        if o.build == 'debug' and not o.skip_setup:
            r = vm.ssh(f'{GUEST}guest_standins.py setup', check=False)
            assert r.returncode == 0, f'stand-in setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        vm.ssh('rm -f ~/standins-out.json')
        flag = f' --negative {o.negative}' if o.negative else ''
        r = vm.ssh(f'{GUEST}guest_standins.py rows --out ~/standins-out.json{flag}', check=False)
        (out / 'run.txt').write_text(r.stdout + r.stderr)
        got = vm.ssh('cat ~/standins-out.json', check=False)
        res = json.loads(got.stdout) if got.returncode == 0 else {}
        vm.ssh('rm -f ~/standins.json')
    finally:
        for t in tunnels:
            t.terminate()
            t.wait(10)
        if stand:
            stand.stop()
        if model:
            model.up = False
        mail.stop()
        mail.release()
    host_leaks = host.leaks(list(sec.values()), {'run.txt': (out / 'run.txt').read_text(), 'jobs': json.dumps(res)})
    leaks = sorted(set(res.get('leaks', []) + host_leaks)) if res else host_leaks
    if not res:
        verdict, note = core.INCOMPLETE, 'the guest did not finish'
    else:
        verdict, note = judge(o.build, res['rows'], leaks, o.negative, wanted if o.rows else None)
    (out / 'results.json').write_text(json.dumps({'build': o.build, 'commit': o.commit, 'negative': o.negative, 'verdict': verdict,
                                                  'note': note, 'rows': res.get('rows', []), 'leaks': leaks}, indent=1))
    print(r.stdout.strip())
    print(verdict, note)
    return core.EXIT[verdict]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
