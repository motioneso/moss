"""Smoke calls from inside a VM to the two fixtures. Writes a receipt file, exits 0 on success.

  smoke_guest.py --model URL --push URL --out FILE
"""
import argparse
import json
import secrets
import sys
import urllib.request


def call(method, url, body=None):
    req = urllib.request.Request(url, method=method, data=json.dumps(body).encode() if body is not None else None,
                                 headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(req, timeout=10) as r:
        return r.status, json.loads(r.read() or b'null')


def smoke_model(base, nonce):
    model = f'smoke-{nonce}'
    tools = [{'type': 'function', 'function': {'name': 'smoke_tool', 'parameters': {'type': 'object'}}}]
    _, plain = call('POST', base + '/v1/chat/completions', {'model': model, 'messages': [{'role': 'user', 'content': 'hello'}]})
    assert model in plain['choices'][0]['message']['content'], 'reply did not carry the model name'
    _, tc = call('POST', base + '/v1/chat/completions', {
        'model': model, 'tools': tools, 'messages': [{'role': 'user', 'content': 'CALL_TOOL smoke_tool {"n":1}'}]})
    assert tc['choices'][0]['message']['tool_calls'][0]['function']['name'] == 'smoke_tool', 'no tool call returned'
    _, receipts = call('GET', base + '/receipts')
    mine = [r for r in receipts if r.get('model') == model]
    assert len(mine) == 2 and mine[1]['tool_call'] == 'smoke_tool', 'fixture receipts do not show both calls'
    return {'model': model, 'receipts': [r['seq'] for r in mine]}


def smoke_push(base, nonce):
    sub = f'smoke-{nonce}'
    status, _ = call('POST', f'{base}/push/{sub}', {'title': 'smoke'})
    assert status == 201, f'push peer answered {status}'
    _, receipts = call('GET', base + '/receipts')
    mine = [r for r in receipts if r.get('path') == f'/push/{sub}']
    assert len(mine) == 1, 'push peer has no receipt for the call'
    return {'subscription': sub, 'receipts': [r['seq'] for r in mine]}


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('--model', required=True)
    ap.add_argument('--push', required=True)
    ap.add_argument('--out', required=True)
    a = ap.parse_args()
    nonce = secrets.token_hex(4)
    result = {'model': None, 'push': None, 'errors': []}
    for key, fn, url in (('model', smoke_model, a.model), ('push', smoke_push, a.push)):
        try:
            result[key] = fn(url, nonce)
        except Exception as e:  # any failure is a failed smoke call
            result['errors'].append(f'{key}: {type(e).__name__}: {e}')
    with open(a.out, 'w') as f:
        json.dump(result, f)
    print(json.dumps(result))
    sys.exit(1 if result['errors'] else 0)
