"""Guest check for the Keys routes (JS-493), over real HTTPS against the installed server.

Run inside the test VM after the owner account exists. It installs Finance, then checks that
  - the admin can read the key list and save a value, and no reply ever holds the value;
  - a bad body is refused and changes nothing;
  - the same account, switched to non-admin, is refused on both routes, and its attempt changes nothing.
Prints one JSON object: {"checks": [[name, true|false, detail], ...]}. Exit 0 when all pass.
"""
import json
import secrets
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
from guest_jobs import sign_in  # noqa: E402
from guest_setup_writes import ACCOUNT, client  # noqa: E402

KEYS = '/api/modules/finance/keys'
FIELD = KEYS + '/plaid-keys/clientId'


def main():
    checks = []

    def check(name, ok, detail=''):
        checks.append([name, bool(ok), detail])

    admin = client()
    sign_in(admin, json.loads(ACCOUNT.read_text()))
    missing = core.install_optional(admin, ['finance'])
    check('finance installed', not missing, str(missing))

    value = 'KEYSENTINEL-' + secrets.token_hex(8)
    other_value = 'KEYSENTINEL-' + secrets.token_hex(8)
    seen = []

    def call(who, method, path, body=None):
        s, reply = who.call(method, path, body)
        seen.append(json.dumps(reply))
        return s, reply

    s, listed = call(admin, 'GET', KEYS)
    fields = {(k['credential'], k['field']) for k in listed.get('keys', [])} if s == 200 else set()
    check('admin reads the key list', s == 200 and ('plaid-keys', 'clientId') in fields, f'HTTP {s}')

    start = {k['field']: k['saved'] for k in listed.get('keys', [])}
    s, bad = call(admin, 'PUT', FIELD, {'value': ''})
    check('an empty value is refused', s in (400, 422), f'HTTP {s}')
    s, bad = call(admin, 'PUT', FIELD, {'value': value, 'extra': 1})
    check('an unknown body field is refused', s in (400, 422), f'HTTP {s}')
    s, bad = call(admin, 'PUT', KEYS + '/plaid-keys/nope', {'value': value})
    check('an undeclared field is refused', s in (400, 422), f'HTTP {s}')

    s, _ = call(admin, 'GET', KEYS)
    before = {(k['field']): k['saved'] for k in _.get('keys', [])} if s == 200 else {}
    check('refused saves stored nothing', before == start, f'{start} -> {before}')

    s, saved = call(admin, 'PUT', FIELD, {'value': value})
    after = {k['field']: k['saved'] for k in saved.get('keys', [])} if s == 200 else {}
    check('admin saves a value and the reply says saved', s == 200 and after.get('clientId') is True, f'HTTP {s}')

    # Sign-up closes once an owner exists, so the same account is switched to non-admin in the
    # database for this part and switched back afterwards.
    import guest_jobs
    guest_jobs.open_admin()
    guest_jobs.psql("UPDATE app.users SET is_instance_admin = false")
    try:
        other = client()
        sign_in(other, json.loads(ACCOUNT.read_text()))
        s, _ = call(other, 'GET', KEYS)
        check('a non-admin cannot read the key list', s == 403, f'HTTP {s}')
        s, _ = call(other, 'PUT', KEYS + '/plaid-keys/clientSecret', {'value': other_value})
        check('a non-admin cannot save a key', s == 403, f'HTTP {s}')
    finally:
        guest_jobs.psql("UPDATE app.users SET is_instance_admin = true")

    s, listed = call(admin, 'GET', KEYS)
    flags = {k['field']: k['saved'] for k in listed.get('keys', [])} if s == 200 else {}
    check('the non-admin attempt changed nothing', flags.get('clientId') is True and flags.get('clientSecret') == start.get('clientSecret'), str(flags))

    blob = '\n'.join(seen)
    check('no reply holds a value', value not in blob and other_value not in blob)

    print(json.dumps({'checks': checks}))
    return 0 if all(c[1] for c in checks) else 1


if __name__ == '__main__':
    sys.exit(main())
