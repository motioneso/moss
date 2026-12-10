#!/usr/bin/python3 -I
"""Vendor stand-in for the Codex sign-in proof (JS-529). Test use only; it ships in no package.

One local HTTP server plays the vendor: the device sign-in, the models check and the chat
endpoint. It signs the login tokens with its own RSA key (the server's proof build trusts the
matching public key). It never logs a token, only account names.

  codex_vendor.py serve PORT KEYDIR   run the server (writes KEYDIR/jwks.json)
Admin calls (POST /admin/...) are local test controls, not product routes.
"""
import base64
import json
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse

CODE = 'WXYZ-12345'
MODELS = {'models': [{'slug': 'codex-fixture-model', 'visibility': 'list'}, {'slug': 'hidden-fixture', 'visibility': 'hide'}]}


def b64(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b'=').decode()


class State:
    def __init__(self, keydir):
        self.keydir = Path(keydir)
        self.lock = threading.Lock()
        self.active = set()        # accounts whose tokens the vendor still accepts
        self.next_account = 'account-a'
        self.mode = 'wait'         # wait | approve | deny
        self.log = []
        self.serial = 0
        self.models_up = True      # False: the models check answers 503 (vendor unreachable for the check)

    def note(self, kind, account=None, status=None):
        self.log.append({'t': round(time.time(), 1), 'kind': kind, 'account': account, 'status': status})

    def mint(self, account):
        self.serial += 1
        claims = {'iss': 'https://auth.openai.com', 'iat': int(time.time()) - 5 + self.serial,
                  'https://api.openai.com/auth': {'chatgpt_account_id': account}}
        head = {'alg': 'RS256', 'kid': 'fixture-1'}
        msg = b64(json.dumps(head).encode()) + '.' + b64(json.dumps(claims).encode())
        sig = subprocess.run(['openssl', 'dgst', '-sha256', '-sign', str(self.keydir / 'key.pem')], input=msg.encode(),
                             capture_output=True, check=True).stdout
        access = msg + '.' + b64(sig)
        with open(self.keydir / 'minted.txt', 'a') as f:
            f.write(access + '\n')
        return {'access_token': access, 'refresh_token': f'refresh-{account}-{self.serial}',
                'id_token': f'id-{account}-{self.serial}', 'account_id': account}


def account_of(token):
    try:
        part = token.split('.')[1]
        claims = json.loads(base64.urlsafe_b64decode(part + '=' * (-len(part) % 4)))
        return claims['https://api.openai.com/auth']['chatgpt_account_id']
    except Exception:
        return None


def make_handler(st):
    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def reply(self, code, body):
            raw = json.dumps(body).encode()
            self.send_response(code)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def authed(self, kind):
            token = (self.headers.get('Authorization') or '')[7:]
            acct = account_of(token)
            with st.lock:
                ok = acct in st.active and self.headers.get('ChatGPT-Account-Id') in (acct, None)
                st.note(kind, acct, 200 if ok else 401)
            return ok, acct

        def body(self):
            n = int(self.headers.get('Content-Length') or 0)
            return json.loads(self.rfile.read(n) or b'{}') if n else {}

        def do_GET(self):
            path = urlparse(self.path).path
            if path == '/backend-api/codex/models':
                with st.lock:
                    down = not st.models_up
                if down:
                    return self.reply(503, {'error': 'unavailable'})
                ok, _ = self.authed('models')
                return self.reply(200, MODELS) if ok else self.reply(401, {'error': 'unauthorized'})
            if path == '/deviceauth/poll':
                with st.lock:
                    mode, acct = st.mode, st.next_account
                    if mode == 'approve':
                        tokens = st.mint(acct)
                        st.active.add(acct)
                        st.mode = 'wait'
                        st.note('device-approved', acct, 200)
                        return self.reply(200, tokens)
                    if mode == 'deny':
                        st.mode = 'wait'
                        st.note('device-denied', None, 403)
                        return self.reply(403, {'error': 'access_denied'})
                return self.reply(202, {'status': 'pending'})
            if path == '/admin/log':
                with st.lock:
                    return self.reply(200, st.log)
            self.reply(404, {})

        def do_POST(self):
            path = urlparse(self.path).path
            if path == '/backend-api/codex/responses':
                ok, acct = self.authed('chat')
                return self.reply(200, {'text': f'codex fixture reply for {acct}'}) if ok else self.reply(401, {'error': 'unauthorized'})
            if path == '/deviceauth/start':
                with st.lock:
                    st.note('device-start')
                return self.reply(200, {'user_code': CODE})
            if path.startswith('/admin/'):
                data = self.body()
                with st.lock:
                    if path == '/admin/next':
                        st.next_account = data['account']
                    elif path == '/admin/mode':
                        st.mode = data['mode']
                    elif path == '/admin/models':
                        st.models_up = bool(data['up'])
                    elif path == '/admin/retire':
                        st.active.discard(data['account'])
                    elif path == '/admin/mint':
                        tokens = st.mint(data['account'])
                        st.active.add(data['account'])
                        return self.reply(200, tokens)
                return self.reply(200, {'ok': True})
            self.reply(404, {})
    return H


def serve(port, keydir):
    keydir = Path(keydir)
    keydir.mkdir(parents=True, exist_ok=True)
    if not (keydir / 'key.pem').exists():
        subprocess.run(['openssl', 'genrsa', '-out', str(keydir / 'key.pem'), '2048'], check=True, capture_output=True)
    mod = subprocess.run(['openssl', 'rsa', '-in', str(keydir / 'key.pem'), '-noout', '-modulus'], capture_output=True, text=True, check=True).stdout
    n = bytes.fromhex(mod.strip().split('=')[1])
    (keydir / 'jwks.json').write_text(json.dumps({'keys': [{'kty': 'RSA', 'kid': 'fixture-1', 'alg': 'RS256', 'n': b64(n), 'e': 'AQAB'}]}))
    st = State(keydir)
    ThreadingHTTPServer(('127.0.0.1', int(port)), make_handler(st)).serve_forever()


if __name__ == '__main__' and sys.argv[1:2] == ['serve']:
    serve(sys.argv[2], sys.argv[3])
