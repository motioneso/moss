"""Fixture rows must repeat on the same disposable owner without colliding."""
import re
import unittest
from unittest import mock

import job_rows_fixtures as rows
import parity_core as core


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
