"""F39 adapters for an installed, disposable Windows debug fixture package.

Host peers stay on the host; raw TCP relays expose them on guest loopback.
This runner never installs tools, edits Defender, or starts a VM. Its row result
alone is not qualification: every row also needs its own saved-effect control
and attributed peer receipts. See WINDOWS-DEBUG.md.
"""
import argparse
import contextlib
from email.utils import formatdate
import imaplib
import json
import os
from pathlib import Path
import secrets
import shutil
import smtplib
import ssl
import sys
import time
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs
import guest_push
import guest_setup_writes
import guest_windows
import guest_windows_jobs
import job_rows_fixtures as fixtures
import job_rows_push as push
import job_rows_standins as standins
import parity_core as core
from guest_tcp_relay import Relay

ROWS = frozenset(standins.GOOGLE_ROWS | standins.OUTLOOK_ROWS | standins.PLAID_ROWS | push.ROWS | {
    'job:calendar:calendar-day-plan-apply', 'job:meetings:meetings.recording-notice',
})
# Fixed ports belong only to the disposable guest. Tests inject claimed host ports.
PORTS = {'control': 5395, 'google': 5396, 'outlook': 5397, 'plaid': 5398,
         'push': 5399, 'model': 5394, 'imap': 1143, 'smtp': 1025}


@contextlib.contextmanager
def relays(config, ports=None):
    """Use the existing streaming relay for HTTP, TLS IMAP and TLS SMTP alike."""
    with contextlib.ExitStack() as stack:
        active = {name: stack.enter_context(Relay(url.rstrip('/'), (ports or PORTS)[name]))
                  for name, url in config['upstreams'].items()}
        yield {name: relay.url for name, relay in active.items()}


def settings_patch(config, owner, urls):
    mail = config['mail']
    result = {
        'test_only_google_token_url': urls['google'] + '/token',
        'test_only_plaid_url': urls['plaid'],
        'outlook_browser': {'endpoint': urls['outlook'] + '/', 'owner': owner,
                            'account': 'person@example.invalid'},
        'test_only_mail': {'imap_port': PORTS['imap'], 'imap_tls': mail.get('tls', True),
                           'smtp_port': PORTS['smtp'],
                           'smtp_security': 'implicit_tls' if mail.get('tls', True) else 'none'},
    }
    if mail.get('certificate'):
        result['test_only_mail']['trusted_certificate'] = mail['certificate']
    return result


def configure(config, urls):
    """Called while relays are alive. Keep the instance's existing AI key and key ID."""
    c = guest_setup_writes.client()
    signed = guest_jobs.sign_in(c, json.loads(guest_setup_writes.ACCOUNT.read_text()))
    settings = guest_windows.FOLDER / 'modules.json'
    data = json.loads(settings.read_text())
    data.update(settings_patch(config, signed['user']['id'], urls))
    if not data.get('ai_key'):
        data['ai_key'] = secrets.token_hex(32)
    settings.write_text(json.dumps(data))
    # The existing model-sealing helper reads this file, so it must match the worker.
    (guest_windows.HOME / '.moss-proof-ai-key').write_text(data['ai_key'] + '\n')
    # Windows service-start directly spawns service-run with this process environment.
    # This covers the explicit start below, not a later Task Scheduler logon.
    with patch.dict(os.environ, {'MOSS_TEST_ONLY_PUSH_PEER': 'push.example.com=' + urls['push']}):
        guest_windows_jobs.restart_service()


def push_context(url, key, key_id):
    """Reuse the tested RFC-vector sealer; needs an existing Node executable."""
    if not shutil.which('node'):
        raise RuntimeError('Push planting needs an existing Node executable; this runner does not install it')

    def seal(value):
        envelope = json.loads(guest_push.sealed(key, value))
        envelope['keyId'] = key_id
        return json.dumps(envelope)

    def plant(owner, tag, path):
        q, sql = fixtures._q, guest_windows.psql
        signing = seal({'privateKey': guest_push.PRIVATE})
        sql("INSERT INTO app.push_signing_key(id,public_key,private_key_ciphertext) VALUES('default',"
            f"{q(guest_push.PUBLIC)},{q(signing)}::jsonb) ON CONFLICT(id) DO UPDATE SET "
            'public_key=excluded.public_key,private_key_ciphertext=excluded.private_key_ciphertext RETURNING 1')
        sql(f'DELETE FROM app.push_subscriptions WHERE owner_user_id={q(owner)} RETURNING 1')
        sub = seal({'endpoint': 'https://push.example.com' + path,
                    'p256dh': guest_push.DEVICE, 'auth': guest_push.AUTH})
        sql('INSERT INTO app.push_subscriptions(owner_user_id,endpoint_hash,credentials_ciphertext) '
            f'VALUES({q(owner)},{q(tag)},{q(sub)}::jsonb) RETURNING 1')

    def receipts():
        import urllib.request
        with urllib.request.urlopen(url + '/receipts', timeout=10) as response:
            return json.load(response)

    return {'plant': plant, 'receipts': receipts}


def send_mail(config, subject):
    """F31's TLS peer takes inbox plants through APPEND; GreenMail takes SMTP."""
    mail = config['mail']
    raw = (f'From: sender@example.invalid\r\nTo: {mail["username"]}\r\nSubject: {subject}\r\n'
           f'Date: {formatdate(usegmt=True)}\r\n\r\n{subject}\r\n')
    if mail.get('tls', True):
        tls = ssl.create_default_context(cafile=mail['certificate'])
        tls.check_hostname = False  # Trust the one supplied fixture certificate.
        with imaplib.IMAP4_SSL('127.0.0.1', PORTS['imap'], ssl_context=tls, timeout=20) as inbox:
            inbox.login(mail['username'], mail['password'])
            status, _ = inbox.append('INBOX', None, imaplib.Time2Internaldate(time.time()), raw.encode())
            if status != 'OK':
                raise RuntimeError('The TLS mail fixture refused its inbox plant')
        return
    with smtplib.SMTP('127.0.0.1', PORTS['smtp'], timeout=20) as sender:
        sender.login(mail['username'], mail['password'])
        sender.sendmail('sender@example.invalid', mail['username'], raw)


def run_row(config, urls, row_id):
    """Run exactly one existing checker through Windows SQL/authentication seams."""
    if row_id not in ROWS:
        raise ValueError('Select one of the 15 F39 rows')
    c = guest_setup_writes.client()
    guest_jobs.sign_in(c, json.loads(guest_setup_writes.ACCOUNT.read_text()))
    c.wait('/api/modules/catalog-view', deadline=300)
    guest_windows.open_admin()
    errors = core.install_optional(c, ['connectors', 'email', 'calendar', 'finance', 'meetings', 'briefings', 'tasks'])
    if errors:
        return {'id': row_id, 'status': core.FAIL, 'reason': 'optional modules did not install', 'installErrors': errors}
    ctx = {'sql': guest_windows.psql,
           'mail': {name: config['mail'][name] for name in ('username', 'password')},
           'si': config['secrets'],
           'fx': {'modelPort': PORTS['model']}, 'negative': None}
    if row_id in push.ROWS:
        settings = json.loads((guest_windows.FOLDER / 'modules.json').read_text())
        ctx['push'] = push_context(urls['push'], settings['ai_key'], settings.get('ai_key_id') or 'v1')
    # guest_jobs imports restore an earlier row registry. Select explicit checkers,
    # so import order cannot silently select a declaration-only row instead.
    if row_id in push.ROWS:
        checker = lambda client, context: push.run_push(client, context, row_id.removeprefix('job:host:'))
    else:
        checker = standins.STANDIN_ROWS[row_id]
    with patch.object(standins, '_send_mail', lambda ctx_, subject: send_mail(config, subject)):
        status, reason = checker(c, ctx)
    return {'id': row_id, 'status': status, 'reason': reason}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--config', type=Path, required=True)
    parser.add_argument('--only', choices=sorted(ROWS), required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args(argv)
    if sys.platform != 'win32':
        parser.error('Guest execution is Windows-only; use host tests for adapter checks')
    config = json.loads(args.config.read_text())
    if set(config['upstreams']) != set(PORTS):
        parser.error('Supply all eight upstreams, including the control and model peers')
    guest_windows_jobs.bind()
    with relays(config) as urls:
        try:
            configure(config, urls)
            result = run_row(config, urls, args.only)
            args.out.write_text(json.dumps({'rows': [result]}, indent=2) + '\n')
            print(result['id'], result['status'])
            return core.EXIT[result['status']]
        finally:
            # A worker must not outlive the relays and make real calls later.
            guest_windows.sh(guest_windows.program_dir() / 'moss-launcher.exe',
                             'service-stop', guest_windows.FOLDER)


if __name__ == '__main__':
    sys.exit(main())
