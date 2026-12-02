#!/usr/bin/env python3
"""Real HTTPS first-start regression, only on verify-gate's disposable Postgres.

Build the current native dist first; supply MOSS_NATIVE_DIST. No installer command or registry
is used. The Linux package CI exercises the same assertions with the bundled Postgres.
"""
import importlib.util
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import time
import urllib.error

assert os.environ.get('JARVIS_GATE_RUN') == '1', 'Use scripts/run-gate.sh'
root = Path(__file__).resolve().parents[3]
dist = Path(os.environ['MOSS_NATIVE_DIST']).resolve()


def load(name):
    path = root / 'rust-spike/shell/linux-packages' / (name + '.py')
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def private(path, value):
    with open(path, 'x', opener=lambda p, flags: os.open(p, flags, 0o600)) as file:
        json.dump(value, file)


port = subprocess.check_output(['devports', 'claim', 'js457-native-bundle'], text=True).strip()
process = None
proof = Path(os.environ['MOSS_NATIVE_BROWSER_PROOF']) if os.environ.get('MOSS_NATIVE_BROWSER_PROOF') else None
try:
    with tempfile.TemporaryDirectory(prefix='js457-native-') as temporary:
        folder = Path(temporary)
        os.chmod(folder, 0o700)
        tls = folder / 'tls'
        tls.mkdir()
        origin = 'https://localhost:' + port
        subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes',
                        '-keyout', str(tls / 'key.pem'), '-out', str(tls / 'certificate.pem'),
                        '-days', '1', '-subj', '/CN=localhost', '-addext', 'subjectAltName=DNS:localhost'],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.chmod(tls / 'key.pem', 0o600)
        key = secrets.token_hex(32)
        private(folder / 'credentials.json', {
            'app_url': os.environ['MOSS_APP_DATABASE_URL'],
            'auth_url': os.environ['MOSS_AUTH_DATABASE_URL'],
            'auth_secret': secrets.token_urlsafe(48), 'connector_key': key})
        private(folder / 'modules.json', {
            'data': str(folder / 'modules'), 'notes_base': str(folder / 'notes'),
            'producer_url': os.environ['MOSS_APP_DATABASE_URL'],
            'migrations_url': os.environ['MOSS_MIGRATION_DATABASE_URL'],
            'worker_url': os.environ['MOSS_WORKER_DATABASE_URL'], 'connector_key': key})
        private(folder / 'network.json', {
            'listen': '127.0.0.1:' + port, 'origins': [origin],
            'certificate': str(tls / 'certificate.pem'), 'private_key': str(tls / 'key.pem'),
            'credentials': str(folder / 'credentials.json')})
        # Public instance record consumed by the common pinned-certificate HTTP client.
        private(folder / 'running.json', {'origin': origin})
        gate = load('phase7_linux_packages')
        origin, client = gate.opener(folder)
        check = load('check_first_start').check
        env = os.environ | {'MOSS_INSTALL_DATABASE_URL': os.environ['MOSS_BOOTSTRAP_DATABASE_URL']}
        account = {'name': 'Fresh native fixture', 'email': 'native-bundle@example.test',
                   'password': secrets.token_urlsafe(32)}

        def start():
            global process
            process = subprocess.Popen([str(dist / 'moss-server'), 'serve', '--instance', str(folder),
                                        '--web', str(dist / 'web')], env=env,
                                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            deadline = time.monotonic() + 30
            while True:
                try:
                    gate.request(origin, client, '/api/hello')
                    return
                except (OSError, urllib.error.URLError):
                    assert process.poll() is None and time.monotonic() < deadline, 'Native server startup failed'
                    time.sleep(.2)

        start()
        if proof:
            proof.mkdir(parents=True, exist_ok=True)
            browser = 'herdr-browser'

            def browse(*args):
                return subprocess.check_output([browser, *args], text=True,
                    env=os.environ | {'AGENT_BROWSER_ARGS': '--no-sandbox,--force-prefers-reduced-motion',
                                      'AGENT_BROWSER_IGNORE_HTTPS_ERRORS': 'true'})

            browse('open', origin + '/setup')
            browse('wait', '#setup:not([hidden])')
            snapshot = browse('snapshot', '-i')
            (proof / 'owner-setup.txt').write_text(snapshot)
            for label, value in [('Name', account['name']), ('Email', account['email']),
                                 ('Password', account['password'])]:
                browse('find', 'label', label, 'fill', value)
            browse('find', 'role', 'button', 'click', '--name', 'Create owner account')
            browse('wait', '--url', '**/settings/sharing')
            gate.request(origin, client, '/api/auth/sign-in/email', {
                'email': account['email'], 'password': account['password']})
        else:
            gate.request(origin, client, '/api/auth/sign-up/email', account)
        before = check(gate, origin, client)
        stored = json.loads((folder / 'modules.json').read_text())
        assert stored.get('admin_user_id'), 'Owner setup did not record the module administrator'
        process.terminate()
        process.wait(timeout=30)
        start()
        gate.request(origin, client, '/api/auth/sign-in/email', {
            'email': account['email'], 'password': account['password']})
        assert check(gate, origin, client) == before, 'Restart changed installed versions'
        print('PASS: owner setup recorded the module administrator; restart preserved modules', flush=True)
        if proof:
            (proof / 'origin.txt').write_text(origin)
            print('Browser proof ready; create finish in the proof folder after inspection', flush=True)
            deadline = time.monotonic() + 1200
            while not (proof / 'finish').exists():
                assert time.monotonic() < deadline, 'Browser proof did not finish'
                time.sleep(1)
            browse('close')
finally:
    if process is not None and process.poll() is None:
        process.terminate()
        process.wait(timeout=30)
    subprocess.run(['devports', 'release', port], check=True)
