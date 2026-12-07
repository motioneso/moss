"""Guest driver for phase8_proactive_linux (part 6u28a).

owner   signs up the first account (same as guest_jobs).
rows    plants one owner with the tasks source on and one task due soon, opens the app, makes the saved schedule due,
        and checks the card on Today. Then it presses refresh and checks again.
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
    ctx = {'sql': psql, 'negative': args.negative}
    checklist = [r for r in core.build_checklist() if r.id in rows_mod.ROWS]
    assert {r.id for r in checklist} == rows_mod.ROWS, 'the scan row is missing from the checklist'
    core.run_jobs(checklist, c, ctx)
    detail = {k: v for k, v in (ctx.get('proactive') or {}).items() if k != 'run'}
    out = {'negative': args.negative, 'rows': [r.as_json() for r in checklist], 'detail': detail}
    Path(args.out).write_text(json.dumps(out, indent=1))
    for r in out['rows']:
        print(r['id'], r['status'], r['reason'])
    print('detail', json.dumps(detail))
    return 1 if any(r['status'] == core.FAIL for r in out['rows']) else 0


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative', choices=rows_mod.CONTROLS)
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows}[a.cmd](a))
