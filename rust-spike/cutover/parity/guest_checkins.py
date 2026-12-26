"""Guest driver for phase8_checkins_linux (part 6v).

owner    signs up the first account (same as guest_jobs).
info     prints the page origin and the account the browser signs in with, as JSON.
sql      runs one SQL statement as the database admin and prints the rows (used to move the clock and to plant a muted topic).
sweep    runs the heartbeat sweep once and prints how many beats it queued for the owner.
"""
import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import job_rows  # noqa: E402,F401
import job_rows_fixtures as fx  # noqa: E402
from job_rows import _owner_id  # noqa: E402
from guest_jobs import sign_in, open_admin, psql  # noqa: E402
from guest_setup_writes import ACCOUNT, client, owner  # noqa: E402
import parity_core as core  # noqa: E402


def info(_):
    c = client()
    acct = json.loads(ACCOUNT.read_text())
    sign_in(c, acct)
    c.wait('/api/modules/catalog-view', deadline=300)
    print(json.dumps({'origin': c.origin, 'email': acct['email'], 'password': acct['password']}))
    return 0


def sql(args):
    open_admin()
    for row in psql(args.statement):
        print(row)
    return 0


def sweep(_):
    c = client()
    sign_in(c, json.loads(ACCOUNT.read_text()))
    open_admin()
    ctx = {'sql': psql}
    who = _owner_id(ctx)
    seen = set(psql("SELECT id FROM moss_queue.jobs WHERE queue = 'chat.heartbeat-beat'"))
    before = {r['id'] for r in core.job_runs(c, 'chat.heartbeat-sweep')}
    fx._start_host_job(ctx, 'chat.heartbeat-sweep', {})
    run = fx._finished(c, 'chat.heartbeat-sweep', before, 150)
    if run is None:
        print(json.dumps({'ended': False, 'queued': None}))
        return 1
    rows = psql(f"SELECT id FROM moss_queue.jobs WHERE queue = 'chat.heartbeat-beat' AND actor_user_id = {fx._q(who)}")
    print(json.dumps({'ended': True, 'queued': len([i for i in rows if i not in seen])}))
    return 0


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    for name in ('owner', 'info', 'sweep'):
        sub.add_parser(name)
    s = sub.add_parser('sql')
    s.add_argument('statement')
    a = ap.parse_args()
    sys.exit({'owner': owner, 'info': info, 'sql': sql, 'sweep': sweep}[a.cmd](a))
