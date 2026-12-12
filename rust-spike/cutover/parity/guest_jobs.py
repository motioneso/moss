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
import job_rows_fixtures  # noqa: E402,F401  registers the rows that need a local stand-in
import job_rows_f5  # noqa: E402,F401  archive-day, notify-reminder and refresh-dispatch rows
import job_rows_proactive  # noqa: E402,F401  the proactive scan rows

# The proactive scan's mail source imports the stand-in row module. Loading it registers the Google, Outlook and Plaid
# rows, which cannot run without their stand-ins, so the rows registered so far are put back.
_registered = dict(core.JOB_ROWS)
import job_rows_standins  # noqa: E402,F401
core.JOB_ROWS.clear()
core.JOB_ROWS.update(_registered)
import job_rows_model  # noqa: E402
import job_rows_model_features  # noqa: E402
# Explicit updates also work if another driver imported these modules first.
core.JOB_ROWS.update(job_rows_model.ROWS)
core.JOB_ROWS.update(job_rows_model_features.ROWS)
from guest_setup_writes import ACCOUNT, client, owner  # noqa: E402


def sign_in(c, acct):
    s, body = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    assert s == 200, f'sign-in returned HTTP {s}'
    return body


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
    public_news = getattr(args, 'public_news', False)
    missing = core.install_optional(c, sorted(job_rows.OPTIONAL_MODULES | ((job_rows_fixtures.FIXTURE_MODULES | job_rows_model.MODULES) if args.fixtures else set())
                                             | ({'news'} if public_news else set())))
    out['installErrors'] = missing
    fx_file = Path.home() / 'fixtures.json'
    ctx = {'sql': psql, 'mail': {'username': 'probe@greenmail.test', 'password': 'probe-pw'} if args.mail else None,
           'fx': json.loads(fx_file.read_text()) if fx_file.is_file() and args.fixtures else None, 'negative': args.negative, 'only': args.only}
    if public_news:
        ctx['fx'] = json.loads((Path.home() / 'public-news.json').read_text())
    core.run_jobs(checklist, c, ctx)
    out['rows'] = [r.as_json() for r in checklist if r.id.startswith('job:')]
    try:
        out['isolation'] = isolation(c, args.negative == 'guard-removed')
    except Exception as e:
        out['isolation'] = {'status': core.FAIL, 'reason': f'the isolation probe could not run: {e}'}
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
    # Schedulers and other actors may already own runs outside the owner's route.
    # Compare the admin count with its own baseline, not the owner's visible rows.
    all_before = int(psql('SELECT count(*) FROM moss_queue.jobs')[0])
    other = str(uuid.uuid4())
    planted = str(uuid.uuid4())
    source = "moss_queue.jobs"
    if not mine:
        # A run that queued nothing leaves no row to copy, so the probe row is built from literals.
        source = "(SELECT 'isolation-probe' AS queue, '{}'::jsonb AS payload, now() AS run_at, 3 AS retry_limit," \
                 " 10 AS retry_delay_seconds, false AS retry_backoff, 60 AS lease_seconds) AS t"
    psql("INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts,"
         " retry_limit, retry_delay_seconds, retry_backoff, lease_seconds)"
         f" SELECT '{planted}', '{other}', queue, gen_random_uuid(), payload, 'completed', run_at, 1,"
         f" retry_limit, retry_delay_seconds, retry_backoff, lease_seconds FROM {source} LIMIT 1")
    try:
        via_route = [{'id': i} for i in psql('SELECT id FROM moss_queue.jobs')] if guard_removed else core.job_runs(c)
        all_rows = int(psql('SELECT count(*) FROM moss_queue.jobs')[0])
        as_other = psql('SELECT id FROM moss_queue.jobs', 'jarvis_app_runtime', other)
        as_owner = psql('SELECT id FROM moss_queue.jobs', 'jarvis_app_runtime', '')
        ok = (planted not in {r['id'] for r in via_route} and len(via_route) == len(mine)
              and all_rows == all_before + 1 and as_other == [planted] and as_owner == [])
        return {'status': core.PASS if ok else core.FAIL, 'ownerRuns': len(mine), 'routeAfterPlant': len(via_route),
                'rowsWithoutGuard': all_rows, 'rowsBeforePlant': all_before, 'otherActorSees': len(as_other),
                'reason': '' if ok else f'route {len(via_route)} vs owner {len(mine)}; admin sees {all_rows}; other actor sees {as_other}'}
    finally:
        psql(f"DELETE FROM moss_queue.jobs WHERE id='{planted}'")


def fixtures(args):
    """Test VM only. Points the server at the host stand-ins: gives it an AI key (so a speech provider can be
    planted) and the proof-only web site variables, then restarts it. Safe to run twice."""
    import os
    import subprocess
    import time
    from guest_setup_writes import FOLDER
    fx = json.loads((Path.home() / 'fixtures.json').read_text())
    key_file = Path.home() / '.moss-proof-ai-key'
    if not key_file.is_file():
        old = os.umask(0o077)
        key_file.write_text(secrets.token_hex(24) + '\n')
        os.umask(old)
    settings = FOLDER / 'modules.json'
    data = json.loads(settings.read_text())
    data['ai_key'] = key_file.read_text().strip()
    settings.write_text(json.dumps(data))
    env = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{os.getuid()}/bus')
    units = [u for u in (Path.home() / '.config/systemd/user').glob('*.service') if str(FOLDER) in u.read_text()]
    assert len(units) == 1, f'expected one Moss service unit, found {units}'
    drop = units[0].parent / (units[0].name + '.d')
    drop.mkdir(exist_ok=True)
    (drop / 'proof.conf').write_text('[Service]\nEnvironment=MOSS_PROOF_WEB_SITE=%s=127.0.0.1:%d\nEnvironment=MOSS_PROOF_WEB_CERT=%s\n'
                                      % (fx['feedHost'], fx['feedPort'], Path.home() / 'feed-cert.pem'))
    subprocess.run(['systemctl', '--user', 'daemon-reload'], check=True, env=env)
    subprocess.run(['systemctl', '--user', 'reset-failed', units[0].name], check=False, env=env)
    subprocess.run(['systemctl', '--user', 'restart', units[0].name], check=True, env=env)
    end = time.monotonic() + 1200
    while not (FOLDER / 'running.json').is_file():
        assert time.monotonic() < end, 'the server never wrote running.json after the restart'
        time.sleep(2)
    client().wait('/api/modules/catalog-view', ok=(200, 401, 403), deadline=1200)
    time.sleep(5)
    print('fixtures ready')
    return 0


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
    p.add_argument('--negative', choices=('wrong-task', 'guard-removed', 'stop-speech', 'stop-feed', 'live-grant', 'stop-model', 'skip-enqueue', 'notes-unguarded', 'facts-unguarded', 'changed-briefing', 'heartbeat-unguarded', 'read-unguarded', 'no-start-schedule', *job_rows_f5.CONTROLS, *job_rows_proactive.CONTROLS, job_rows_model.CONTROL))
    p.add_argument('--only', help='run only this row id')
    p.add_argument('--mail', action='store_true')
    p.add_argument('--fixtures', action='store_true')
    p.add_argument('--public-news', action='store_true')
    sub.add_parser('fixtures')
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows, 'fixtures': fixtures}[a.cmd](a))
