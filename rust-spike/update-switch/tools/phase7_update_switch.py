#!/usr/bin/env python3
"""phase7_update_switch: two signed native packages, real HTTPS auth and private clusters.

Uses only fresh fixture folders. No desktop or real update/signing service is involved.
"""
import argparse
import functools
import http.cookiejar
import http.server
import json
import os
from pathlib import Path
import platform
import re
import secrets
import shutil
import ssl
import stat
import subprocess
import sys
import tarfile
import threading
import time
import urllib.request

from shared_instances import Peers

REPO = Path(__file__).resolve().parents[3]
EXE = '.exe' if os.name == 'nt' else ''


def expect(value, label):
    if not value:
        raise AssertionError(label)
    print('PASS:', label, flush=True)


def command(argv, **kwargs):
    done = subprocess.run(list(map(str, argv)), capture_output=True, text=True, timeout=1200, **kwargs)
    # Commands here can hold generated credentials. Never forward arbitrary output on failure.
    if done.returncode:
        raise AssertionError(f'{Path(argv[0]).name} failed with exit {done.returncode}')
    return done.stdout


def build():
    env = dict(os.environ, CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0', CARGO_INCREMENTAL='0')
    env.setdefault('CARGO_BUILD_JOBS', '1')
    for manifest, packages in [('rust-spike/Cargo.toml', ['-p', 'bundled-db', '-p', 'moss-backup', '-p', 'keystore', '--bins']),
                                ('rust-spike/shell/Cargo.toml', ['-p', 'moss-launcher', '-p', 'moss-server', '--bins', '--examples']),
                                ('rust-spike/module-host/Cargo.toml', ['--example', 'signed_registry']),
                                ('rust-spike/app-update/Cargo.toml', ['--bin', 'moss-app-update']),
                                ('rust-spike/update-switch/Cargo.toml', ['--bins'])]:
        argv = ['cargo', '+1.95.0', 'build', '--locked', '--manifest-path', str(REPO / manifest), *packages]
        print('COMMAND:', subprocess.list2cmdline(argv), flush=True)
        done = subprocess.run(argv, env=env)
        print('EXIT:', done.returncode, flush=True)
        done.check_returncode()


# Product error text that names a cause. Only these fixed words and an OS error number are printed.
CAUSES = ['stop request:', 'lock file:', 'names no running supervisor', 'is still running',
          'another supervisor', 'no free port', 'migrations:', 'database-exited', 'access is denied']


def causes(*texts):
    found = []
    for text in texts:
        if isinstance(text, bytes):
            text = text.decode(errors='replace')
        found += [cause for cause in CAUSES if cause in text.lower()]
        found += ['os error ' + code for code in re.findall(r'os error (\d+)', text)]
    return ', '.join(dict.fromkeys(found)) or 'no known cause'


def child_causes(process):
    argv = list(map(str, process.args))
    logs = [Path(process.moss_log)] if hasattr(process, 'moss_log') else []
    if argv[1:2] == ['service-run']:
        logs.append(Path(argv[2]) / 'database.log')
    return causes(*[log.read_bytes() for log in logs if log.exists()])


def wait_until(check, label, process=None, seconds=240):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        if check():
            return
        if process is not None and process.poll() is not None:
            print('CHILD EXIT:', process.returncode, child_causes(process), flush=True)
            raise AssertionError(label + f' (process exited {process.returncode})')
        time.sleep(.05)
    raise AssertionError(label + ' (deadline)')


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def feed_certificate(root, openssl):
    # Relocated Windows OpenSSL needs an explicit config, as in the real launcher.
    config = root / 'feed-openssl.cnf'
    config.write_text('# Default provider only\n')
    env = dict(os.environ, OPENSSL_CONF=str(config))
    # Use a distinct server leaf: Rustls refuses a CA certificate as an endpoint.
    command([*openssl, 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', root / 'feed-ca.key', '-out', root / 'feed-ca.crt', '-days', '1', '-subj', '/CN=Update proof CA', '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,keyCertSign,cRLSign'], env=env)
    command([*openssl, 'req', '-newkey', 'rsa:2048', '-nodes', '-keyout', root / 'feed.key', '-out', root / 'feed.csr', '-subj', '/CN=localhost'], env=env)
    extensions = root / 'feed.ext'
    extensions.write_text('basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n')
    command([*openssl, 'x509', '-req', '-in', root / 'feed.csr', '-CA', root / 'feed-ca.crt', '-CAkey', root / 'feed-ca.key', '-CAcreateserial', '-out', root / 'feed.crt', '-days', '1', '-extfile', extensions], env=env)


class Runner:
    def __init__(self, args):
        self.args = args
        self.root = args.scratch.resolve()
        assert not self.root.exists(), 'Use a new task-owned scratch folder'
        self.root.mkdir(parents=True)
        if os.name != 'nt':
            self.root.chmod(0o700)
        self.bin = args.bin.resolve()
        self.instance = self.root / 'instance'
        self.programs = self.root / 'programs'
        self.children = []
        self.server = None
        self.updater = None
        self.feed = None
        self.log_handles = []

    @staticmethod
    def remove_fixture(folder):
        # Python 3.12 raises if a runtime cleanup removes an enumerated child first.
        # Match 3.13's missing-child behavior, but keep every other error visible.
        def missing_child(operation, name, error):
            # Windows will not delete the read-only files a module install leaves.
            if os.name == 'nt' and isinstance(error, PermissionError) and not os.access(name, os.W_OK):
                os.chmod(name, stat.S_IWRITE)
                operation(name)
            elif not isinstance(error, FileNotFoundError) or Path(name) == folder:
                raise error
        shutil.rmtree(folder, onexc=missing_child)

    def tool(self, name):
        return self.bin / (name + EXE)

    def spawn(self, argv, **kwargs):
        log = open(self.root / f'child-{len(self.children)}.log', 'wb')
        self.log_handles.append(log)
        child = subprocess.Popen(list(map(str, argv)), stdin=subprocess.DEVNULL, stdout=log, stderr=log, **kwargs)
        child.moss_log = log.name
        self.children.append(child)
        return child

    def auth(self, path, body=None, opener=None):
        opener = opener or self.opener
        request = urllib.request.Request(self.origin + path, data=json.dumps(body).encode() if body is not None else None,
                                         headers={'Origin': self.origin, 'Content-Type': 'application/json'})
        with opener.open(request, timeout=60) as response:
            expect(response.status == 200, path + ' succeeded')
            return json.load(response)

    def records(self):
        return [json.loads(line) for line in self.journal.read_text().split('\n')[:-1]]

    def setup(self):
        old = self.programs / 'versions/7.0.0'
        old.mkdir(parents=True)
        for name in ('moss-launcher', 'moss-server', 'moss-db'):
            shutil.copy2(self.tool(name), old / (name + EXE))
        shutil.copy2(self.tool('moss-launcher'), self.programs / ('moss-launcher' + EXE))
        shutil.copytree(self.args.postgres, old / 'postgres')
        (old / 'web').mkdir()
        # The real sign-in page, so the trial looks for every file a release must ship.
        shutil.copy2(REPO / 'rust-spike/shell/assets/index.html', old / 'web/index.html')
        for name in ('icon.svg', 'app.css', 'boot-theme.js', 'app.js', 'app_bg.wasm',
                     'package-sections.js', 'goals-today.mjs'):
            (old / 'web' / name).write_text('')
        source = (REPO / 'rust-spike/bundled-db/src/migrate.rs').read_text()
        folders = re.findall(r'"([^"]+)"', re.search(r'pub const FOLDERS:.*?= \[(.*?)\];', source, re.S)[1])
        folders += [re.search(r'const BOOTSTRAP: &str = "([^"]+)";', source)[1]]
        # Package schema reservations are part of the installed migration contract too.
        for folder in folders:
            target = old / 'schema' / folder
            target.mkdir(parents=True)
            for file in (REPO / folder).iterdir():
                if file.is_file() and file.suffix in ('.sql', '.mjs'):
                    shutil.copy2(file, target / file.name)
        for name in ('modules',):
            for file in (REPO / name).glob('*/sql/*.sql'):
                target = old / 'schema' / file.relative_to(REPO)
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(file, target)
        if os.name == 'nt':
            openssl = Path(r'C:\Program Files\Git\mingw64\bin')
            if not (openssl / 'openssl.exe').exists():
                openssl = Path(r'C:\Program Files\Git\usr\bin')
            (old / 'openssl').mkdir()
            for file in [openssl / 'openssl.exe', *openssl.glob('*.dll')]:
                shutil.copy2(file, old / 'openssl' / file.name)
            (old / 'openssl/openssl.cnf').write_text('# Default provider only\n')
        self.make_feed(old, 0)
        self.install_signed_initial(old)
        (self.programs / 'current').write_text('7.0.0')
        self.boot_instance(old, self.instance, self.args.port, relative_test=True)
        self.server = self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', self.instance])
        wait_until(lambda: (self.instance / 'running.json').exists(), 'N HTTPS ready', self.server)
        self.origin = f'https://127.0.0.1:{self.args.port}'
        context = ssl._create_unverified_context()  # Generated local server only; feed trust below is verified.
        self.cookies = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPSHandler(context=context), urllib.request.HTTPCookieProcessor(self.cookies))
        self.password = secrets.token_urlsafe(32)
        account = {'name': 'Update proof', 'email': 'update-proof@example.test', 'password': self.password}
        self.auth('/api/auth/sign-up/email', account)
        before = self.auth('/api/me')
        self.marker = secrets.token_hex(16)
        planted = json.loads(command([self.tool('backup-fixture'), 'plant', '--instance', self.instance, '--canary', 'https://127.0.0.1:1/never', '--marker', self.marker]))
        self.setup_peers(old)
        schema = int(command([self.tool('update-probe'), 'schema', self.instance]))
        plan = self.root / 'apply.json'
        pause = self.root / 'snapshot.pause'
        plan.write_text(json.dumps(dict(programs=str(self.programs), instance=str(self.instance), feed=self.feed_url,
                                        keyId='generated-ci', publicKey=str(self.root / 'trust.txt'), feedCa=str(self.root / 'feed-ca.crt'), pauseAfterSnapshot=str(pause))))
        self.preflight_controls(plan, schema)
        return old, plan, pause, before, account, planted, context

    def setup_peers(self, old):
        self.peers = Peers(self, command, expect, wait_until)
        self.peers.setup(old)

    def main(self):
        old, plan, pause, before, account, planted, context = self.setup()
        held, release = self.root / 'writer-held', self.root / 'writer-release'
        draining = self.spawn([self.tool('update-probe'), 'hold-consumer', self.instance, held, release])
        wait_until(held.exists, 'existing native writer entered', draining)
        updater = self.spawn([self.tool('moss-update'), 'apply', plan])
        self.updater = updater
        wait_until(lambda: self.server.poll() is not None, 'old service stops', updater)
        self.journal = next(self.root.glob('update-*/journal.jsonl'))
        until = time.monotonic() + 5
        while time.monotonic() < until and updater.poll() is None and not any(r['step'] == 'consumers-stopped' for r in self.records()):
            time.sleep(.05)
        expect(updater.poll() is None and not any(r['step'] == 'consumers-stopped' for r in self.records()) and not pause.exists(), 'snapshot waits for the existing native writer to drain')
        release.write_text('finish')
        expect(draining.wait(timeout=30) == 0, 'existing writer finishes before snapshot')
        wait_until(pause.exists, 'update reaches snapshot', updater, 600)
        self.journal = next(self.root.glob('update-*/journal.jsonl'))
        late = subprocess.run([self.tool('backup-fixture'), 'write', '--instance', self.instance, '--name', 'late', '--hold-ms', '0'], capture_output=True, text=True, timeout=15)
        expect(late.returncode != 0 and 'app_update_in_progress' in late.stdout, 'a write attempted after snapshot is refused with a clear error')
        expect(not (self.instance / 'vault/notes/late.txt').exists(), 'refused late write created no file')
        command([self.tool('update-probe'), 'refused', self.instance])
        # A direct old worker launch must refuse, as must a queued service start.
        direct = subprocess.run([old / ('moss-server' + EXE), 'lifecycle-module', '--instance', self.instance], capture_output=True, timeout=15)
        expect(direct.returncode != 0 and b'app_update_in_progress' in direct.stderr, 'old worker restart refuses the update fence')
        package_child = subprocess.run([old / ('moss-server' + EXE), 'apply-module-package', self.instance, '00000000-0000-0000-0000-000000000001'], stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
        expect(package_child.returncode != 0 and b'app_update_in_progress' in package_child.stderr, 'positional package child refuses before reading input')
        direct_network = subprocess.run([old / ('moss-server' + EXE), '--network', self.instance / 'network.json', '--web', old / 'web'], capture_output=True, timeout=15)
        expect(direct_network.returncode != 0 and b'app_update_in_progress' in direct_network.stderr, 'direct network startup refuses the update fence')
        expect((self.programs / 'current').read_text().strip() == '7.0.0', 'N stays selected before activation')
        self.peers.fenced(old)
        pause.unlink()
        # Observe the first real new consumer, before sending sign-in (which itself writes).
        wait_until(lambda: (self.instance / 'running.json').exists(), 'new consumer starts', updater, 600)
        expect(any(r['step'] == 'activated' for r in self.records()), 'activation is durable before the first new consumer starts')
        self.peers.observe_activation(updater)
        expect(updater.wait(timeout=120) == 0, 'apply completed')
        self.peers.verify(old)
        expect((self.programs / 'current').read_text().strip() == '7.1.0', 'N+1 program selected')
        expect(self.auth('/api/me') == before, 'existing signed-in account survives')
        fresh = urllib.request.build_opener(urllib.request.HTTPSHandler(context=context), urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
        self.auth('/api/auth/sign-in/email', {'email': account['email'], 'password': self.password}, fresh)
        expect(self.auth('/api/me', opener=fresh) == before, 'fresh sign-in survives')
        command([self.tool('update-probe'), 'verify', self.instance, planted['sha256'], self.marker])
        expect(True, 'planted database row, attachment and harmless N+1 migration survive')
        expect((self.instance / 'vault/notes/drained.txt').read_bytes() == b'writer drained before snapshot', 'write completed during drain survives the switch')
        retained = next(self.root.glob('update-*/retained/*/instance'))
        expect(old.is_dir() and (retained / 'database/db/PG_VERSION').is_file(), 'old program folder and cluster remain')
        expect((retained / 'update-fenced').exists() and not (retained / 'running.json').exists(), 'old cluster remains stopped and fenced')
        expect(not (retained / 'database/db/postmaster.pid').exists(), 'old Postgres is stopped')
        steps = [r['step'] for r in self.records()]
        expect(steps.index('activated') < steps.index('consumers-started'), 'journal records activation before consumer completion')
        print('phase7_update_switch PASS', flush=True)

    def boot_instance(self, old, folder, port, relative_test=False):
        command([self.bin / 'examples' / ('instance-fixture' + EXE), old, folder, port])
        # Set up the real headless key-file route before the first server start.
        database_command = [old / ('moss-db' + EXE), 'up', '--root', folder / 'database', '--pg', old / 'postgres', '--repo', old / 'schema']
        if os.name == 'nt':
            # The real launcher saved this port in every database credential URL.
            fixed_port = int((folder / 'database.port').read_text().strip())
            database_command += ['--port-range', f'{fixed_port}-{fixed_port}']
        database = self.spawn(database_command)
        wait_until(lambda: self.db_ready(folder), 'N database ready', database)
        if os.name == 'nt':
            status = json.loads(command([self.tool('moss-db'), 'status', '--root', folder / 'database']))
            expect(status['endpoint']['port'] == fixed_port, 'Windows database reuses its saved credential port')
        key = self.root / 'keys' / (folder.name + '.key')
        key.parent.mkdir(exist_ok=True)
        command([self.tool('key-custody'), 'setup-headless', '--root', folder, '--key-file', key, '--mode', 'missing'], input='SAVED\n')
        config = json.loads((folder / 'network.json').read_text())
        config['credentials'] = str(folder / 'key-bundle.json')
        (folder / 'network.json').write_text(json.dumps(config))
        if os.name != 'nt':
            (folder / 'network.json').chmod(0o600)
        if relative_test:
            # Exercise the supported bare filename form before the update fence exists.
            relative = self.spawn([old / ('moss-server' + EXE), '--network', 'network.json', '--web', old / 'web'], cwd=folder)
            def relative_ready():
                try:
                    with urllib.request.urlopen(f'https://127.0.0.1:{port}/', context=ssl._create_unverified_context(), timeout=2) as response:
                        return response.status == 200
                except OSError:
                    return False
            wait_until(relative_ready, 'relative network path starts an unfenced server', relative)
            expect(True, 'relative network path starts an unfenced server')
            relative.terminate()
            relative.wait(timeout=30)
        command([old / ('moss-db' + EXE), 'stop', '--root', folder / 'database'])
        database.wait(timeout=60)

    def preflight_controls(self, plan, schema):
        original_pid = json.loads((self.instance / 'running.json').read_text())['pid']
        source = self.root / 'release.json'
        original = json.loads(source.read_text())
        saved = {name: (self.feed_root / name).read_bytes() for name in ['index.json', 'index.json.sig']}
        trust = (self.root / 'trust.txt').read_bytes()
        def rejected(stage, label):
            before = set(self.root.glob('update-*/journal.jsonl'))
            done = subprocess.run([self.tool('moss-update'), 'apply', plan], capture_output=True, timeout=180)
            created = set(self.root.glob('update-*/journal.jsonl')) - before
            steps = [json.loads(line)['step'] for file in created for line in file.read_text().split('\n')[:-1]]
            refused = done.returncode != 0 and not (self.instance / 'update-fenced').exists() and steps and steps[-1] == stage
            if not refused:
                codes = [code for code in ['app_update_verify_failed', 'app_update_failed_rolled_back', 'app_update_recovery_needed']
                         if code.encode() in done.stderr]
                print('PREFLIGHT STATE:', json.dumps(dict(exit=done.returncode, steps=steps, codes=codes,
                      pending=(self.programs / 'update-pending.json').exists(), fenced=(self.instance / 'update-fenced').exists())), flush=True)
            expect(refused, label + ' refused before shutdown at the intended gate')
        (self.feed_root / 'index.json.sig').write_text('invalid-signature')
        rejected('feed-received', 'bad feed signature')
        expect(json.loads((self.instance / 'running.json').read_text())['pid'] == original_pid, 'bad signature kept N running')
        self.auth('/api/me')
        (self.feed_root / 'index.json.sig').write_bytes(saved['index.json.sig'])
        for field, value, label in [('os', 'windows' if original[0]['os'] != 'windows' else 'linux', 'wrong OS'),
                                    ('arch', 'aarch64' if original[0]['arch'] != 'aarch64' else 'x86_64', 'wrong architecture'),
                                    ('schemaMin', schema + 1, 'incompatible schema')]:
            inputs = [dict(original[0])]
            inputs[0][field] = value
            source.write_text(json.dumps(inputs))
            output = self.root / ('refused-' + field)
            command([self.tool('moss-app-update'), 'release', source, output, '1'])
            for name in ['index.json', 'index.json.sig']:
                shutil.copy2(output / name, self.feed_root / name)
            shutil.copy2(output / 'public-key.txt', self.root / 'trust.txt')
            rejected('feed-received', label)
            expect(json.loads((self.instance / 'running.json').read_text())['pid'] == original_pid, 'refused preflight kept N running')
            self.auth('/api/me')
        for name, data in saved.items():
            (self.feed_root / name).write_bytes(data)
        (self.root / 'trust.txt').write_bytes(trust)
        source.write_text(json.dumps(original))
        package = self.feed_root / '7.1.0.tar'
        with package.open('r+b') as file:
            byte = file.read(1)
            file.seek(0)
            file.write(bytes([byte[0] ^ 1]))
        try:
            rejected('download-intent', 'damaged signed artifact')
            self.auth('/api/me')
        finally:
            with package.open('r+b') as file:
                file.write(byte)
        # Failed preflights each have their own journal. Select the later snapshot journal only.
        for folder in self.root.glob('update-*'):
            shutil.rmtree(folder)

    def db_ready(self, folder):
        done = subprocess.run([self.tool('moss-db'), 'status', '--root', folder / 'database'], capture_output=True, timeout=10)
        try:
            status = json.loads(done.stdout)
            return status.get('supervisor_pid') is not None and status.get('endpoint') is not None
        except ValueError:
            return False

    def install_signed_initial(self, old):
        target_os = {'Linux': 'linux', 'Darwin': 'macos', 'Windows': 'windows'}[platform.system()]
        arch = {'AMD64': 'x86_64', 'arm64': 'aarch64'}.get(platform.machine(), platform.machine())
        package = self.root / '7.0.0.tar'
        source = self.root / 'initial-release.json'
        source.write_text(json.dumps([dict(os=target_os, arch=arch, version='7.0.0', url=self.feed_url + '/7.0.0.tar', file=str(self.feed_root / '7.0.0.tar'), schemaMin=0, schemaMax=9998)]))
        signed = self.feed_root / 'initial'
        command([self.tool('moss-app-update'), 'release', source, signed, '1'])
        downloaded = self.root / 'initial-download'
        downloaded.mkdir()
        context = ssl.create_default_context(cafile=str(self.root / 'feed-ca.crt'))
        for name in ['index.json', 'index.json.sig', '7.0.0.tar']:
            url = self.feed_url + ('/' if name.endswith('.tar') else '/initial/') + name
            destination = package if name.endswith('.tar') else downloaded / name
            with urllib.request.urlopen(url, context=context, timeout=120) as response, destination.open('wb') as output:
                shutil.copyfileobj(response, output)
        command([self.tool('moss-app-update'), 'check', downloaded, 'generated-ci', signed / 'public-key.txt', self.root / 'initial-seen.json', '0', package])
        # Install the package whose signature and digest were just checked, before any data exists.
        shutil.rmtree(old)
        old.mkdir()
        with tarfile.open(package) as archive:
            archive.extractall(old, filter='data')
        expect(True, 'N installed from a verified signed test build')

    def make_feed(self, old, schema):
        self.feed_root = self.root / 'feed'
        self.feed_root.mkdir()
        candidate = self.root / 'candidate'
        shutil.copytree(old, candidate)
        migration = candidate / 'schema/packages/settings/sql/9998_phase7_update_proof.sql'
        migration.write_text('CREATE TABLE app.phase7_update_proof (value integer);\nINSERT INTO app.phase7_update_proof VALUES (1);\n')
        target_os = {'Linux': 'linux', 'Darwin': 'macos', 'Windows': 'windows'}[platform.system()]
        arch = {'AMD64': 'x86_64', 'arm64': 'aarch64'}.get(platform.machine(), platform.machine())
        for folder, version in [(old, '7.0.0'), (candidate, '7.1.0')]:
            (folder / 'build.json').write_text(json.dumps(dict(version=version, os=target_os, arch=arch)))
            with tarfile.open(self.feed_root / (version + '.tar'), 'w') as archive:
                for file in sorted(folder.rglob('*')):
                    if file.is_file():
                        archive.add(file, arcname=file.relative_to(folder), recursive=False)
        openssl = [str(old / 'openssl/openssl.exe')] if os.name == 'nt' else ['openssl']
        feed_certificate(self.root, openssl)
        self.feed = http.server.ThreadingHTTPServer(('127.0.0.1', self.args.feed_port), functools.partial(Quiet, directory=str(self.feed_root)))
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(self.root / 'feed.crt', self.root / 'feed.key')
        self.feed.socket = context.wrap_socket(self.feed.socket, server_side=True)
        threading.Thread(target=self.feed.serve_forever, daemon=True).start()
        self.feed_url = f'https://127.0.0.1:{self.args.feed_port}'
        inputs = [dict(os=target_os, arch=arch, version='7.1.0', url=self.feed_url + '/7.1.0.tar', file=str(self.feed_root / '7.1.0.tar'), schemaMin=schema, schemaMax=9998)]
        source = self.root / 'release.json'
        source.write_text(json.dumps(inputs))
        output = self.root / 'signed'
        command([self.tool('moss-app-update'), 'release', source, output, '1'])
        for name in ['index.json', 'index.json.sig']:
            shutil.copy2(output / name, self.feed_root / name)
        shutil.copy2(output / 'public-key.txt', self.root / 'trust.txt')
        # Trust is installed outside the downloaded feed, never read from it by apply.
        shutil.rmtree(candidate)

    def stop_fixture(self):
        stopped = True
        # Re-read paths on every pass: a detached helper may only just have started.
        for folder in [self.instance, self.root / 'peer', self.root / 'stopped', *self.root.glob('update-*/staged/*/*'), *self.root.glob('update-*/retained/*/*')]:
            running = folder / 'running.json'
            if running.exists():
                try:
                    (folder / 'service-stopped').write_text('fixture cleanup')
                    (folder / 'stop-request').write_text(str(json.loads(running.read_text())['pid']))
                    wait_until(lambda: not running.exists(), 'cleanup stops HTTPS', seconds=15)
                except (OSError, ValueError, AssertionError) as error:
                    print('STOP FIXTURE: HTTPS server,', type(error).__name__, getattr(error, 'errno', None), flush=True)
                    stopped = False
            if (folder / 'database').exists():
                try:
                    done = subprocess.run([self.tool('moss-db'), 'stop', '--root', folder / 'database'], capture_output=True, timeout=15)
                    if done.returncode:
                        print('STOP FIXTURE: database, exit', done.returncode, causes(done.stdout, done.stderr), flush=True)
                        stopped = False
                except (OSError, subprocess.TimeoutExpired) as error:
                    print('STOP FIXTURE: database,', type(error).__name__, flush=True)
                    stopped = False
        return stopped

    def close(self):
        # A failing control can leave apply running. Stop it before dismantling its databases.
        if self.updater is not None and self.updater.poll() is None:
            try:
                self.updater.kill()
                self.updater.wait(timeout=60)
            except (OSError, subprocess.TimeoutExpired):
                pass  # The tracked children still need to be stopped below.
        until = time.monotonic() + 180
        last_error = None
        while True:
            stopped = self.stop_fixture()
            for child in self.children:
                try:
                    if child.poll() is None:
                        child.kill()
                    child.wait(timeout=15)
                except (OSError, subprocess.TimeoutExpired):
                    stopped = False
            if self.feed:
                self.feed.shutdown()
                self.feed.server_close()
                self.feed = None
            for handle in self.log_handles:
                handle.close()
            if stopped:
                try:
                    # Generated credentials and data are removed, never uploaded as proof.
                    self.remove_fixture(self.root)
                    return
                except OSError as error:
                    last_error = error
            if time.monotonic() >= until:
                if last_error is not None:
                    raise last_error
                raise TimeoutError('Fixture consumers did not stop')
            time.sleep(1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scratch', type=Path, required=True)
    parser.add_argument('--postgres', type=Path, default=os.environ.get('PHASE7_BACKUP_POSTGRES'))
    parser.add_argument('--bin', type=Path, default=Path(os.environ.get('CARGO_TARGET_DIR', '')) / 'debug')
    parser.add_argument('--port', type=int, default=5196)
    parser.add_argument('--peer-port', type=int, default=5198)
    parser.add_argument('--feed-port', type=int, default=5197)
    parser.add_argument('--no-build', action='store_true')
    args = parser.parse_args()
    assert os.environ.get('RUSTUP_HOME'), 'Set RUSTUP_HOME explicitly'
    assert args.postgres and args.postgres.is_dir(), 'Supply pinned --postgres bundle'
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'This full journey runs on disposable CI, never the memory-limited box'
    if not args.no_build:
        build()
    runner = None
    try:
        runner = Runner(args)
        runner.main()
    except Exception as error:
        if runner is None:
            print('phase7_update_switch SETUP:', type(error).__name__, flush=True)
            raise SystemExit(2) from None
        else:
            print('phase7_update_switch FAIL:', str(error), flush=True)
            # Fixed boundary names only. Never forward subprocess logs or journal data.
            for file in sorted(runner.root.glob('update-*/journal.jsonl')):
                steps = [json.loads(line)['step'] for line in file.read_text().split('\n')[:-1]]
                print('UPDATE BOUNDARIES:', ', '.join(step for step in steps if re.fullmatch('[a-z-]+', step)), flush=True)
            for file in sorted(runner.root.glob('child-*.log')):
                for reason in re.findall(r'^moss-update: the trial start (failed: [a-z_]+|ran out of time)$', file.read_text(errors='replace'), re.M):
                    print('UPDATE TRIAL:', reason, flush=True)
        raise SystemExit(1) from None
    finally:
        if runner is not None:
            try:
                runner.close()
            except Exception as error:
                print('phase7_update_switch CLEANUP:', type(error).__name__, flush=True)
                raise SystemExit(2) from None


if __name__ == '__main__':
    main()
