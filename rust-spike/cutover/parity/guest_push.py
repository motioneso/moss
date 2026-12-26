"""Push rows on an already prepared disposable debug Linux guest. Requires node.

The key material below is copied from host-jobs/tests/push.rs: public RFC test
vectors, not credentials. Node's built-in crypto avoids adding a dependency.
"""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import urllib.request

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core
import job_rows_push
from guest_jobs import open_admin, psql, sign_in
from guest_setup_writes import ACCOUNT, FOLDER, client
from guest_standins import restart
from job_rows_fixtures import _q

PEER = 'http://127.0.0.1:5399'
PUBLIC = 'BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8'
PRIVATE = 'yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw'
DEVICE = 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4'
AUTH = 'BTBZMqHH6r4Tts7J_aSIgg'
SEAL = """const crypto = require('node:crypto');
let input = '';
process.stdin.on('data', b => input += b);
process.stdin.on('end', () => {
  const {key, value} = JSON.parse(input);
  const iv = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv('aes-256-gcm', crypto.createHash('sha256').update(key).digest(), iv);
  const body = Buffer.concat([cipher.update(JSON.stringify(value)), cipher.final()]);
  process.stdout.write(JSON.stringify({version:1, algorithm:'aes-256-gcm', keyId:'v1',
    iv:iv.toString('base64'), tag:cipher.getAuthTag().toString('base64'), ciphertext:body.toString('base64')}));
});"""


def sealed(key, value):
    return subprocess.run(['node', '-e', SEAL], input=json.dumps({'key': key, 'value': value}),
                          text=True, capture_output=True, check=True).stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', required=True)
    ap.add_argument('--negative', choices=['no-subscription'])
    args = ap.parse_args()
    settings = json.loads((FOLDER / 'modules.json').read_text())
    key = settings.get('ai_key')
    patch = {}
    if not key:
        key = secrets.token_hex(24)
        patch['ai_key'] = key
    env = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{os.getuid()}/bus')
    subprocess.run(['systemctl', '--user', 'set-environment',
                    f'MOSS_TEST_ONLY_PUSH_PEER=push.example.com={PEER}'], env=env, check=True)
    try:
        restart(patch)
        c = client()
        sign_in(c, json.loads(ACCOUNT.read_text()))
        open_admin()

        def plant(owner, tag, path):
            signing = sealed(key, {'privateKey': PRIVATE})
            psql('INSERT INTO app.push_signing_key(id,public_key,private_key_ciphertext) '
                 f"VALUES('default',{_q(PUBLIC)},{_q(signing)}::jsonb) ON CONFLICT(id) DO UPDATE SET "
                 'public_key=excluded.public_key,private_key_ciphertext=excluded.private_key_ciphertext RETURNING 1')
            # Previous rows' devices must not receive this row's notification.
            psql(f'DELETE FROM app.push_subscriptions WHERE owner_user_id={_q(owner)} RETURNING 1')
            if args.negative != 'no-subscription':
                sub = sealed(key, {'endpoint': 'https://push.example.com' + path, 'p256dh': DEVICE, 'auth': AUTH})
                psql('INSERT INTO app.push_subscriptions(owner_user_id,endpoint_hash,credentials_ciphertext) '
                     f'VALUES({_q(owner)},{_q(tag)},{_q(sub)}::jsonb) RETURNING 1')

        def receipts():
            with urllib.request.urlopen(PEER + '/receipts', timeout=10) as response:
                return json.load(response)

        rows = [r for r in core.build_checklist() if r.id in job_rows_push.ROWS]
        assert len(rows) == 4, 'the checklist must contain all four push rows'
        core.run_jobs(rows, c, {'sql': psql, 'push': {'plant': plant, 'receipts': receipts}})
        out = {'rows': [r.as_json() for r in rows]}
        Path(args.out).write_text(json.dumps(out, indent=1))
        for row in out['rows']:
            print(row['id'], row['status'], row['reason'])
        return 1 if any(r.status == core.FAIL for r in rows) else 0
    finally:
        subprocess.run(['systemctl', '--user', 'unset-environment', 'MOSS_TEST_ONLY_PUSH_PEER'], env=env, check=True)
        # Stop using the peer before the host closes its tunnel.
        restart({})


if __name__ == '__main__':
    sys.exit(main())
