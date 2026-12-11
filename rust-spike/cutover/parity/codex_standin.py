#!/usr/bin/python3 -I
"""Stand-in `codex` program for the Codex sign-in proof (JS-529). Test use only; it ships in no package.

  codex --version
  codex login --device-auth   the device sign-in: prints a link and a code, polls the vendor stand-in,
                              then writes auth.json into CODEX_HOME (and echoes a token line, so the
                              proof can show the server never relays program output)
  codex app-server ...        a one-turn-at-a-time app server; each turn calls the vendor stand-in
                              with the access token currently in CODEX_HOME/auth.json

VENDOR is replaced with the stand-in's address when the guest installs this file.
"""
import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

VENDOR = '@VENDOR@'


def call(method, path, body=None, token=None):
    req = urllib.request.Request(VENDOR + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                 headers={'Content-Type': 'application/json'})
    if token:
        req.add_header('Authorization', 'Bearer ' + token)
    try:
        with urllib.request.urlopen(req, timeout=15) as r:
            return r.status, json.loads(r.read() or b'{}')
    except urllib.error.HTTPError as e:
        return e.code, {}


def login():
    home = Path(os.environ['CODEX_HOME'])
    s, start = call('POST', '/deviceauth/start', {})
    print('Welcome to Codex [v0.157.1]\nFollow these steps to sign in with ChatGPT using device code authorization:\n')
    print('1. Open this link in your browser and sign in to your account\n   \x1b[94mhttps://auth.openai.com/codex/device\x1b[0m\n')
    print('2. Enter this one-time code (expires in 15 minutes)\n   \x1b[94m' + start['user_code'] + '\x1b[0m\n', flush=True)
    end = time.monotonic() + 600
    while time.monotonic() < end:
        s, tokens = call('GET', '/deviceauth/poll')
        if s == 200:
            print('debug access_token=' + tokens['access_token'], flush=True)
            home.mkdir(parents=True, exist_ok=True)
            tmp = home / 'auth.json.tmp'
            tmp.write_text(json.dumps({'tokens': tokens}))
            tmp.chmod(0o600)
            tmp.rename(home / 'auth.json')
            print('Successfully logged in', flush=True)
            return 0
        if s == 403:
            print('Login failed: access denied', flush=True)
            return 1
        time.sleep(1)
    return 1


def send(obj):
    sys.stdout.write(json.dumps(obj) + '\n')
    sys.stdout.flush()


def app_server():
    home = Path(os.environ.get('CODEX_HOME', ''))
    for line in sys.stdin:
        msg = json.loads(line)
        method, mid = msg.get('method'), msg.get('id')
        if method == 'initialize':
            send({'id': mid, 'result': {'userAgent': 'codex-standin'}})
        elif method == 'thread/start':
            send({'id': mid, 'result': {'model': 'codex-fixture-model', 'thread': {'id': 'thread-1'}}})
        elif method == 'turn/start':
            send({'id': mid, 'result': {'turn': {'id': 'turn-1'}}})
            try:
                token = json.loads((home / 'auth.json').read_text())['tokens']['access_token']
            except Exception:
                token = None
            s, out = call('POST', '/backend-api/codex/responses', {'input': 'turn'}, token) if token else (401, {})
            if s == 200:
                send({'method': 'item/agentMessage/delta', 'params': {'delta': out['text']}})
                send({'method': 'turn/completed', 'params': {'turn': {'status': 'completed'}}})
            else:
                send({'method': 'turn/completed', 'params': {'turn': {'status': 'failed', 'error': {'message': '401 unauthorized: sign in to Codex again'}}}})


if __name__ == '__main__':
    args = sys.argv[1:]
    if args[:1] == ['--version']:
        print('codex-cli 0.157.1')
    elif args[:2] == ['login', '--device-auth']:
        sys.exit(login())
    elif args[:1] == ['app-server']:
        app_server()
    else:
        sys.exit(2)
