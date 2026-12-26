"""Guest driver for phase8_setup_writes_linux (part 6n).

owner  signs up the first account.
rows   does the guest-only setup, then runs the notes, mail and web research rows.

Setup the runner does for the rows: a test folder inside the account's notes root, a mail login
for the GreenMail test server, and a stable public page. A --negative flag withholds or breaks one
piece, and that row must then fail.
"""
import argparse
import json
import secrets
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402

HOME = Path.home()
FOLDER = HOME / '.local/share/moss/servers/default'
ACCOUNT = HOME / '.moss-parity-account'
# The GreenMail test server's own login, set in infra/docker-compose.yml.
MAIL_USER, MAIL_PASSWORD = 'probe@greenmail.test', 'probe-pw'
PRIVATE_PAGE = 'https://10.1.2.3/'
NEGATIVE = ('no-notes-folder', 'wrong-mail-password', 'private-address')


def client():
    origin = json.loads((FOLDER / 'running.json').read_text())['origin']
    return core.Client(origin, FOLDER / 'tls/certificate.pem')


def owner(_):
    c = client()
    acct = {'name': 'Parity', 'email': 'parity@example.test', 'password': secrets.token_urlsafe(24)}
    s, body = c.call('POST', '/api/auth/sign-up/email', acct)
    assert s == 200, f'sign-up returned HTTP {s}: {body}'
    old = __import__('os').umask(0o077)
    ACCOUNT.write_text(json.dumps(acct))
    __import__('os').umask(old)
    c.wait('/api/modules/catalog-view', deadline=900)
    print('owner created')
    return 0


def rows(args):
    c = client()
    acct = json.loads(ACCOUNT.read_text())
    s, _ = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    assert s == 200, f'sign-in returned HTTP {s}'
    # The notes root belongs to the account and is made on first use. Ask the app where it is.
    s, listing = c.call('GET', '/api/m/notes/notes-source/directories')
    assert s == 200 and listing.get('directories'), f'no notes root offered: HTTP {s} {listing}'
    folder = Path(listing['directories'][0]['path']) / 'parity-notes'
    if args.negative == 'no-notes-folder':
        # The setup step is withheld, so a folder an earlier run made must not be there either.
        if folder.is_dir():
            folder.rmdir()
    else:
        folder.mkdir(mode=0o700, exist_ok=True)
    setup = {'notes_dir': str(folder),
             'mail': {'username': MAIL_USER,
                      'password': MAIL_PASSWORD + 'x' if args.negative == 'wrong-mail-password' else MAIL_PASSWORD},
             'web_url': PRIVATE_PAGE if args.negative == 'private-address' else core.WEB_PAGE}
    checklist = [core.Row('module:notes:write', 'modules', 'notes: one write'),
                 core.Row('module:connectors:write', 'modules', 'connectors: one write'),
                 core.Row('module:web:write', 'modules', 'web: one read of a stable public page (read-only)')]
    core.run_setup_writes(c, checklist, setup)
    Path(args.out).write_text(json.dumps([r.as_json() for r in checklist], indent=1))
    for r in checklist:
        print(r.id, r.status, r.reason)
    return 0 if all(r.status == core.PASS for r in checklist) else 1


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative', choices=NEGATIVE)
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows}[a.cmd](a))
