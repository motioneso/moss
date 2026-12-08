"""Guest driver for phase8_standins_linux (part 6s).

owner   signs up the first account (same as guest_jobs).
setup   debug build only: points the server at the Google, Outlook and Plaid stand-ins and restarts it.
rows    runs the stand-in rows named in ~/standins.json, then scans the stored job payloads for secrets.

~/standins.json is written by the host with mode 0600 and holds this run's generated credentials.
"""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
import job_rows  # noqa: E402,F401
import job_rows_standins as si  # noqa: E402
from guest_jobs import sign_in, open_admin, psql  # noqa: E402
from guest_setup_writes import ACCOUNT, FOLDER, client, owner  # noqa: E402

CONFIG = Path.home() / 'standins.json'


def load():
    return json.loads(CONFIG.read_text())


def owner_id(signed_in):
    uid = (signed_in or {}).get('user', {}).get('id') if isinstance(signed_in, dict) else None
    assert uid, 'the sign-in response carried no user id'
    return uid


def restart(settings_patch):
    """Test VM only. Adds the debug-only stand-in settings to modules.json and restarts the server."""
    from guest_setup_writes import FOLDER as folder
    path = folder / 'modules.json'
    data = json.loads(path.read_text())
    data.update(settings_patch)
    path.write_text(json.dumps(data))
    env = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{os.getuid()}/bus')
    units = [u for u in (Path.home() / '.config/systemd/user').glob('*.service') if str(folder) in u.read_text()]
    assert len(units) == 1, f'expected one Moss service unit, found {units}'
    (folder / 'running.json').unlink(missing_ok=True)
    subprocess.run(['systemctl', '--user', 'reset-failed', units[0].name], check=False, env=env)
    subprocess.run(['systemctl', '--user', 'restart', units[0].name], check=True, env=env)
    end = time.monotonic() + 240
    while not (folder / 'running.json').is_file():
        assert time.monotonic() < end, 'the server never wrote running.json after the restart'
        time.sleep(2)
    client().wait('/api/modules/catalog-view', ok=(200, 401, 403), deadline=240)
    time.sleep(5)


def setup(args):
    cfg = load()
    c = client()
    signed_in = sign_in(c, json.loads(ACCOUNT.read_text()))
    patch = {
        'test_only_google_token_url': f"http://127.0.0.1:{cfg['guestGoogle']}/token",
        'outlook_browser': {'endpoint': f"http://127.0.0.1:{cfg['guestOutlook']}/", 'owner': owner_id(signed_in),
                            'account': 'person@example.invalid'},
        'test_only_plaid_url': f"http://127.0.0.1:{cfg['guestPlaid']}",
    }
    if cfg.get('modelPort'):
        # The model fixture needs an AI key, set in the same restart as the stand-ins.
        key_file = Path.home() / '.moss-proof-ai-key'
        if not key_file.is_file():
            import secrets
            old = os.umask(0o077)
            key_file.write_text(secrets.token_hex(24) + '\n')
            os.umask(old)
        patch['ai_key'] = key_file.read_text().strip()
    restart(patch)
    print('stand-ins ready')
    return 0


def scan(cfg, out_text):
    """Names of the places that hold a generated secret: stored job payloads, schedules, this run's output."""
    secrets_ = [v for k, v in cfg['secrets'].items() if v]
    hits = []
    for table in ('moss_queue.jobs', 'moss_queue.schedules'):
        text = '\n'.join(psql(f'SELECT to_jsonb(t)::text FROM {table} t'))
        hits += [table for v in secrets_ if v in text]
    log = subprocess.run(['journalctl', '--user', '--no-pager', '-n', '50000'], capture_output=True, text=True,
                         env=dict(os.environ, DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{os.getuid()}/bus')).stdout
    hits += ['server log' for v in secrets_ if v in log]
    hits += ['run output' for v in secrets_ if v in out_text]
    return sorted(set(hits))


def rows(args):
    cfg = load()
    c = client()
    sign_in(c, json.loads(ACCOUNT.read_text()))
    c.wait('/api/modules/catalog-view', deadline=300)
    open_admin()
    sec = cfg['secrets']
    wrong = args.negative
    mail = {'username': cfg['mailAddress'], 'password': sec['mailPassword'] + ('x' if wrong == 'wrong-mail-password' else '')}
    si_ctx = None
    if cfg['build'] == 'debug':
        si_ctx = {'googleId': sec['googleId'], 'googleSecret': sec['googleSecret'] + ('x' if wrong == 'wrong-google-secret' else ''),
                  'plaidId': sec['plaidId'], 'plaidPrivate': sec['plaidPrivate'],
                  'plaidSecret': sec['plaidSecret'] + ('x' if wrong == 'wrong-plaid-secret' else '')}
    fx = {'modelPort': cfg['modelPort']} if cfg.get('modelPort') else None
    ctx = {'sql': psql, 'mail': mail, 'si': si_ctx or {}, 'fx': fx, 'negative': wrong}
    wanted = set(cfg['rows'])
    checklist = [r for r in core.build_checklist() if r.id in wanted]
    missing = wanted - {r.id for r in checklist}
    assert not missing, f'rows missing from the checklist: {sorted(missing)}'
    # Rows this build cannot run are recorded, not skipped.
    for rid in cfg.get('notHere', {}):
        core.JOB_ROWS[rid] = (lambda why: lambda client_, ctx_: (core.INCOMPLETE, why))(cfg['notHere'][rid])
    def traced(fn):
        def run(client_, ctx_):
            try:
                return fn(client_, ctx_)
            except Exception as e:
                import traceback
                tb = traceback.extract_tb(e.__traceback__)[-1]
                raise AssertionError(f'{type(e).__name__}: {e} (at {tb.name}:{tb.lineno})')
        return run
    for rid in wanted:
        core.JOB_ROWS[rid] = traced(core.JOB_ROWS[rid])
    core.run_jobs(checklist, c, ctx)
    out = {'build': cfg['build'], 'commit': cfg['commit'], 'rows': [r.as_json() for r in checklist]}
    text = json.dumps(out)
    out['leaks'] = scan(cfg, text)
    Path(args.out).write_text(json.dumps(out, indent=1))
    for r in out['rows']:
        print(r['id'], r['status'], r['reason'])
    print('leaks', out['leaks'])
    return 1 if out['leaks'] or any(r['status'] == core.FAIL for r in out['rows']) else 0


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    sub.add_parser('setup')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative', choices=('wrong-mail-password', 'stop-greenmail', 'wrong-google-secret', 'wrong-plaid-secret', 'outlook-signed-out'))
    a = ap.parse_args()
    sys.exit({'owner': owner, 'setup': setup, 'rows': rows}[a.cmd](a))
