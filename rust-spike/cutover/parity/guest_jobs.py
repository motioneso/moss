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
import uuid
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
import job_rows  # noqa: E402,F401  registers the job rows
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
    open_admin()
    missing = core.install_optional(c, sorted(job_rows.OPTIONAL_MODULES))
    out['installErrors'] = missing
    core.run_jobs(checklist, c, {'sql': psql, 'mail': {'username': 'probe@greenmail.test', 'password': 'probe-pw'} if args.mail else None})
    out['rows'] = [r.as_json() for r in checklist if r.id.startswith('job:')]
    out['isolation'] = isolation(c, args.negative == 'guard-removed')
    Path(args.out).write_text(json.dumps(out, indent=1))
    for r in out['rows']:
        print(r['id'], r['status'], r['reason'])
    print('kinds', out['kinds'] if isinstance(out['kinds'], str) else len(out['kinds']))
    print('isolation', out['isolation'])
    bad = any(r['status'] == core.FAIL for r in out['rows']) or out['isolation']['status'] == core.FAIL or isinstance(out['kinds'], str)
    return 1 if bad else 0


PG = Path.home() / '.local/lib/moss/versions/7.0.0/postgres/bin/psql'
PG_ENV = {'PGHOST': str(FOLDER_DB := Path.home() / '.local/share/moss/servers/default/database/run'), 'PGUSER': 'moss_admin'}


def open_admin():
    """Test VM only. Lets the database admin in over the local socket without a password (the product keeps
    the admin password out of reach), then reloads the server. Safe to run twice."""
    import subprocess
    db = FOLDER_DB.parent / 'db'
    hba = db / 'pg_hba.conf'
    line = 'local   all   moss_admin   trust\n'
    text = hba.read_text()
    if not text.startswith(line):
        hba.write_text(line + text)
        subprocess.run([str(PG.parent / 'pg_ctl'), 'reload', '-D', str(db)], check=True, capture_output=True)


def psql(sql, role=None, actor=None):
    """Runs SQL as the database admin on the guest (see open_admin)."""
    import os
    import subprocess
    pre = ''
    if role:
        pre = f"SET ROLE {role}; SELECT set_config('app.actor_user_id','{actor or ''}',false);"
    r = subprocess.run([str(PG), '-d', 'moss', '-Atq', '-c', pre + sql], capture_output=True, text=True,
                       env={**os.environ, **PG_ENV})
    assert r.returncode == 0, f'psql failed: {r.stderr[-300:]}'
    lines = r.stdout.splitlines()
    return [x for x in (lines[1:] if role else lines) if x]


def isolation(c, guard_removed=False):
    """Plants one run owned by another actor. The owner's route must not list it. The same table read without
    the row guard (admin) must show it, and the guard read as that other actor must show only it."""
    mine = core.job_runs(c)
    other = str(uuid.uuid4())
    planted = str(uuid.uuid4())
    psql("INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts,"
         " retry_limit, retry_delay_seconds, retry_backoff, lease_seconds)"
         f" SELECT '{planted}', '{other}', queue, gen_random_uuid(), payload, 'completed', run_at, 1,"
         " retry_limit, retry_delay_seconds, retry_backoff, lease_seconds FROM moss_queue.jobs LIMIT 1")
    try:
        via_route = [{'id': i} for i in psql('SELECT id FROM moss_queue.jobs')] if guard_removed else core.job_runs(c)
        all_rows = int(psql('SELECT count(*) FROM moss_queue.jobs')[0])
        as_other = psql('SELECT id FROM moss_queue.jobs', 'jarvis_app_runtime', other)
        as_owner = psql('SELECT id FROM moss_queue.jobs', 'jarvis_app_runtime', '')
        ok = (planted not in {r['id'] for r in via_route} and len(via_route) == len(mine)
              and all_rows == len(mine) + 1 and as_other == [planted] and as_owner == [])
        return {'status': core.PASS if ok else core.FAIL, 'ownerRuns': len(mine), 'routeAfterPlant': len(via_route),
                'rowsWithoutGuard': all_rows, 'otherActorSees': len(as_other),
                'reason': '' if ok else f'route {len(via_route)} vs owner {len(mine)}; admin sees {all_rows}; other actor sees {as_other}'}
    finally:
        psql(f"DELETE FROM moss_queue.jobs WHERE id='{planted}'")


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
    p.add_argument('--negative', choices=('wrong-task', 'guard-removed'))
    p.add_argument('--mail', action='store_true')
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows}[a.cmd](a))
