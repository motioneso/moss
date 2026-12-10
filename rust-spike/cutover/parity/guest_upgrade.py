"""Guest driver for phase8_upgrade_linux (part 6u31 and 6u32).

owner   signs up the first account (same as guest_jobs).
rows    makes a signed release feed and serves it over https on the guest's own loopback, points the
        installed server at it, runs the two update rows, and writes the results.

Nothing leaves the guest. The feed is signed with a throwaway key, served with a throwaway CA, and the
anti-rollback record is cleared at the start of each run. The guest holds no real key.
"""
import argparse
import json
import os
import ssl
import subprocess
import sys
import threading
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402
import job_rows  # noqa: E402,F401
import job_rows_upgrade as up_rows  # noqa: E402
from guest_jobs import sign_in, open_admin, psql  # noqa: E402
from guest_setup_writes import ACCOUNT, FOLDER, client, owner  # noqa: E402

PORT = 5410
WORK = Path.home() / 'upgrade'


def programs_folder():
    """The folder that holds `current`, found from the running server's own binary."""
    pid = json.loads((FOLDER / 'running.json').read_text())['pid']
    exe = Path(os.readlink(f'/proc/{pid}/exe'))
    folder = exe.parent.parent.parent
    assert (folder / 'current').is_file(), f'no current file in {folder}'
    return folder


def run(*argv, **kw):
    r = subprocess.run([str(a) for a in argv], capture_output=True, text=True, **kw)
    assert r.returncode == 0, f'{argv[0]} failed: {r.stderr[-300:]}'
    return r


class Feed:
    """The release source. `serve` picks which signed feed it offers; `stop` takes the server away."""

    def __init__(self, programs, tool):
        self.programs = programs
        running = (programs / 'current').read_text().strip()
        major = int(running.split('.')[0])
        self.versions = {'new': f'{major + 1}.0.0', 'old': '0.0.1'}
        self.new_version = self.versions['new']
        self.status = None
        if WORK.exists():
            run('rm', '-rf', WORK)
        WORK.mkdir(mode=0o700)
        payload = WORK / 'release.bin'
        payload.write_bytes(b'not a real release; the check never downloads it')
        for name, version in self.versions.items():
            src = WORK / f'{name}.json'
            src.write_text(json.dumps([{'os': 'linux', 'arch': 'x86_64', 'version': version, 'file': str(payload),
                                        'url': f'https://127.0.0.1:{PORT}/{version}.tar', 'schemaMin': 0, 'schemaMax': 0,
                                        'notes': f'Notes for {version}'}]))
            run(tool, 'release', src, WORK / f'feed-{name}', '100')
        self.tls()
        (programs / 'upgrade-trust.txt').write_text((WORK / 'feed-new/public-key.txt').read_text())
        (programs / 'upgrade-ca.crt').write_text((WORK / 'ca.crt').read_text())
        (programs / 'update.json').write_text(json.dumps(
            {'feed': f'https://127.0.0.1:{PORT}', 'keyId': 'generated-ci', 'publicKey': 'upgrade-trust.txt', 'feedCa': 'upgrade-ca.crt'}))
        (programs / 'update-seen.json').unlink(missing_ok=True)
        self.serve('new')
        self.server = None
        self.start()

    def tls(self):
        w = WORK
        run('openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', w / 'ca.key', '-out', w / 'ca.crt',
            '-subj', '/CN=upgrade-proof-ca', '-days', '2', '-addext', 'basicConstraints=critical,CA:TRUE')
        run('openssl', 'req', '-newkey', 'rsa:2048', '-nodes', '-keyout', w / 'leaf.key', '-out', w / 'leaf.csr', '-subj', '/CN=127.0.0.1')
        (w / 'ext.cnf').write_text('subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n')
        run('openssl', 'x509', '-req', '-in', w / 'leaf.csr', '-CA', w / 'ca.crt', '-CAkey', w / 'ca.key', '-CAcreateserial',
            '-out', w / 'leaf.crt', '-days', '2', '-extfile', w / 'ext.cnf')

    def serve(self, which):
        live = WORK / 'live'
        tmp = WORK / 'live.tmp'
        tmp.unlink(missing_ok=True)
        tmp.symlink_to(WORK / f'feed-{which}')
        os.replace(tmp, live)
        # Each feed has its own throwaway key, so the trusted key and the saved state follow it.
        (self.programs / 'upgrade-trust.txt').write_text((WORK / f'feed-{which}/public-key.txt').read_text())
        (self.programs / 'update-seen.json').unlink(missing_ok=True)

    def start(self):
        feed = self

        class Handler(SimpleHTTPRequestHandler):
            def do_GET(self):
                if feed.status:
                    self.send_error(feed.status)
                else:
                    super().do_GET()

            def log_message(self, *a):
                pass

        handler = partial(Handler, directory=str(WORK / 'live'))
        self.server = ThreadingHTTPServer(('127.0.0.1', PORT), handler)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(WORK / 'leaf.crt', WORK / 'leaf.key')
        self.server.socket = ctx.wrap_socket(self.server.socket, server_side=True)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def fail(self, status):
        """Answers every request with this HTTP status, as a rate-limited or broken feed does."""
        self.status = status

    def stop(self):
        if self.server:
            self.server.shutdown()
            self.server.server_close()
            self.server = None

    def clean(self):
        self.stop()
        for name in ('update.json', 'update-seen.json', 'upgrade-trust.txt', 'upgrade-ca.crt', 'update-plan-server.json'):
            (self.programs / name).unlink(missing_ok=True)
        run('rm', '-rf', WORK)


def rows(args):
    c = client()
    sign_in(c, json.loads(ACCOUNT.read_text()))
    c.wait('/api/modules/catalog-view', deadline=300)
    open_admin()
    feed = Feed(programs_folder(), args.tool)
    try:
        ctx = {'sql': psql, 'up': feed, 'negative': args.negative}
        checklist = [r for r in core.build_checklist() if r.id in up_rows.ROWS]
        assert {r.id for r in checklist} == up_rows.ROWS, 'the update rows are missing from the checklist'
        core.run_jobs(checklist, c, ctx)
    finally:
        feed.clean()
    out = {'negative': args.negative, 'rows': [r.as_json() for r in checklist], 'detail': {k: v for k, v in (ctx.get('upgrade') or {}).items()
                                                                                              if k in ('version', 'record', 'notices_first', 'notices_second', 'notify_again')}}
    Path(args.out).write_text(json.dumps(out, indent=1))
    for r in out['rows']:
        print(r['id'], r['status'], r['reason'])
    print('detail', json.dumps(out['detail']))
    return 1 if any(r['status'] == core.FAIL for r in out['rows']) else 0


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--tool', required=True)
    p.add_argument('--negative', choices=up_rows.CONTROLS)
    a = ap.parse_args()
    sys.exit({'owner': owner, 'rows': rows}[a.cmd](a))
