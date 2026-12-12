"""Fixture rows must repeat on the same disposable owner without colliding."""
import json
import re
import urllib.request
import unittest
from unittest import mock

import job_rows_fixtures as rows
import parity_core as core
import proof_fixtures


class FactRepeats(unittest.TestCase):
    def setUp(self):
        self.model = proof_fixtures.Model()
        self.addCleanup(setattr, self.model, 'up', False)
        self.filed, self.turns = {}, {}
        self.current = None
        self.drop_result = False

    def plant(self, ctx, turns):
        self.current = str(len(self.turns))
        self.turns[self.current] = turns
        return self.current, ['user', 'assistant']

    def enqueue(self, ctx, kind, params):
        # Exercise the actual model fixture, then the owner's candidate uniqueness
        # contract: an already promoted signature keeps its original source episode.
        turn = self.turns[params['threadId']]
        prompt = ('Extract durable memory candidates from one chat turn.\n\nUSER:\n'
                  + turn[0][1] + '\n\nASSISTANT:\n' + turn[1][1])
        req = urllib.request.Request(f'http://127.0.0.1:{self.model.port}/v1/chat/completions',
            data=json.dumps({'model': 'proof-model', 'messages': [{'role': 'user', 'content': prompt}]}).encode(),
            headers={'Content-Type': 'application/json'})
        with urllib.request.urlopen(req, timeout=10) as response:
            candidates = json.loads(json.load(response)['choices'][0]['message']['content'])
        for candidate in candidates:
            fact = candidate['fact']
            signature = tuple(' '.join(v.lower().split()) for v in
                              (candidate['kind'], candidate['action'], fact['subject'], fact['predicate'], fact['objectText']))
            if not self.drop_result:
                self.filed.setdefault(signature, (params['threadId'], fact['predicate'] + '/' + fact['objectText'] + '/active'))

    def sql(self, query, role=None, actor=None):
        if query.startswith('SELECT f.predicate'):
            self.assertIn("e.source_ref = '" + self.current + "'", query)
            return [value for thread, value in self.filed.values() if thread == self.current and (not role or actor == 'owner')]
        return ['1']

    def run_row(self, negative=None):
        with mock.patch.object(rows, '_plant_model_route'), \
                mock.patch.object(rows, '_owner_id', return_value='owner'), \
                mock.patch.object(rows, '_plant_chat', side_effect=self.plant), \
                mock.patch.object(rows, '_start_host_job', side_effect=self.enqueue), \
                mock.patch.object(rows, 'job_runs', return_value=[]), \
                mock.patch.object(rows, '_finished', return_value={'state': 'completed'}):
            return rows.job_chat_extract_facts(mock.Mock(), {'sql': self.sql, 'fx': {'modelPort': self.model.port}, 'negative': negative})

    def test_two_source_linked_runs_survive_owner_candidate_deduplication(self):
        for _ in range(2):
            status, reason = self.run_row()
            self.assertEqual(status, core.PASS, reason)
        self.assertEqual(len(self.filed), 2)

    def test_unguarded_control_and_recovery_repeat_on_the_same_owner(self):
        self.assertEqual(self.run_row()[0], core.PASS)
        status, reason = self.run_row('facts-unguarded')
        self.assertEqual(status, core.FAIL)
        self.assertIn('prefers/', reason)
        self.assertNotIn('account holds []', reason, 'the control must expose a saved fact')
        self.assertEqual(self.run_row()[0], core.PASS)

    def test_a_prior_fact_cannot_hide_a_missing_new_result(self):
        self.assertEqual(self.run_row()[0], core.PASS)
        self.drop_result = True
        status, reason = self.run_row()
        self.assertEqual(status, core.FAIL)
        self.assertIn('account holds []', reason)


class ClassifierRepeats(unittest.TestCase):
    def test_two_runs_respect_the_connection_owner_name_constraint(self):
        names = set()

        def sql(query, role=None, actor=None):
            if query.startswith('INSERT INTO app.integration_connections'):
                name = re.search(r"VALUES\('[^']*','[^']*','([^']*)'", query).group(1)
                if name in names:
                    raise ValueError('duplicate owner and connection name')
                names.add(name)
                return ['1']
            return ['Turn one light on.'] if actor == 'owner' else []

        client = mock.Mock()
        client.call.return_value = (200, {})
        with mock.patch.object(rows, '_plant_model_route'), \
                mock.patch.object(rows, '_owner_id', return_value='owner'), \
                mock.patch.object(rows, 'job_runs', return_value=[]), \
                mock.patch.object(rows, '_finished', return_value={'state': 'completed'}):
            for _ in range(2):
                status, reason = rows.job_integrations_classifier_prepare(client, {'sql': sql, 'fx': {'modelPort': 42}})
                self.assertEqual(status, core.PASS, reason)
        self.assertEqual(len(names), 2)


class BookkeepingControl(unittest.TestCase):
    def test_live_lease_control_wakes_watchdog_but_cannot_recover_the_read(self):
        statements = []

        def sql(query):
            statements.append(query)
            if query.startswith('SELECT clock_timestamp'):
                return ['now']
            if query.startswith('SELECT body'):
                return []
            if query.startswith('SELECT attempt_state'):
                return ['running,1']
            return ['1']

        with mock.patch.object(rows, '_plant_model_route'), \
                mock.patch.object(rows, '_owner_id', return_value='owner'), \
                mock.patch.object(rows, '_plant_read', return_value=('reminder', '00000000-0000-4000-8000-000000000001', 'task')), \
                mock.patch.object(rows, 'job_runs', return_value=[]), \
                mock.patch.object(rows, '_read_job') as wake, \
                mock.patch.object(rows, '_finished', return_value={'state': 'completed'}), \
                mock.patch.object(rows, '_posted', return_value=0), \
                mock.patch.object(rows.time, 'sleep'):
            status, reason = rows.job_chat_scheduled_read_bookkeeping(mock.Mock(),
                {'sql': sql, 'fx': {'modelPort': 42}, 'negative': 'live-read-lease'})
        self.assertEqual(wake.call_count, 2, 'the same watchdog wakes must still run')
        self.assertEqual(status, core.FAIL)
        self.assertIn('0 messages', reason)
        self.assertTrue(any("attempt_lease_until = now() + interval '1 hour'" in q for q in statements))


if __name__ == '__main__':
    unittest.main()
