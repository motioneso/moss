"""Checker sensitivity for the rows fixed in F9. No database or VM access."""
import unittest
from unittest import mock

import job_rows_fixtures as fx


class FakeClient:
    def __init__(self, status=200):
        self.calls, self.status = [], status

    def call(self, method, path, body=None):
        self.calls.append((method, path, body))
        return self.status, {}


class NotesRow(unittest.TestCase):
    def test_embeddings_are_turned_off_with_an_empty_save(self):
        c = FakeClient()
        self.assertIsNone(fx._clear_embedding_endpoint(c))
        self.assertEqual(c.calls, [('PUT', '/api/m/memory/embedding', {})])

    def test_a_refused_save_is_reported(self):
        self.assertIn('HTTP 500', fx._clear_embedding_endpoint(FakeClient(500)))

    def test_no_model_stage_clears_the_endpoint_before_linking_the_folder(self):
        import inspect
        src = inspect.getsource(fx.job_notes_sync)
        self.assertLess(src.index('_clear_embedding_endpoint'), src.index("'PUT', '/api/m/notes/notes-source'"))




class MailRows(unittest.TestCase):
    def setUp(self):
        import job_rows_standins as st
        self.st = st

    def test_a_reused_account_waits_for_the_sync_connecting_queued(self):
        st = self.st
        states = iter([{'lastSyncFinishedAt': 'old'}, {'lastSyncFinishedAt': 'old'}, {'lastSyncFinishedAt': 'new'}, {'lastSyncFinishedAt': 'new'}])
        busy = iter([False, True])
        with mock.patch.object(st, '_account', side_effect=lambda c, a: next(states)), \
                mock.patch.object(st, '_mail_sync_idle', side_effect=lambda c: next(busy)):
            sleeps = []
            self.assertIsNone(st._settle_mail_sync(None, 'a', 'old', sleep=sleeps.append))
        self.assertEqual(len(sleeps), 3)

    def test_gives_up_with_a_reason_when_the_connect_sync_never_ends(self):
        st = self.st
        ticks = iter(range(0, 1000, 50))
        with mock.patch.object(st, '_account', return_value={'lastSyncFinishedAt': 'old'}):
            why = st._settle_mail_sync(None, 'a', 'old', sleep=lambda s: None, now=lambda: next(ticks))
        self.assertIn('never finished', why)

    def test_a_first_connect_with_no_prior_finish_still_waits_for_one(self):
        st = self.st
        states = iter([{}, {'lastSyncFinishedAt': 'first'}])
        with mock.patch.object(st, '_account', side_effect=lambda c, a: next(states)), \
                mock.patch.object(st, '_mail_sync_idle', return_value=True):
            self.assertIsNone(st._settle_mail_sync(None, 'a', None, sleep=lambda s: None))

    def test_refresh_failure_text_separates_count_marker_and_account(self):
        text = self.st.refresh_why(0, True, {'status': 'succeeded', 'accounts': [{'accountId': 'x'}]}, 'a', 'S')
        self.assertIn('0 messages counted', text)
        self.assertIn('S was read back', text)
        self.assertIn('is not among its 1 accounts', text)


class ProactiveRow(unittest.TestCase):
    def test_each_scenario_clears_tasks_planted_by_earlier_runs(self):
        import job_rows_proactive as pr
        seen = []
        pr._clear(lambda stmt: seen.append(stmt))
        self.assertTrue(any("DELETE FROM app.tasks WHERE title LIKE 'File the scanproof%'" in s for s in seen))


if __name__ == '__main__':
    unittest.main()
