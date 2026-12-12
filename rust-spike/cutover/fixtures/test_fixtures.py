"""Loopback tests for the fixtures and the smoke calls. No VM. Includes negative controls."""
import json
import sys
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fixtures  # noqa: E402
import smoke_guest as smoke  # noqa: E402


def run(kind):
    srv, state = fixtures.serve(kind, '127.0.0.1', 0, '')
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, state, f'http://127.0.0.1:{srv.server_address[1]}'


class Fixtures(unittest.TestCase):
    def test_smoke_passes_against_both_and_records_receipts(self):
        m, ms, murl = run('model')
        p, ps, purl = run('push')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        self.addCleanup(lambda s=p: (s.shutdown(), s.server_close()))
        self.assertEqual(len(smoke.smoke_model(murl, 'aa')['receipts']), 2)
        self.assertEqual(len(smoke.smoke_push(purl, 'aa')['receipts']), 1)
        self.assertEqual([r['tool_call'] for r in ms.items], [None, 'smoke_tool'])
        self.assertTrue(all('messages' not in r and 'content' not in r for r in ms.items))

    def test_negative_control_stopped_fixture_fails_the_smoke_call(self):
        m, _, murl = run('model')
        m.shutdown()
        m.server_close()
        with self.assertRaises(OSError):
            smoke.smoke_model(murl, 'bb')

    def test_tool_call_only_when_the_tool_is_offered(self):
        m, ms, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        _, r = smoke.call('POST', murl + '/v1/chat/completions',
                          {'model': 'x', 'messages': [{'role': 'user', 'content': 'CALL_TOOL smoke_tool {}'}]})
        self.assertNotIn('tool_calls', r['choices'][0]['message'])

    def test_embeddings_are_768_numbers_and_repeat_for_equal_text(self):
        m, ms, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        got = [smoke.call('POST', murl + '/v1/embeddings', {'model': 'x', 'input': t})[1]['data'][0]['embedding']
               for t in ('same', 'same', 'other')]
        self.assertEqual(len(got[0]), 768)
        self.assertEqual(got[0], got[1])
        self.assertNotEqual(got[0], got[2])
        self.assertTrue(all(0 <= n < 1 for n in got[0]))
        self.assertTrue(all('input' not in r for r in ms.items))

    def test_negative_control_embeddings_refuse_a_non_text_input(self):
        m, _, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        with self.assertRaises(urllib.error.HTTPError):
            smoke.call('POST', murl + '/v1/embeddings', {'model': 'x', 'input': 5})

    def test_summary_prompt_gets_json_and_other_prompts_do_not(self):
        m, _, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        ask = lambda t: smoke.call('POST', murl + '/v1/chat/completions',
                                   {'model': 'x', 'messages': [{'role': 'user', 'content': t}]})[1]['choices'][0]['message']['content']
        self.assertEqual(json.loads(ask('Write one cumulative summary of this conversation...')), {'summary': 'fixture summary'})
        self.assertTrue(ask('hello').startswith('fixture reply'))

    def test_extract_prompt_gets_one_fact_candidate(self):
        m, _, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        ask = lambda t: smoke.call('POST', murl + '/v1/chat/completions',
                                   {'model': 'x', 'messages': [{'role': 'user', 'content': t}]})[1]['choices'][0]['message']['content']
        got = json.loads(ask('Extract durable memory candidates from one chat turn.\n\nUSER:\nhi'))
        self.assertEqual(len(got), 1)
        self.assertEqual(got[0]['fact']['predicate'], 'prefers')

    def test_extract_marker_comes_from_this_turn_and_leaves_legacy_answer_unchanged(self):
        m, _, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        def ask(user, active='(none)'):
            prompt = ('Extract durable memory candidates from one chat turn.\nACTIVE MEMORY:\n'
                      + active + '\n\nUSER:\n' + user + '\n\nASSISTANT:\nNoted.')
            out = smoke.call('POST', murl + '/v1/chat/completions',
                {'model': 'x', 'messages': [{'role': 'user', 'content': prompt}]})[1]
            return json.loads(out['choices'][0]['message']['content'])[0]
        first = 'oat milk in coffee for proof 00000000-0000-4000-8000-000000000001'
        second = 'oat milk in coffee for proof 00000000-0000-4000-8000-000000000002'
        self.assertEqual(ask('Please remember that I prefer ' + first + '.')['fact']['objectText'], first)
        got = ask('Please remember that I prefer ' + second + '.', first)
        self.assertEqual(got['fact']['objectText'], second)
        self.assertEqual(got['sourceExcerpt'], 'I prefer ' + second)
        self.assertEqual(ask('Please remember that I prefer oat milk in my coffee.', second), fixtures.FACT_CANDIDATE)

    def test_tool_notes_prompt_gets_description_and_template(self):
        m, _, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        ask = lambda t: smoke.call('POST', murl + '/v1/chat/completions',
                                   {'model': 'x', 'messages': [{'role': 'user', 'content': t}]})[1]['choices'][0]['message']['content']
        got = json.loads(ask('Write setup notes for one tool of a connected service, for a chat classifier.'))
        self.assertEqual(sorted(got), ['description', 'replyTemplate'])

    def test_heartbeat_prompt_picks_every_listed_item(self):
        m, _, murl = run('model')
        self.addCleanup(lambda s=m: (s.shutdown(), s.server_close()))
        prompt = 'Pick which of these items the owner should hear about now, and write one short note for each.\nItems: [{"findingId":"a1","title":"x"},{"findingId":"b2","title":"y"}]'
        out = smoke.call('POST', murl + '/v1/chat/completions', {'model': 'x', 'messages': [{'role': 'user', 'content': prompt}]})[1]['choices'][0]['message']['content']
        self.assertTrue(out.startswith('```json'))
        got = json.loads(out.strip('`').removeprefix('json').strip())
        self.assertEqual([i['findingId'] for i in got['selected']], ['a1', 'b2'])
        self.assertFalse(any(c.isdigit() for i in got['selected'] for c in i['note']))

    def test_negative_control_push_peer_rejects_other_paths(self):
        p, _, purl = run('push')
        self.addCleanup(lambda s=p: (s.shutdown(), s.server_close()))
        with self.assertRaises(urllib.error.HTTPError):
            smoke.call('POST', purl + '/elsewhere', {})


if __name__ == '__main__':
    unittest.main()
