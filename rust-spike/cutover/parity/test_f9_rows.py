"""Checker sensitivity for the rows fixed in F9. No database or VM access."""
import unittest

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


if __name__ == '__main__':
    unittest.main()
