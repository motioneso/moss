"""Guest driver for the Codex sign-in proof (JS-529). Test VM only.

canon    prints a short hash of each shared login file.
scan     looks for minted tokens in every file (paths only).
prepare  after guest_linux setup and an owner sign-up: makes a second, non-admin account that
         shares the owner's password, puts the proof files in the server's runner folder,
         installs the codex stand-in and starts the vendor stand-in on the guest loopback.
"""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs  # noqa: E402

HOME = Path.home()
FOLDER = HOME / '.local/share/moss/servers/default'
RUNNER = FOLDER / 'runner'
HERE = Path(__file__).resolve().parent
KEYDIR = HOME / 'codex-vendor'
MEMBER = {'name': 'Member', 'email': 'member@example.test'}


def sql(q):
    return guest_jobs.psql(q)


def prepare(args):
    guest_jobs.open_admin()
    owner = json.loads((HOME / '.moss-parity-account').read_text())
    sql("INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status)"
        f" SELECT gen_random_uuid(), '{MEMBER['name']}', '{MEMBER['email']}', false, now(), now(), false, 'active'"
        f" WHERE NOT EXISTS (SELECT 1 FROM app.users WHERE email = '{MEMBER['email']}')")
    sql("INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at)"
        " SELECT gen_random_uuid(), m.id::text, 'credential', m.id, o.password, now(), now()"
        f" FROM app.users m, app.auth_accounts o JOIN app.users ou ON ou.id = o.user_id WHERE m.email = '{MEMBER['email']}'"
        f" AND ou.email = '{owner['email']}' AND o.provider_id = 'credential'"
        " AND NOT EXISTS (SELECT 1 FROM app.auth_accounts x WHERE x.user_id = m.id)")
    n = sql(f"SELECT count(*) FROM app.auth_accounts a JOIN app.users u ON u.id = a.user_id WHERE u.email = '{MEMBER['email']}'")
    assert n == ['1'], f'member account not made: {n}'
    vendor = f'http://127.0.0.1:{args.vendor_port}'
    KEYDIR.mkdir(mode=0o700, exist_ok=True)
    subprocess.run(['pkill', '-u', str(os.getuid()), '-f', 'codex_vendo[r].py'], check=False)
    log = open(HOME / 'codex-vendor.log', 'ab')
    subprocess.Popen(['python3', str(HERE / 'codex_vendor.py'), 'serve', str(args.vendor_port), str(KEYDIR)],
                     stdout=log, stderr=log, stdin=subprocess.DEVNULL, start_new_session=True)
    for _ in range(50):
        if (KEYDIR / 'jwks.json').is_file():
            break
        time.sleep(0.2)
    assert (KEYDIR / 'jwks.json').is_file(), 'vendor stand-in did not start'
    RUNNER.mkdir(parents=True, exist_ok=True)
    (RUNNER / 'proof-codex-jwks.json').write_bytes((KEYDIR / 'jwks.json').read_bytes())
    (RUNNER / 'proof-codex-models.json').write_text(json.dumps({'url': vendor + '/backend-api/codex/models'}))
    (RUNNER / 'proof-agent.json').write_text(json.dumps({
        'id': 'codex-acp', 'name': 'Codex', 'provider_kind': 'openai-compatible', 'program': 'codex',
        'address': 'https://chatgpt.com/backend-api/codex', 'auth_hosts': ['auth.openai.com'],
        'login_args': ['login', '--device-auth'], 'mode': 'poll',
        'auth_paths': ['/codex/device', '/authorize', '/oauth']}))
    programs = RUNNER / 'programs'
    programs.mkdir(exist_ok=True)
    target = programs / 'codex'
    target.write_text((HERE / 'codex_standin.py').read_text().replace('@VENDOR@', vendor))
    target.chmod(0o755)
    print('prepared; vendor', vendor, 'member', MEMBER['email'])
    return 0


def scan(args):
    """Looks for every token the vendor minted in every file under the server folder and the home folder
    (database, logs, runner, job tables). Prints paths and modes only. Files that legitimately hold a login
    at rest must be owner-only."""
    import re
    secrets_ = [t.encode() for t in (KEYDIR / 'minted.txt').read_text().split()]
    pat = re.compile(rb'(refresh|id)-account-[a-z]-\d+')
    at_rest = re.compile(r'/runner/(shared-codex/[^/]+/auth\.json|accounts/[^/]+/home/\.codex/auth\.json)$')
    seen, bad, rest = 0, [], []
    for root in (FOLDER, HOME / 'codex-vendor.log'):
        files = [root] if root.is_file() else [p for p in root.rglob('*') if p.is_file() and not p.is_symlink()]
        for f in files:
            if f.name == 'minted.txt' or f.parts[-2:-1] == ('codex-vendor',):
                continue
            try:
                raw = f.read_bytes()
            except OSError:
                continue
            seen += 1
            if any(t in raw for t in secrets_) or pat.search(raw):
                (rest if at_rest.search(str(f)) else bad).append((str(f), oct(f.stat().st_mode & 0o777)))
    print(json.dumps({'files': seen, 'minted': len(secrets_), 'atRest': rest, 'elsewhere': bad}))
    return 0


def canon(args):
    """Prints a hash of each shared login file, so the host can tell a changed file from an unchanged one."""
    import hashlib
    out = {}
    for f in sorted((RUNNER / 'shared-codex').glob('*/auth.json')):
        out[f.parent.name] = hashlib.sha256(f.read_bytes()).hexdigest()[:16]
    print(json.dumps(out))
    return 0


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    p = sub.add_parser('prepare')
    p.add_argument('--vendor-port', type=int, required=True)
    sub.add_parser('scan')
    sub.add_parser('canon')
    a = ap.parse_args()
    sys.exit({'prepare': prepare, 'scan': scan, 'canon': canon}[a.cmd](a))


if __name__ == '__main__':
    main()
