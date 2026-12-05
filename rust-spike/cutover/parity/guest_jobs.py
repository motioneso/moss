"""Guest driver for phase8_jobs_linux (part 6e).

owner  signs up the first account.
rows   signs in, asks the server for its job kinds, runs the job rows, and checks the owner
       isolation of the status route with a second account.

--negative wrong-task  makes the deferred-status row read a different task than the one the run
changed, so the run completes but its result is missing and the row must fail.
"""
import argparse
import json
import secrets
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
from guest_setup_writes import ACCOUNT, client, owner  # noqa: E402


def sign_in(c, acct):
    s, _ = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    assert s == 200, f'sign-in returned HTTP {s}'


def rows(args):
    c = client()
    sign_in(c, json.loads(ACCOUNT.read_text()))
    c.wait('/api/modules/catalog-view', deadline=300)
    checklist = core.build_checklist()
    out = {'kinds': None, 'rows': [], 'isolation': None}
    try:
        out['kinds'] = core.check_server_kinds(c, checklist)
    except Exception as e:
        out['kinds'] = f'FAILED: {e}'
    if args.negative == 'wrong-task':
        real = core.job_tasks_deferred_status

        def wrong(client_, ctx):
            real_call = client_.call

            def call(method, path, body=None, timeout=60):
                if method == 'GET' and '/api/m/tasks/tasks/' in path:
                    s, made = real_call('POST', '/api/m/tasks/tasks', {'title': 'other task'})
                    path = f"/api/m/tasks/tasks/{(made.get('task') or made)['id']}"
                return real_call(method, path, body, timeout)
            client_.call = call
            try:
                return real(client_, ctx)
            finally:
                client_.call = real_call
        core.JOB_ROWS['job:tasks:tasks-deferred-status'] = wrong
    core.run_jobs(checklist, c, {})
    out['rows'] = [r.as_json() for r in checklist if r.id.startswith('job:')]
    # A second account must see none of the first account's runs.
    mine = core.job_runs(c)
    second = core.Client(c.origin, client_ca())
    acct2 = {'name': 'Other', 'email': 'other@example.test', 'password': secrets.token_urlsafe(24)}
    s, body = second.call('POST', '/api/auth/sign-up/email', acct2)
    if s != 200:
        s, body = second.call('POST', '/api/auth/sign-in/email', acct2)
    if s != 200:
        out['isolation'] = {'status': core.INCOMPLETE, 'reason': f'could not create a second account: HTTP {s}'}
    else:
        theirs = core.job_runs(second)
        leaked = {r['id'] for r in theirs} & {r['id'] for r in mine}
        ok = bool(mine) and not leaked and not theirs
        out['isolation'] = {'status': core.PASS if ok else core.FAIL, 'ownerRuns': len(mine), 'otherRuns': len(theirs),
                            'reason': '' if ok else f'other account sees {len(theirs)} runs, {len(leaked)} of the owner\'s'}
    Path(args.out).write_text(json.dumps(out, indent=1))
    for r in out['rows']:
        print(r['id'], r['status'], r['reason'])
    print('kinds', out['kinds'] if isinstance(out['kinds'], str) else len(out['kinds']))
    print('isolation', out['isolation'])
    bad = any(r['status'] == core.FAIL for r in out['rows']) or out['isolation']['status'] == core.FAIL or isinstance(out['kinds'], str)
    return 1 if bad else 0


def client_ca():
    return client_folder() / 'tls/certificate.pem'


def client_folder():
    from guest_setup_writes import FOLDER
    return FOLDER


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative', choices=('wrong-task',))
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows}[a.cmd](a))
