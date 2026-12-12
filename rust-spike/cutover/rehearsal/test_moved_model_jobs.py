"""Receipt-window and source-judge wiring checks; no server or database used."""
import unittest
from unittest.mock import patch

import moved_model_jobs as jobs


class MovedModelJobsTest(unittest.TestCase):
    def check_model(self, traffic, completed=True, exists=True):
        events, peer = [], []

        def sql(query):
            nonlocal exists
            events.append(query)
            if query == 'remove':
                exists = False
                return []
            return ['1'] if exists else ['0']

        def setup(client, ctx, embedding=False):
            peer.append({'path': '/v1/models'})
            return True

        def row(client, ctx):
            jobs.model.setup(client, ctx)
            peer.extend(traffic)
            return jobs.model.effect(ctx, {'state': 'completed' if completed else 'failed'},
                                     'read', ['1'], 'remove', 'source marker')

        with patch.dict(jobs.MODEL_ROWS, {'fixture': row}), patch.object(jobs.model, 'setup', setup):
            result = jobs.model_pair(None, {'sql': sql}, 'fixture', lambda: list(peer))
        return result, events

    def test_source_row_result_and_its_post_setup_receipt_are_required(self):
        result, events = self.check_model([{'path': '/v1/embeddings'}])
        self.assertTrue(result['proven'])
        self.assertEqual(events, ['read', 'remove', 'read'])
        self.assertEqual(result['evidence'][0]['receiptCount'], 1)

    def test_discovery_does_not_count_as_job_outbound_receipt(self):
        result, events = self.check_model([])
        self.assertFalse(result['proven'])
        self.assertNotIn('remove', events)

    def test_unrelated_peer_request_does_not_count(self):
        result, _ = self.check_model([{'path': '/health'}])
        self.assertFalse(result['proven'])

    def test_failed_job_cannot_be_redeemed_by_a_receipt(self):
        result, events = self.check_model([{'path': '/v1/chat/completions'}], completed=False)
        self.assertFalse(result['proven'])
        self.assertNotIn('remove', events)

    def test_missing_saved_marker_does_not_count_as_control(self):
        result, events = self.check_model([{'path': '/v1/chat/completions'}], exists=False)
        self.assertFalse(result['proven'])
        self.assertNotIn('remove', events)

    def test_other_share_cannot_be_dispatched_by_these_adapters(self):
        with self.assertRaises(ValueError):
            jobs.model_pair(None, {}, 'host:export.build', lambda: [])
        with self.assertRaises(ValueError):
            jobs.chat_pair(None, {}, 'host:chat.voice-request', lambda: [])


if __name__ == '__main__':
    unittest.main()
