"""Additional real servers sharing the same program selector (Ben's 2026-11-28 ruling)."""
import http.cookiejar
import json
import os
from pathlib import Path
import secrets
import ssl
import subprocess
import urllib.request

EXE = '.exe' if os.name == 'nt' else ''


class Peers:
    def __init__(self, runner, command, expect, wait):
        self.r, self.command, self.expect, self.wait = runner, command, expect, wait
        self.members = []

    def auth(self, member, path, body=None, fresh=False):
        opener = member['opener']
        if fresh:
            opener = urllib.request.build_opener(urllib.request.HTTPSHandler(context=ssl._create_unverified_context()),
                                                urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
            member['opener'] = opener
        origin = member['origin']
        request = urllib.request.Request(origin + path, data=json.dumps(body).encode() if body is not None else None,
                                         headers={'Origin': origin, 'Content-Type': 'application/json'})
        with opener.open(request, timeout=60) as response:
            self.expect(response.status == 200, 'other server authenticated route succeeded')
            return json.load(response)

    def setup(self, old):
        r = self.r
        for index, name in enumerate(['peer', 'stopped']):
            folder = r.root / name
            port = r.args.peer_port + index
            r.boot_instance(old, folder, port)
            child = r.spawn([r.programs / ('moss-launcher' + EXE), 'service-run', folder])
            self.wait(lambda: (folder / 'running.json').exists(), 'other N server starts', child)
            member = dict(folder=folder, origin=f'https://127.0.0.1:{port}', child=child,
                          password=secrets.token_urlsafe(32), marker=secrets.token_hex(16))
            member['opener'] = urllib.request.build_opener(urllib.request.HTTPSHandler(context=ssl._create_unverified_context()),
                                                         urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
            self.auth(member, '/api/auth/sign-up/email', {'name': 'Peer proof', 'email': 'peer@example.test', 'password': member['password']})
            member['before'] = self.auth(member, '/api/me')
            member['planted'] = json.loads(self.command([r.tool('backup-fixture'), 'plant', '--instance', folder,
                                                        '--canary', 'https://127.0.0.1:1/never', '--marker', member['marker']]))
            self.members.append(member)
            if name == 'stopped':
                (folder / 'service-stopped').write_text('Stopped by owner')
                pid = json.loads((folder / 'running.json').read_text())['pid']
                (folder / 'stop-request').write_text(str(pid))
                self.expect(child.wait(timeout=90) == 0, 'other server can be stopped before update')
                self.expect(not (folder / 'database/db/postmaster.pid').exists(), 'stopped other database is stopped')

    def fenced(self, old):
        for member in self.members:
            folder = member['folder']
            self.expect((folder / 'update-fenced').is_file() and not (folder / 'running.json').exists(),
                        'every other server stays fenced during the snapshot')
            late = subprocess.run([self.r.tool('backup-fixture'), 'write', '--instance', folder, '--name', 'late', '--hold-ms', '0'],
                                  capture_output=True, text=True, timeout=15)
            self.expect(late.returncode != 0 and 'app_update_in_progress' in late.stdout,
                        'other server late writes are refused throughout staging')

    @staticmethod
    def same_path(left, right):
        def normalize(value):
            return os.path.normcase(os.path.normpath(str(value))).removeprefix('\\\\?\\')
        return normalize(left) == normalize(right)

    def observe_activation(self, updater):
        records = self.r.records()
        steps = [r['step'] for r in records]
        # Check the whole cohort at the first new server, before sending any new writes.
        for member in self.members:
            folder = member['folder']
            self.expect(all(any(r['step'] == step and self.same_path(r['data'].get('instance', ''), folder)
                                for r in records[:steps.index('program-selected')])
                            for step in ['snapshot', 'restored', 'migrated', 'checked', 'staged-database-stopped', 'cluster-selected']),
                        'every local server is staged and checked before the shared switch')
        live = self.members[0]['folder']
        self.wait(lambda: (live / 'running.json').exists(), 'other new consumer starts', updater, 600)
        self.expect(any(r['step'] == 'activated' for r in self.r.records()),
                    'activation is durable before any other new consumer starts')

    def verify(self, old):
        r = self.r
        for member in self.members:
            folder = member['folder']
            if folder.name == 'stopped':
                self.expect((folder / 'service-stopped').exists() and not (folder / 'running.json').exists()
                            and not (folder / 'database/db/postmaster.pid').exists(), 'stopped server stays stopped after activation')
                (folder / 'service-stopped').unlink()
                child = r.spawn([r.programs / ('moss-launcher' + EXE), 'service-run', folder])
                self.wait(lambda: (folder / 'running.json').exists(), 'staged stopped server starts on demand', child)
            self.expect(self.auth(member, '/api/me') == member['before'], 'other server session survives')
            self.auth(member, '/api/auth/sign-in/email', {'email': 'peer@example.test', 'password': member['password']}, fresh=True)
            self.expect(self.auth(member, '/api/me') == member['before'], 'other server fresh sign-in survives')
            self.command([r.tool('update-probe'), 'verify', folder, member['planted']['sha256'], member['marker']])
            self.expect(True, 'other server data and migration survive')
            retained = next(r.root.glob('update-*/retained/*/' + folder.name))
            self.expect((retained / 'database/db/PG_VERSION').exists() and (retained / 'update-fenced').exists()
                        and not (retained / 'database/db/postmaster.pid').exists(), 'other original cluster remains stopped and fenced')
            stale = subprocess.run([old / ('moss-server' + EXE), '--network', folder / 'network.json', '--web', old / 'web'],
                                   capture_output=True, timeout=15)
            self.expect(stale.returncode != 0 and b'app_update_generation_mismatch' in stale.stderr,
                        'old program refuses a different instance generation before startup')
            for args in [['lifecycle-module', '--instance', folder],
                         ['apply-module-package', folder, '00000000-0000-0000-0000-000000000001']]:
                child = subprocess.run([old / ('moss-server' + EXE), *args], stdin=subprocess.DEVNULL,
                                       capture_output=True, timeout=15)
                self.expect(child.returncode != 0 and b'app_update_generation_mismatch' in child.stderr,
                            'old detached child refuses a different generation before reading input')
