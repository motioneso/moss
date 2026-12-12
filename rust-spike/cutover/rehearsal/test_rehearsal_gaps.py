"""Host checks for the moved-instance adapter and its failing controls."""
import unittest
from unittest.mock import patch

import guest_rehearsal_gaps as gaps


class Client:
    def __init__(self):
        self.saved = {}
        self.tasks = {}

    def call(self, method, path, body=None, **kwargs):
        if path == '/api/m/tasks/tasks' and method == 'POST':
            tid = str(len(self.tasks))
            self.tasks[tid] = {'id': tid, 'status': 'todo'}
            return 201, self.tasks[tid]
        if path.endswith('/deferred-status'):
            self.tasks[path.split('/')[-2]]['status'] = body['status']
            return 202, {'jobId': 'selected-job'}
        if method == 'GET' and path.startswith('/api/m/tasks/tasks/'):
            return 200, self.tasks[path.split('/')[-1]]
        mid = path.split('/')[3]
        write = gaps.core.PROBES[mid]['write']
        is_write_tool = mid != 'meals' or (body or {}).get('tool') == 'meals.household.save'
        if is_write_tool and method == write[0] and path == f'/api/m/{mid}' + write[1]:
            self.saved[mid] = body
            return 201, {}
        return 200, self.saved.get(mid, {})


class RehearsalGapsTest(unittest.TestCase):
    def test_both_module_writes_require_new_marker(self):
        for mid in ('finance', 'meals'):
            client = Client()
            with self.subTest(mid=mid):
                self.assertEqual(gaps.check(client, mid)['status'], 'pass')
                # Earlier successful data cannot satisfy a fresh withheld write.
                self.assertEqual(gaps.check(client, mid, True)['status'], 'fail')

    def test_job_requires_selected_tasks_result(self):
        with patch.object(gaps.core, 'job_runs', return_value=[]), \
                patch.object(gaps.core, 'wait_job', return_value={'state': 'completed'}):
            self.assertEqual(gaps.check(Client(), 'tasks-deferred-status')['status'], 'pass')
            self.assertEqual(gaps.check(Client(), 'tasks-deferred-status', True)['status'], 'fail')

    def test_failed_job_cannot_pass_on_a_changed_task(self):
        with patch.object(gaps.core, 'job_runs', return_value=[]), \
                patch.object(gaps.core, 'wait_job', return_value={'state': 'failed'}):
            self.assertEqual(gaps.check(Client(), 'tasks-deferred-status')['status'], 'fail')

    def test_unknown_check_is_refused(self):
        with self.assertRaises(ValueError):
            gaps.check(Client(), 'everything')


if __name__ == '__main__':
    unittest.main()
