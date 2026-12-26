"""F3 contracts: real effects need controls; legacy extraction stubs stay incomplete."""
import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from contextlib import ExitStack
from unittest import mock

import parity_core as core
import job_rows_model as base
import job_rows_model_features as features

ROWS = {**base.ROWS, **features.ROWS}
EXTRACTION_ROW = 'job:commitments:commitments-extraction'
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'fixtures'))
from model_job_answers import answer


class Effects(unittest.TestCase):
    def test_missing_fixture_leaves_every_row_incomplete(self):
        for key, fn in ROWS.items():
            with self.subTest(row=key):
                self.assertEqual(fn(mock.Mock(), {})[0], core.INCOMPLETE)

    def test_enqueue_needs_no_prior_module_job_and_uses_installed_hash(self):
        sql = mock.Mock(return_value=['id'])
        with mock.patch.object(base, '_owner_id', return_value='owner'), mock.patch.object(base, 'installed_manifest_hash', return_value='sha256:installed'):
            base.enqueue({'sql': sql}, 'backtrack', 'backtrack.index', {})
        statement = sql.call_args.args[0]
        self.assertNotIn('FROM moss_queue.jobs', statement)
        self.assertIn('sha256:installed', statement)
        self.assertIn('"actorUserId": "owner"', statement)
        self.assertIn('m-1040cc78e11116d37d4a3e826a6a8f2d.backtrack.index', statement)

    def test_control_repeats_identical_read_after_removal(self):
        sql = mock.Mock(side_effect=[['1'], [], ['0']])
        result = base.effect({'sql': sql, 'negative': base.CONTROL}, {'state': 'completed'},
                             'SELECT effect', ['1'], 'DELETE effect', 'saved effect')
        self.assertEqual(result[0], core.FAIL)
        self.assertIn('effect removed;', result[1])
        self.assertEqual(sql.call_args_list, [mock.call('SELECT effect'), mock.call('DELETE effect'), mock.call('SELECT effect')])

    def test_failed_or_missing_baseline_never_counts_as_control(self):
        for run, value in [(None, ['1']), ({'state': 'failed'}, ['1']), ({'state': 'completed'}, ['0'])]:
            sql = mock.Mock(return_value=value)
            status, why = base.effect({'sql': sql, 'negative': base.CONTROL}, run, 'SELECT effect', ['1'], 'DELETE effect', 'saved effect')
            self.assertEqual(status, core.FAIL)
            self.assertNotIn('effect removed;', why)
            self.assertNotIn(mock.call('DELETE effect'), sql.call_args_list)

    def test_notes_extraction_stays_incomplete_without_touching_the_guest(self):
        for fixture in (None, {'modelPort': 1}):
            for negative in (None, base.CONTROL):
                with self.subTest(fixture=fixture, negative=negative):
                    client, sql = mock.Mock(), mock.Mock()
                    row = core.Row(EXTRACTION_ROW, 'jobs', 'Notes extraction')
                    core.run_jobs([row], client, {'fx': fixture, 'sql': sql, 'negative': negative})
                    self.assertEqual(row.status, core.INCOMPLETE)
                    self.assertIn('old Notes and Chat providers are stubs returning []', row.reason)
                    self.assertIn('no candidate', row.reason)
                    self.assertIn('no saved effect to remove', row.reason)
                    self.assertIn('packages/notes/src/commitment-provider.ts', row.reason)
                    self.assertIn('packages/chat/src/commitment-provider.ts', row.reason)
                    client.assert_not_called()
                    client.call.assert_not_called()
                    sql.assert_not_called()

    def test_fourteen_effect_rows_require_saved_effect_and_detect_removal(self):
        self.assertEqual(len(ROWS), 15)
        effect_rows = {key: fn for key, fn in ROWS.items() if key != EXTRACTION_ROW}
        self.assertEqual(len(effect_rows), 14)
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            class Client:
                def call(self, method, path, body=None):
                    if path.endswith('directories'): return 200, {'directories': [{'path': d}]}
                    if path.endswith('/definitions'): return 201, {'definition': {'id': 'definition'}}
                    if path.endswith('manual-transcripts'): return 201, {'meetingId': 'meeting'}
                    if path.endswith('/reembed/start'): return 202, {'id': 'reembed'}
                    if path.endswith('/screen/tool'):
                        data = {'meals.kitchen.get': {'members': [{'isSelf': True, 'memberId': 'self'}]},
                                'meals.log.add': {'entry': {'entryId': 'entry'}},
                                'meals.plan.create': {'planId': 'plan', 'days': [{'meals': [{'mealId': 'meal'}]}]}}.get(body['tool'], {})
                        return 200, {'data': data}
                    return 200, {}
            for row, fn in effect_rows.items():
                for mode in ('pass', 'missing', 'control'):
                    with self.subTest(row=row, mode=mode):
                        seen, removed = [], False
                        def sql(query):
                            nonlocal removed
                            if query.startswith(('SELECT count(*)', 'SELECT classifier_sort')):
                                seen.append(query)
                                return ['0'] if mode == 'missing' or removed else (['write'] if 'classifier_sort' in query else ['1'])
                            if seen: removed = True
                            return []
                        def vault(ctx):
                            p = folder / 'vault' / 'v1.md'
                            p.parent.mkdir(exist_ok=True); p.write_text('fixture')
                            return 'notes/generated/test/v1.md', p
                        with ExitStack() as stack:
                            for module in (base, features):
                                for name, value in [('setup', True), ('started', set()), ('_finished', {'state': 'completed'}), ('_owner_id', 'owner'), ('enqueue', None)]:
                                    stack.enter_context(mock.patch.object(module, name, return_value=value))
                            stack.enter_context(mock.patch.object(base, '_start_host_job'))
                            stack.enter_context(mock.patch.object(base, 'install_voice_agent'))
                            stack.enter_context(mock.patch.object(base.time, 'monotonic', side_effect=itertools.count(0, 100)))
                            stack.enter_context(mock.patch.object(base, 'plant_segment', return_value='segment'))
                            stack.enter_context(mock.patch.object(base, 'vault_note', side_effect=vault))
                            stack.enter_context(mock.patch('job_rows_standins._make_meeting', return_value='meeting'))
                            stack.enter_context(mock.patch('job_rows_standins._read_recording', return_value=(200, {})))
                            status, reason = fn(Client(), {'sql': sql, 'negative': base.CONTROL if mode == 'control' else None})
                        self.assertEqual(status, core.PASS if mode == 'pass' else core.FAIL)
                        self.assertEqual('effect removed;' in reason, mode == 'control')
                        self.assertTrue(seen)
                        if mode == 'control': self.assertEqual(seen[-2], seen[-1])


class Registration(unittest.TestCase):
    def test_import_orders_keep_all_rows_on_checklist(self):
        for order in itertools.permutations(('guest_jobs', 'job_rows_model', 'job_rows_model_features')):
            script = '\n'.join('import ' + m for m in order) + '''
import parity_core as c
import job_rows_model as b
import job_rows_model_features as f
rows = {**b.ROWS, **f.ROWS}
assert all(c.JOB_ROWS.get(k) is v for k, v in rows.items())
assert rows.keys() <= {r.id for r in c.build_checklist()}
'''
            r = subprocess.run([sys.executable, '-c', script], cwd=Path(__file__).resolve().parent,
                               env={**os.environ, 'PYTHONDONTWRITEBYTECODE': '1'}, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)


class Answers(unittest.TestCase):
    def test_fixture_cli_runs_in_isolated_python_mode(self):
        path = Path(__file__).resolve().parents[1] / 'fixtures' / 'fixtures.py'
        result = subprocess.run([sys.executable, '-I', str(path), '--help'], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_other_prompts_fall_through(self):
        self.assertIsNone(answer('ordinary chat'))

    def test_prompt_specific_answers_have_real_handler_shapes(self):
        cases = [('Estimate the nutrition in one meal', 'items'), ('Write one home-cooked recipe', 'ingredients'),
                 ('You are a commitment extraction assistant.', 'candidates'), ("You are the user's chief of staff.", 'actions')]
        for prompt, key in cases: self.assertTrue(json.loads(answer(prompt))[key])
        self.assertEqual(json.loads(answer('Write one home-cooked recipe\nMust be ready in 30 minutes'))['title'], 'Fixture quick soup')
        sort = json.loads(answer('Sort each tool of a connected service\nUNTRUSTED DATA:\n[{"id":"opaque"}]'))
        self.assertEqual(sort['tools'][0]['id'], 'opaque')
        safety = json.loads(answer("Check one recipe against each eater's food rules\nEater 1: A\nEater 2: B"))
        self.assertEqual([e['eater'] for e in safety['eaters']], [1, 2])


if __name__ == '__main__':
    unittest.main()
