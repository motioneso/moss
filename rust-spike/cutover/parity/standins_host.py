"""Host side of the stand-in job batch (part 6s).

Starts a GreenMail mail server in Docker and the Google, Outlook and Plaid stand-ins from
rust-spike/standins, with credentials made fresh for this run. The guest drives the stand-ins through
a small control server, tunnelled to a guest loopback port. Credentials go to the guest in a private
file and are never printed, put in a job payload or written to a result file.
"""
import json
import re
import secrets
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

# Guest loopback ports the stand-ins and the control server appear on (inside 5180-5299 is the host range;
# these are guest-only and never bind on the host).
GUEST_CONTROL, GUEST_GOOGLE, GUEST_OUTLOOK, GUEST_PLAID = 5395, 5396, 5397, 5398
GREENMAIL_IMAGE = 'greenmail/standalone:2.1.0'
DOMAIN = 'greenmail.test'


def make_secrets():
    """Test-only credentials for one run. Nothing here is a real account."""
    return {
        'mailUser': 'u' + secrets.token_hex(4), 'mailPassword': secrets.token_hex(12),
        'googleId': secrets.token_hex(6) + '.apps.example.com', 'googleSecret': secrets.token_hex(12),
        'plaidId': secrets.token_hex(8), 'plaidSecret': secrets.token_hex(12),
        'plaidPrivate': 'plaid-private-' + secrets.token_hex(4),
    }


def claim_port(who):
    return int(subprocess.run(['devports', 'claim', who], check=True, capture_output=True, text=True).stdout.split()[0])


class GreenMail:
    """The mail test server. `stop()` is the stop-greenmail control."""

    def __init__(self, sec, name):
        self.name, self.imap, self.smtp = name, claim_port(name + '-imap'), claim_port(name + '-smtp')
        self.address = f"{sec['mailUser']}@{DOMAIN}"
        opts = ('-Dgreenmail.setup.test.imap -Dgreenmail.setup.test.smtp -Dgreenmail.hostname=0.0.0.0 '
                f"-Dgreenmail.users.login=email -Dgreenmail.users={sec['mailUser']}:{sec['mailPassword']}@{DOMAIN}")
        subprocess.run(['docker', 'run', '-d', '--rm', '--name', name, '-p', f'127.0.0.1:{self.imap}:3143',
                        '-p', f'127.0.0.1:{self.smtp}:3025', '-e', 'GREENMAIL_OPTS=' + opts, GREENMAIL_IMAGE],
                       check=True, capture_output=True)
        end = time.monotonic() + 60
        while not self.login_works(sec['mailPassword']):
            assert time.monotonic() < end, 'GreenMail did not accept its generated login'
            time.sleep(1)
        import smtplib
        while True:
            try:
                with smtplib.SMTP('127.0.0.1', self.smtp, timeout=5) as s:
                    s.noop()
                break
            except (smtplib.SMTPException, OSError):
                assert time.monotonic() < end, 'GreenMail mail intake did not come up'
                time.sleep(1)

    def login_works(self, password):
        import imaplib
        try:
            imaplib.IMAP4('127.0.0.1', self.imap).login(self.address, password)
            return True
        except Exception:
            return False

    def stop(self):
        subprocess.run(['docker', 'rm', '-f', self.name], check=False, capture_output=True)

    def release(self):
        for p in (self.imap, self.smtp):
            subprocess.run(['devports', 'release', str(p)], check=False, capture_output=True)


class Proc:
    """One stand-in process. Its first lines hold the address; its stdin takes commands."""

    def __init__(self, argv, env=None):
        import os
        self.p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  text=True, env={**os.environ, **(env or {})})
        self.lines = []

    def read_until(self, prefix, deadline=30):
        end = time.monotonic() + deadline
        while time.monotonic() < end:
            for ln in self.lines:
                if ln.startswith(prefix):
                    return ln[len(prefix):].strip()
            ln = self.p.stdout.readline()
            if not ln:
                break
            self.lines.append(ln)
        raise AssertionError(f'stand-in never printed {prefix!r}')

    def send(self, line):
        self.p.stdin.write(line + '\n')
        self.p.stdin.flush()

    def ask(self, line, prefix, deadline=20):
        """Sends one command and returns what follows the next output line that starts with `prefix`."""
        self.lines.clear()
        self.send(line)
        end = time.monotonic() + deadline
        while time.monotonic() < end:
            ln = self.p.stdout.readline()
            if not ln:
                break
            if ln.startswith(prefix):
                return ln[len(prefix):].strip()
        raise AssertionError(f'stand-in never answered {line!r} with {prefix!r}')

    def stop(self):
        if self.p.poll() is None:
            self.p.terminate()
            try:
                self.p.wait(10)
            except subprocess.TimeoutExpired:
                self.p.kill()


def port_of(url):
    return int(re.search(r':(\d+)', url.split('//', 1)[-1]).group(1))


class StandIns:
    """Google, Outlook and Plaid stand-ins plus the control server."""

    def __init__(self, bindir, sec):
        bindir = Path(bindir)
        self.google = Proc([str(bindir / 'fake-google')], {'FAKE_GOOGLE_CLIENT_ID': sec['googleId'],
                                                          'FAKE_GOOGLE_CLIENT_SECRET': sec['googleSecret']})
        self.outlook = Proc([str(bindir / 'fake-outlook')])
        self.plaid = Proc([str(bindir / 'fake-plaid')], {'FAKE_PLAID_CLIENT_ID': sec['plaidId'], 'FAKE_PLAID_SECRET': sec['plaidSecret'],
                                                        'FAKE_PLAID_MARKER': 'plaid-' + secrets.token_hex(4),
                                                        'FAKE_PLAID_PRIVATE_MARKER': sec['plaidPrivate']})
        self.google_port = port_of(self.google.read_until('token-url '))
        self.outlook_port = port_of(self.outlook.read_until('endpoint '))
        self.plaid_port = port_of(self.plaid.read_until('endpoint '))
        self.mail = None
        self.by_name = {'google': self.google, 'outlook': self.outlook, 'plaid': self.plaid}
        standins = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def _reply(self, code, body):
                self.send_response(code)
                self.end_headers()
                self.wfile.write(body.encode())

            def do_POST(self):
                n = int(self.headers.get('content-length') or 0)
                line = self.rfile.read(n).decode().strip()
                if self.path == '/read/google':
                    return self._reply(200, standins.google.ask('dump-events', 'events '))
                m = re.fullmatch(r'/(cmd|stop)/(google|outlook|plaid|mail)', self.path)
                if not m:
                    return self._reply(404, 'unknown')
                if m.group(2) == 'mail':
                    standins.mail.stop()
                    return self._reply(200, 'ok')
                target = standins.by_name[m.group(2)]
                if m.group(1) == 'stop':
                    target.stop()
                else:
                    target.send(line)
                self._reply(200, 'ok')

        self.control = ThreadingHTTPServer(('127.0.0.1', 0), H)
        self.control_port = self.control.server_address[1]
        threading.Thread(target=self.control.serve_forever, daemon=True).start()

    def forwards(self):
        """-R arguments that put the stand-ins and the control server on the guest loopback."""
        pairs = [(GUEST_CONTROL, self.control_port), (GUEST_GOOGLE, self.google_port),
                 (GUEST_OUTLOOK, self.outlook_port), (GUEST_PLAID, self.plaid_port)]
        return [a for g, h in pairs for a in ('-R', f'127.0.0.1:{g}:127.0.0.1:{h}')]

    def stop(self):
        self.control.shutdown()
        for p in self.by_name.values():
            p.stop()


def leaks(secret_values, texts):
    """Names of the texts that hold any generated secret. An empty result means nothing leaked."""
    return sorted(name for name, text in texts.items() for v in secret_values if v and v in text)
