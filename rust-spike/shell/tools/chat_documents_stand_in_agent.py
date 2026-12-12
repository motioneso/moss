#!/usr/bin/env python3
"""Synthetic chat agent: inspect replay and read documents through the real MCP gateway."""
import json
import os
import re
import signal
import subprocess
import sys


def deadline(_signal, _frame):
    raise TimeoutError("document gateway deadline")


signal.signal(signal.SIGALRM, deadline)


def read_documents(prompt):
    signal.alarm(20)
    config = json.loads(sys.argv[sys.argv.index('--mcp-config') + 1])['mcpServers']['moss']
    gateway = subprocess.Popen(
        [config['command'], *config['args']],
        env={**os.environ, **config['env']}, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
    )
    sequence = 0

    def call(method, params):
        nonlocal sequence
        sequence += 1
        gateway.stdin.write(json.dumps({'jsonrpc': '2.0', 'id': sequence,
                                       'method': method, 'params': params}) + '\n')
        gateway.stdin.flush()
        for line in gateway.stdout:
            message = json.loads(line)
            if message.get('id') == sequence:
                return message['result']
        raise RuntimeError('gateway closed before reply')

    try:
        call('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {},
                            'clientInfo': {'name': 'document-proof', 'version': '1'}})
        reads = []
        for attachment in dict.fromkeys(re.findall(r'attachmentId=([0-9a-f-]{36})', prompt)):
            result = call('tools/call', {'name': 'chat_readAttachment',
                                       'arguments': {'attachmentId': attachment}})
            reads.append(result)
        return json.dumps(reads)
    finally:
        signal.alarm(0)
        gateway.stdin.close()
        try:
            gateway.wait(timeout=5)
        except subprocess.TimeoutExpired:
            gateway.kill()
            gateway.wait()


for line in sys.stdin:
    message = json.loads(line)
    if message.get('type') == 'control_request':
        print(json.dumps({'type': 'control_response', 'response': {
            'subtype': 'success', 'request_id': message['request_id'], 'response': {}}}), flush=True)
    elif message.get('type') == 'user':
        prompt = json.dumps(message.get('message'))
        replay = '<conversation>' in prompt and 'attachmentId=' in prompt
        reads = read_documents(prompt)
        pdf = 'F42 PDF text fixture' in reads
        word = 'Lane B DOCX resume fixture' in reads
        reply = (f'Document replay: {"yes" if replay else "no"}. '
                 f'PDF read: {"yes" if pdf else "no"}. Word read: {"yes" if word else "no"}.')
        print(json.dumps({'type': 'assistant', 'message': {'content': [
            {'type': 'text', 'text': reply}]}}), flush=True)
        print(json.dumps({'type': 'result', 'is_error': False, 'result': reply}), flush=True)
