"""Guest driver for phase8_install_bundled_linux (part 6f).

owner     signs up the first account, which becomes the admin.
install   drives the real install screen for each module (install-bundled-browser.mjs).
refuse    records that each module is not offered, not on screen and refused by the review route.
rows      runs the read and write probe with read-back for each module and writes the row results.
registry  adds a signed registry, confirms it, lets the catalog refresh, then removes it.
tamper    appends one byte to a cached package so its digest no longer matches.
"""
import argparse
import json
import secrets
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402

HOME = Path.home()
FOLDER = HOME / '.local/share/moss/servers/default'
ACCOUNT = HOME / '.moss-parity-account'
HERE = Path(__file__).resolve().parent


def client():
    origin = json.loads((FOLDER / 'running.json').read_text())['origin']
    return core.Client(origin, FOLDER / 'tls/certificate.pem'), origin


def signed_in():
    c, origin = client()
    acct = json.loads(ACCOUNT.read_text())
    s, _ = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    assert s == 200, f'sign-in returned HTTP {s}'
    return c, origin


def owner(_):
    c, _ = client()
    acct = {'name': 'Parity', 'email': 'parity@example.test', 'password': secrets.token_urlsafe(24)}
    s, body = c.call('POST', '/api/auth/sign-up/email', acct)
    assert s == 200, f'sign-up returned HTTP {s}: {body}'
    ACCOUNT.write_text(json.dumps(acct))
    ACCOUNT.chmod(0o600)
    s = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})[0]
    assert s == 200, f'sign-in returned HTTP {s}'
    c.wait('/api/modules/catalog-view', deadline=900)
    print('owner created, modules ready')


def browser(args):
    _, origin = client()
    env = dict(__import__('os').environ, NODE_PATH=str(HOME / 'node_modules'), BUNDLE_SOURCE=args.source)
    out = HOME / f'browser-{args.cmd}.json'
    r = subprocess.run(['node', str(HOME / 'install-bundled-browser.mjs'), origin, str(ACCOUNT), str(out), args.cmd, *args.modules],
                       env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=HOME)
    print(r.stdout[-1500:])
    return r.returncode


def rows(args):
    c, _ = signed_in()
    rs = [core.Row(f'module:{m}:{k}', 'modules', f'{m} {k}') for m in args.modules for k in ('read', 'write')]
    for m in args.modules:
        try:
            core.run_module(c, rs, m)
        except Exception as e:
            for r in rs:
                if r.id.startswith(f'module:{m}:'):
                    r.set(core.FAIL, f'check crashed: {e}')
    Path(args.out).write_text(json.dumps([r.as_json() for r in rs], indent=1))
    for r in rs:
        print(r.id, r.status, r.reason)
    return 0 if all(r.status == core.PASS for r in rs) else 1


def registry(args):
    # Test setup: this registry names Moss's own first-party key as its publisher, and the host only
    # accepts that when it has first-party authority on file. A real host gets this at provisioning.
    key = FOLDER / 'registry-first-party-key.json'
    key.write_text(json.dumps(args.root_key))
    key.chmod(0o600)
    c, _ = signed_in()
    s, added = c.call('POST', '/api/modules/registries', {'registry': {'id': args.id, 'folder': args.folder, 'rootKey': args.root_key}})
    print('add', s, json.dumps(added)[:300])
    if s != 200:
        return 1
    fingerprint = args.fingerprint or (added.get('fingerprint') or added.get('rootFingerprint') or '')
    s, out = c.call('POST', f'/api/modules/registries/{args.id}/confirm', {'fingerprint': fingerprint})
    print('confirm', s, json.dumps(out)[:200])
    if s != 200:
        return 1
    s, _ = c.call('GET', '/api/modules/catalog-view', timeout=300)
    print('refresh', s)
    s, out = c.call('DELETE', f'/api/modules/registries/{args.id}', timeout=300)
    print('remove', s, json.dumps(out)[:200])
    return 0 if s == 200 else 1


def tamper(args):
    blob = FOLDER / 'modules/modules/blobs/sha256' / args.digest
    assert blob.is_file(), f'no cached package {blob}'
    with blob.open('ab') as f:
        f.write(b'\0')
    print('tampered', args.digest)


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    for name in ('install', 'refuse'):
        p = sub.add_parser(name)
        p.add_argument('--source', default='moss')
        p.add_argument('modules', nargs='+')
    p = sub.add_parser('rows'); p.add_argument('--out', required=True); p.add_argument('modules', nargs='+')
    p = sub.add_parser('registry')
    for n in ('id', 'folder', 'root-key'):
        p.add_argument('--' + n, required=True)
    p.add_argument('--fingerprint')
    p = sub.add_parser('tamper'); p.add_argument('digest')
    a = ap.parse_args()
    f = {'owner': lambda a: owner(a) or 0, 'install': browser, 'refuse': browser, 'rows': rows,
         'registry': registry, 'tamper': lambda a: tamper(a) or 0}[a.cmd]
    sys.exit(f(a))
