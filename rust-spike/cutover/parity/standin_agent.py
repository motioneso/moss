#!/usr/bin/python3 -I
"""A stand-in coding agent for the parity VMs (part 6i). Test use only; it ships in no package.

The chat runner drives a real agent program over the Agent Client Protocol. A rehearsal VM
has no outside network and no signed-in agent, so this program takes that seat. It speaks the
same protocol, sends the person's message to the local model fixture through the OpenAI chat
protocol with the model the runner selected, and runs any tool the fixture asks for through
the tool gateway the runner handed it. The fixture's address is read from `standin.json` in
the agent's own home folder.

Run as `standin_agent.py acp`, the way the runner starts an agent.
"""
import json
import os
import subprocess
import secrets
import sys
import urllib.request


def send(obj):
    sys.stdout.write(json.dumps(obj) + '\n')
    sys.stdout.flush()


class Gateway:
    """The runner's tool gateway, a program that speaks the tool protocol on its own pipes."""

    def __init__(self, spec):
        env = {**os.environ, **{e['name']: e['value'] for e in spec.get('env', [])}}
        self.p = subprocess.Popen([spec['command'], *spec.get('args', [])], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True, env=env)
        self.next = 0
        self.call('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {},
                                 'clientInfo': {'name': 'standin', 'version': '1'}})

    def call(self, method, params):
        self.next += 1
        self.p.stdin.write(json.dumps({'jsonrpc': '2.0', 'id': self.next, 'method': method, 'params': params}) + '\n')
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError('the tool gateway closed')
            msg = json.loads(line)
            if msg.get('id') == self.next:
                if 'error' in msg:
                    raise RuntimeError(msg['error'].get('message', 'tool error'))
                return msg['result']

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(5)
        except Exception:
            self.p.kill()


def fixture(path, body):
    if os.environ.get('MOSS_AI_KEY'):
        config = json.loads(os.environ['OPENCODE_CONFIG_CONTENT'])
        cfg = {'url': config['provider']['opencode-moss']['options']['baseURL'].removesuffix('/v1'), 'key': os.environ['MOSS_AI_KEY']}
    else:
        home = os.environ.get('HOME') or os.environ['USERPROFILE']
        cfg = json.load(open(os.path.join(home, 'standin.json')))
    req = urllib.request.Request(cfg['url'].rstrip('/') + path, json.dumps(body).encode(),
                                 {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + cfg.get('key', '')})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def turn(session, text, update):
    tools = session['gateway'].call('tools/list', {})['tools'] if session['gateway'] else []
    offered = [{'type': 'function', 'function': {'name': t['name'], 'description': t.get('description', ''),
                                                 'parameters': t.get('inputSchema', {'type': 'object'})}} for t in tools]
    # After a restart the server sends the earlier conversation first, so the new message is the last
    # line that starts with the command.
    lines = [l for l in text.splitlines() if l.startswith('CALL_TOOL ')]
    messages = [{'role': 'user', 'content': lines[-1] if lines else text}]
    for step in range(3):
        # Tools are offered on the first request only. After a tool result the fixture answers in words.
        out = fixture('/v1/chat/completions', {'model': session['model'].removeprefix('opencode-moss/'), 'messages': messages,
                                              **({'tools': offered} if offered and step == 0 else {})})
        msg = out['choices'][0]['message']
        calls = msg.get('tool_calls') or []
        if not calls:
            update({'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': msg.get('content') or ''}})
            return
        messages.append(msg)
        for c in calls:
            name, args = c['function']['name'], json.loads(c['function'].get('arguments') or '{}')
            update({'sessionUpdate': 'tool_call', 'toolCallId': c['id'], 'title': name, 'status': 'in_progress',
                    '_meta': {'toolName': 'moss_' + name}})
            result = session['gateway'].call('tools/call', {'name': name, 'arguments': args})
            ok = not result.get('isError')
            body = ''.join(p.get('text', '') for p in result.get('content', []))
            update({'sessionUpdate': 'tool_call_update', 'toolCallId': c['id'], 'status': 'completed' if ok else 'failed'})
            messages.append({'role': 'tool', 'tool_call_id': c['id'], 'content': body})


def main():
    if sys.argv[1:] == ['setup-token']:
        # Rehearsal-only login adapter. It writes no credential file and prints no transcript.
        print('https://login.proof.test/oauth/authorize', flush=True)
        if not sys.stdin.readline().strip():
            raise SystemExit(1)
        print('sk-ant-oat-' + secrets.token_hex(24), flush=True)
        return
    sessions = {}
    for line in sys.stdin:
        msg = json.loads(line)
        method, mid, params = msg.get('method'), msg.get('id'), msg.get('params') or {}
        if method == 'initialize':
            send({'jsonrpc': '2.0', 'id': mid, 'result': {'protocolVersion': 1, 'agentCapabilities': {}}})
        elif method == 'session/new':
            servers = params.get('mcpServers') or []
            sid = 'standin-%d' % (len(sessions) + 1)
            sessions[sid] = {'model': 'default', 'gateway': Gateway(servers[0]) if servers else None}
            send({'jsonrpc': '2.0', 'id': mid, 'result': {'sessionId': sid,
                  'configOptions': [{'id': 'model', 'currentValue': 'default'}]}})
        elif method in ('session/set_config_option', 'session/set_model'):
            sessions[params['sessionId']]['model'] = params.get('value') or params.get('modelId')
            send({'jsonrpc': '2.0', 'id': mid, 'result': {}})
        elif method == 'session/prompt':
            sid = params['sessionId']
            text = ''.join(p.get('text', '') for p in params.get('prompt', []))
            update = lambda u: send({'jsonrpc': '2.0', 'method': 'session/update', 'params': {'sessionId': sid, 'update': u}})
            try:
                turn(sessions[sid], text, update)
                send({'jsonrpc': '2.0', 'id': mid, 'result': {'stopReason': 'end_turn'}})
            except Exception as e:
                send({'jsonrpc': '2.0', 'id': mid, 'error': {'code': -32000, 'message': str(e)[:200]}})
        elif mid is not None:
            send({'jsonrpc': '2.0', 'id': mid, 'result': {}})


if __name__ == '__main__':
    main()
