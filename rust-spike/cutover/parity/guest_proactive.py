"""Guest driver for phase8_proactive_linux (parts 6u28a and 6u28b).

owner   signs up the first account (same as guest_jobs).
rows    for each source in turn plants one owner with only that source on and one item that should raise a card,
        opens the app, makes the saved schedule due, and checks the card on Today. Then it presses refresh and
        checks again. The email source needs --mail (GreenMail tunnelled to the guest).
"""
import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
import job_rows  # noqa: E402,F401
import job_rows_proactive as rows_mod  # noqa: E402
from guest_jobs import sign_in, open_admin, psql  # noqa: E402
from guest_setup_writes import ACCOUNT, client, owner  # noqa: E402


def rows(args):
    c = client()
    sign_in(c, json.loads(ACCOUNT.read_text()))
    c.wait('/api/modules/catalog-view', deadline=300)
    open_admin()
    ctx = {'sql': psql, 'negative': args.negative,
           'mail': {'username': 'probe@greenmail.test', 'password': 'probe-pw'} if args.mail else None}
    checklist = [r for r in core.build_checklist() if r.id == rows_mod.ROW]
    assert checklist, 'the scan row is missing from the checklist'
    # The per-source rows are not queue kinds, so the checklist does not list them.
    checklist += [core.Row(rid, 'jobs', f'proactive scan, {src} source') for src, rid in rows_mod.SOURCE_ROWS.items()]
    core.run_jobs(checklist, c, ctx)
    detail = {src: {k: v for k, v in d.items() if k != 'run'} for src, d in (ctx.get('proactive') or {}).items()}
    out = {'negative': args.negative, 'rows': [r.as_json() for r in checklist], 'detail': detail}
    Path(args.out).write_text(json.dumps(out, indent=1))
    for r in out['rows']:
        print(r['id'], r['status'], r['reason'])
    print('detail', json.dumps(detail))
    return 1 if any(r['status'] == core.FAIL for r in out['rows']) else 0


def switch(args):
    import proactive_switch
    c = client()
    sign_in(c, json.loads(ACCOUNT.read_text()))
    c.wait('/api/modules/catalog-view', deadline=300)
    open_admin()
    rows_out = proactive_switch.run(c, {'sql': psql, 'negative': args.negative})
    out = {'negative': args.negative, 'rows': {k: {'status': v[0], 'reason': v[1]} for k, v in rows_out.items()}}
    Path(args.out).write_text(json.dumps(out, indent=1))
    for k, v in out['rows'].items():
        print(k, v['status'], v['reason'])
    return 1 if any(v['status'] == core.FAIL for v in out['rows'].values()) else 0


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative', choices=rows_mod.CONTROLS)
    p.add_argument('--mail', action='store_true')
    w = sub.add_parser('switch')
    w.add_argument('--out', required=True)
    w.add_argument('--negative')
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows, 'switch': switch}[a.cmd](a))
