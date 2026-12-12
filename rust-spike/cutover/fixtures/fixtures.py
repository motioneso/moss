"""Phase 8 test fixtures: a local model server and a push test peer.

Both are plain HTTP servers that record a receipt for every call. They hold no real
credentials and reach nothing outside. Run one per process:

  fixtures.py model --bind ADDR --port N --receipts FILE
  fixtures.py push  --bind ADDR --port N --receipts FILE

Model fixture (OpenAI-compatible):
  GET  /v1/models
  POST /v1/chat/completions   answers with the model name and a fixed reply. A user message
                              of the form CALL_TOOL <name> <json args> returns that tool call
                              when the request offers a tool with that name.
  POST /v1/embeddings         answers one 768-number vector derived from a hash of the input, so
                              equal text gets an equal vector. The input text is not stored.
                              A chat request that asks for a conversation summary is answered
                              with {"summary": "fixture summary"} so the summary job can store it.
Push peer:
  POST /push/<subscription>   web-push style endpoint, answers 201
Both:
  GET  /health
  GET  /receipts              all receipts as a JSON list

A receipt holds a run id (one per process start), a sequence number, the kind, the path, the model and tool names for the model
fixture, and a SHA-256 of the body. Message text is never stored.
"""
import argparse
import hashlib
import struct
import json
import re
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from model_job_answers import answer as model_job_answer
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REPLY = 'fixture reply'
# What the model answers when asked to extract memory candidates from a chat turn. One volunteered
# preference, which the extract-facts job promotes to a fact.
FACT_CANDIDATE = {'kind': 'fact', 'action': 'create', 'fact': {'subject': 'self', 'predicate': 'prefers', 'objectText': 'oat milk in coffee'},
                  'provenance': 'volunteered', 'confidence': 0.95, 'importance': 0.6,
                  'sourceExcerpt': 'I prefer oat milk in my coffee', 'rationale': 'The user said so directly.'}


def fact_candidates(prompt):
    """Keep each parity plant distinct under the product's owner-wide dedupe.

    Read only this turn's USER statement, never a prior fact in ACTIVE MEMORY.
    Unmarked prompts retain the original fixture answer.
    """
    marker = re.search(r'(?:^|\n)USER:\nPlease remember that I prefer oat milk in coffee for proof ([0-9a-f-]{36})\.(?:\n|$)', prompt)
    if not marker:
        return [FACT_CANDIDATE]
    preference = 'oat milk in coffee for proof ' + marker.group(1)
    return [{**FACT_CANDIDATE, 'fact': {**FACT_CANDIDATE['fact'], 'objectText': preference},
             'sourceExcerpt': 'I prefer ' + preference}]


# What the model answers when asked to write setup notes for one connected tool.
TOOL_NOTES = {'description': 'Turn one light on.', 'replyTemplate': 'Turned the light on.'}


def heartbeat_answer(prompt):
    """Picks every item the check-in prompt lists, with a short note that holds no digits (the validator rejects them)."""
    line = [x for x in prompt.splitlines() if x.startswith('Items: ')][-1][len('Items: '):]
    ids = [i['findingId'] for i in json.loads(line)]
    reply = {'selected': [{'findingId': i, 'note': 'Coming up soon.'} for i in ids], 'intro': 'Quick heads up.'}
    return '```json\n' + json.dumps(reply) + '\n```'


def scheduled_read_answer(prompt):
    """Answers the task-report prompt with the task it names, its status, and a one-line summary."""
    src = json.loads([x for x in prompt.splitlines() if x.startswith('Source: ')][-1][len('Source: '):])
    return json.dumps({'taskId': src['id'], 'status': src['status'], 'summary': f"{src['title']} is {src['status']}."})


# A transcript holding this word is answered with a summary that has no recording reading.
NO_READING_WORD = 'NOREADING'


def meeting_summary_answer(prompt):
    """Answers the meeting summary prompt with a valid summary that cites the first transcript segment. A recording
    prompt also gets the reading the old app produced, with a doubtful side (confidence below the review limit)."""
    data = json.loads(prompt.rsplit('externalData (escaped JSON):\n', 1)[1])
    seg = data['segments'][0]
    cite = {'kind': 'transcript', 'meetingId': data['meetingId'], 'segmentId': seg['segmentId'],
            'segmentRevision': seg['revision'], 'startCharacter': 0, 'endCharacter': min(4, len(seg['text']))}
    answer = {'overview': 'Fixture overview.', 'decisions': [{'text': 'Fixture decision.', 'evidence': [cite]}],
              'openQuestions': [], 'actions': [], 'warnings': []}
    ids = [] if 'Permitted type IDs: ' not in prompt else json.loads(prompt.split('Permitted type IDs: ', 1)[1].splitlines()[0])
    if ids and NO_READING_WORD not in seg['text']:
        answer['recording'] = {'title': 'Fixture recording', 'typeId': 'brain-dump' if 'brain-dump' in ids else ids[0],
                               'side': 'work', 'confidence': 0.5, 'reason': 'The fixture is unsure of the side.', 'ideaGroups': ([{'title': 'Garden', 'ideas': ['F3 garden idea']}] if 'F3_IDEAS' in seg['text'] else [])}
    return json.dumps(answer)


class State:
    def __init__(self, kind, path):
        self.kind = kind
        self.path = path
        self.lock = threading.Lock()
        self.items = []
        self.run = int(time.time() * 1000)

    def record(self, **fields):
        with self.lock:
            rec = {'run': self.run, 'seq': len(self.items) + 1, 'kind': self.kind, 'at': round(time.time(), 3), **fields}
            self.items.append(rec)
            if self.path:
                with open(self.path, 'a') as f:
                    f.write(json.dumps(rec) + '\n')
            return rec


def tool_call(body):
    """Return (name, args) when the last user message asks for an offered tool."""
    offered = {t.get('function', {}).get('name') for t in body.get('tools') or []}
    users = [m for m in body.get('messages', []) if m.get('role') == 'user']
    if not users:
        return None
    text = users[-1].get('content')
    if isinstance(text, list):
        text = ''.join(p.get('text', '') for p in text if isinstance(p, dict))
    parts = (text or '').strip().split(' ', 2)
    if len(parts) >= 2 and parts[0] == 'CALL_TOOL' and parts[1] in offered:
        return parts[1], parts[2] if len(parts) > 2 else '{}'
    return None


def vector(text):
    """768 finite numbers in [0, 1), the same for the same text."""
    out, block = [], 0
    while len(out) < 768:
        digest = hashlib.sha256(f'{block}:{text}'.encode()).digest()
        out.extend(n / 2**32 for (n,) in struct.iter_unpack('>I', digest))
        block += 1
    return out[:768]


def prompt_text(body):
    users = [m for m in body.get('messages', []) if m.get('role') == 'user']
    text = users[-1].get('content') if users else ''
    if isinstance(text, list):
        text = ''.join(p.get('text', '') for p in text if isinstance(p, dict))
    return text or ''


def make_handler(state):
    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def send(self, code, obj):
            data = json.dumps(obj).encode()
            self.send_response(code)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            if self.path == '/health':
                return self.send(200, {'ok': True, 'kind': state.kind})
            if self.path == '/receipts':
                with state.lock:
                    return self.send(200, list(state.items))
            if state.kind == 'model' and self.path == '/v1/models':
                return self.send(200, {'object': 'list', 'data': [{'id': 'fixture-model', 'object': 'model'}]})
            self.send(404, {'error': 'not found'})

        def do_POST(self):
            raw = self.rfile.read(int(self.headers.get('Content-Length') or 0))
            digest = hashlib.sha256(raw).hexdigest()
            if state.kind == 'push' and self.path.startswith('/push/'):
                state.record(path=self.path, body_sha256=digest)
                return self.send(201, {'accepted': True})
            if state.kind == 'model' and self.path == '/v1/embeddings':
                try:
                    body = json.loads(raw or b'{}')
                except ValueError:
                    return self.send(400, {'error': 'bad json'})
                text = body.get('input')
                if not isinstance(text, str):
                    return self.send(400, {'error': 'input must be text'})
                state.record(path=self.path, model=body.get('model'), tools=[], tool_call=None, body_sha256=digest)
                return self.send(200, {'object': 'list', 'model': body.get('model'),
                                       'data': [{'object': 'embedding', 'index': 0, 'embedding': vector(text)}],
                                       'usage': {'prompt_tokens': 1, 'total_tokens': 1}})
            if state.kind == 'model' and self.path == '/v1/chat/completions':
                try:
                    body = json.loads(raw or b'{}')
                except ValueError:
                    return self.send(400, {'error': 'bad json'})
                call = tool_call(body)
                tools = sorted(t.get('function', {}).get('name', '') for t in body.get('tools') or [])
                state.record(path=self.path, model=body.get('model'), tools=tools,
                             tool_call=call[0] if call else None, body_sha256=digest)
                if call:
                    msg = {'role': 'assistant', 'content': None, 'tool_calls': [
                        {'id': 'call_fixture', 'type': 'function', 'function': {'name': call[0], 'arguments': call[1]}}]}
                    finish = 'tool_calls'
                elif 'Write one cumulative summary' in prompt_text(body):
                    msg, finish = {'role': 'assistant', 'content': json.dumps({'summary': 'fixture summary'})}, 'stop'
                elif 'Extract durable memory candidates from one chat turn.' in prompt_text(body):
                    msg, finish = {'role': 'assistant', 'content': json.dumps(fact_candidates(prompt_text(body)))}, 'stop'
                elif 'Report the observed status of this one task' in prompt_text(body):
                    msg, finish = {'role': 'assistant', 'content': scheduled_read_answer(prompt_text(body))}, 'stop'
                elif 'Pick which of these items the owner should hear about now' in prompt_text(body):
                    msg, finish = {'role': 'assistant', 'content': heartbeat_answer(prompt_text(body))}, 'stop'
                elif 'Reply with one JSON object and nothing else. Its keys are exactly overview' in prompt_text(body):
                    msg, finish = {'role': 'assistant', 'content': meeting_summary_answer(prompt_text(body))}, 'stop'
                elif 'Write setup notes for one tool of a connected service' in prompt_text(body):
                    msg, finish = {'role': 'assistant', 'content': json.dumps(TOOL_NOTES)}, 'stop'
                elif model_job_answer(prompt_text(body)) is not None:
                    msg, finish = {'role': 'assistant', 'content': model_job_answer(prompt_text(body))}, 'stop'
                else:
                    msg, finish = {'role': 'assistant', 'content': f'{REPLY} from {body.get("model")}'}, 'stop'
                return self.send(200, {'id': 'chatcmpl-fixture', 'object': 'chat.completion',
                                       'model': body.get('model'), 'choices': [{'index': 0, 'message': msg, 'finish_reason': finish}],
                                       'usage': {'prompt_tokens': 1, 'completion_tokens': 1, 'total_tokens': 2}})
            self.send(404, {'error': 'not found'})
    return H


def serve(kind, bind, port, receipts):
    state = State(kind, receipts)
    srv = ThreadingHTTPServer((bind, port), make_handler(state))
    return srv, state


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('kind', choices=['model', 'push'])
    ap.add_argument('--bind', required=True)
    ap.add_argument('--port', type=int, required=True)
    ap.add_argument('--receipts', default='')
    a = ap.parse_args()
    srv, _ = serve(a.kind, a.bind, a.port, a.receipts)
    srv.serve_forever()
