"""Host checks for both moved-instance control driver sets."""
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'parity'))
import job_rows
from moved_job_controls import (effect_pair, effect_controls, first_unproven, export_check,
                                control_detected, recording_check, receipt_attribution)


class MovedJobControlsTest(unittest.TestCase):
    def sql(self, exists=True, removal=True):
        state = {'exists': exists, 'removed': False}

        def execute(query):
            if query == 'remove':
                state['removed'] = True
                if removal:
                    state['exists'] = False
                return []
            return ['1'] if state['exists'] else ['0']
        return execute, state

    def test_completed_effect_and_removed_effect_use_identical_judge(self):
        sql, state = self.sql()
        result = effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove')
        self.assertTrue(result['proven'])
        self.assertTrue(state['removed'])
        self.assertEqual(result['wrongResult'], 'fail')

    def test_failed_job_or_missing_baseline_cannot_count_as_control(self):
        for exists, job_state in ((True, 'failed'), (False, 'completed')):
            sql, state = self.sql(exists)
            result = effect_pair(sql, {'state': job_state}, 'read', ['1'], 'remove')
            self.assertFalse(result['proven'])
            self.assertFalse(state['removed'])
            self.assertEqual(result['wrongResult'], 'not-run')

    def test_outbound_job_needs_its_receipt_before_mutation(self):
        sql, state = self.sql()
        self.assertFalse(effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove', outbound=True)['proven'])
        self.assertFalse(state['removed'])
        self.assertTrue(effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove',
                                    receipts=[{'path': '/v1/embeddings'}], outbound=True)['proven'])

    def test_ineffective_mutation_is_not_a_detected_control(self):
        sql, _ = self.sql(removal=False)
        self.assertFalse(effect_pair(sql, {'state': 'completed'}, 'read', ['1'], 'remove')['proven'])

    def test_sql_setup_error_is_not_control_evidence(self):
        def refused(_):
            raise RuntimeError('setup refused')
        with self.assertRaises(RuntimeError):
            effect_pair(refused, {'state': 'completed'}, 'read', ['1'], 'remove')

    def test_assignment_ignores_aliases_and_prior_passes(self):
        rows = [{'runtimeKinds': ['one']}, {'runtimeKinds': ['two']},
                {'runtimeKinds': ['two', 'three']}, {'runtimeKinds': ['four']}]
        self.assertEqual(first_unproven(rows, {'one'}, 2), ['two', 'three'])


class ReceiptAttributionTest(unittest.TestCase):
    def test_each_request_needs_one_exact_running_job_observation(self):
        run = {'id': 'worker', 'state': 'completed', 'kind': 'chat.extract-facts'}
        receipt = {'seq': 1, 'endpointId': 'dedicated-peer', 'activeRunIds': ['worker'],
                   'activeRows': [{'id': 'worker', 'state': 'running', 'queue': run['kind']}],
                   'activeQuery': 'read exact owner, queue and resource',
                   'path': '/v1/chat/completions', 'body_sha256': 'request-digest'}
        check = lambda rows, endpoint='dedicated-peer', job=run: receipt_attribution(rows, endpoint, job)['proven']
        self.assertTrue(check([receipt]))
        self.assertTrue(check([receipt, {**receipt, 'seq': 2}]))
        for change in ({'activeRunIds': []}, {'activeRunIds': ['other']},
                       {'activeRunIds': ['worker', 'other']}, {'endpointId': 'stale-peer'},
                       {'path': '/v1/models'}, {'body_sha256': ''}, {'seq': 0},
                       {'activeRows': []}, {'activeQuery': ''},
                       {'activeRows': [{'id': 'other', 'state': 'running', 'queue': run['kind']}]},
                       {'activeRows': [{'id': 'worker', 'state': 'completed', 'queue': run['kind']}]},
                       {'activeRows': [{'id': 'worker', 'state': 'running', 'queue': 'other'}]}):
            with self.subTest(change=change):
                self.assertFalse(check([{**receipt, **change}]))
        self.assertFalse(check([]))
        self.assertFalse(check([receipt, receipt]))
        self.assertFalse(check([receipt, {**receipt, 'seq': 2, 'activeRunIds': ['other']}]))
        self.assertFalse(check([receipt], endpoint=''))
        self.assertFalse(check([receipt], job={'id': 'worker', 'state': 'failed'}))
        self.assertFalse(check([receipt], job={'state': 'completed'}))
        self.assertFalse(check([receipt], job={'id': 'worker', 'state': 'completed'}))
        self.assertFalse(check([receipt], job={**run, 'id': 'other'}))

    def test_module_api_kind_matches_its_physical_queue(self):
        run = {'id': 'worker', 'state': 'completed', 'kind': 'news:news-revalidate'}
        receipt = {'seq': 1, 'endpointId': 'peer', 'activeRunIds': ['worker'],
                   'activeRows': [{'id': 'worker', 'state': 'running',
                                   'queue': 'm-19fba0e995b9794fc2c26217bf3b725c.news-revalidate'}],
                   'activeQuery': 'read exact module worker',
                   'path': '/v1/chat/completions', 'body_sha256': 'request-digest'}
        self.assertTrue(receipt_attribution([receipt], 'peer', run)['proven'])
        self.assertFalse(receipt_attribution([receipt], 'peer', {**run, 'kind': 'other:news-revalidate'})['proven'])


class IndependentEffectControls(unittest.TestCase):
    def exercise(self, ineffective=False, bad_restore=False, broken_read=False, **kwargs):
        state = {'mail': True, 'calendar': True}
        history = []

        def sql(query):
            history.append(query)
            if query == 'read':
                if broken_read and not state['mail']:
                    raise RuntimeError('read failed')
                return ['1'] if all(state.values()) else ['0']
            operation, key = query.split()
            if operation == 'remove' and not ineffective:
                state[key] = False
            if operation == 'restore' and not bad_restore:
                state[key] = True
            return []

        controls = [(k, 'remove ' + k, 'restore ' + k) for k in state]
        try:
            result = effect_controls(sql, {'state': 'completed'}, 'read', ['1'], controls, **kwargs)
        except RuntimeError:
            self.assertTrue(all(state.values()), 'restore must run even after a read error')
            raise
        return result, history

    def test_each_required_stream_fails_alone_and_is_restored(self):
        result, history = self.exercise()
        self.assertTrue(result['proven'])
        self.assertEqual([c['control'] for c in result['controls']], ['mail', 'calendar'])
        self.assertTrue(all(c['wrongResult'] == 'fail' and c['restored'] for c in result['controls']))
        self.assertLess(history.index('restore mail'), history.index('remove calendar'))

    def test_no_mutation_without_receipts_and_no_false_control(self):
        result, history = self.exercise(outbound=True)
        self.assertFalse(result['proven'])
        self.assertNotIn('remove mail', history)
        self.assertFalse(self.exercise(ineffective=True)[0]['proven'])

    def test_failed_restoration_stops_before_next_control(self):
        result, history = self.exercise(bad_restore=True)
        self.assertFalse(result['proven'])
        self.assertFalse(result['controls'][0]['restored'])
        self.assertNotIn('remove calendar', history)

    def test_read_error_restores_and_propagates(self):
        with self.assertRaisesRegex(RuntimeError, 'read failed'):
            self.exercise(broken_read=True)

    def test_empty_or_duplicate_controls_are_rejected(self):
        for controls in ([], [('mail', 'remove', 'restore')] * 2):
            with self.assertRaises(ValueError):
                effect_controls(lambda _: ['1'], {'state': 'completed'}, 'read', ['1'], controls)


class Client:
    def __init__(self):
        self.paths = []

    def call(self, method, path, body=None, **kwargs):
        self.paths.append(path)
        return 200, 'other real export'


class ExportControls(unittest.TestCase):
    def test_failed_worker_and_setup_are_not_controls(self):
        self.assertFalse(control_detected('fail', 1, []))
        self.assertFalse(control_detected('fail', 1, [{'completed': False, 'resultPresent': False}]))
        self.assertFalse(control_detected('fail', 0, [{'completed': True, 'resultPresent': False}]))
        self.assertFalse(control_detected('pass', 1, [{'completed': True, 'resultPresent': True}]))

    def run_control(self, kind, reads):
        client = Client()

        def row(c, ctx):
            for _ in range(reads):
                c.call('GET', '/api/me/export/download/tested-resource')
            return job_rows.judge_run({'state': 'completed'}, False)

        name = 'job_export_build' if kind.endswith('build') else 'job_export_cleanup'
        with patch.object(job_rows, '_start_export', return_value=('other-resource', '')), \
                patch.object(job_rows, '_wait_export'), patch.object(job_rows, name, row):
            result = export_check(client, {}, kind, True)
        self.assertTrue(result['controlDetected'])
        return client.paths

    def test_build_reads_the_other_resource(self):
        self.assertEqual(self.run_control('host:export.build', 1), ['/api/me/export/download/other-resource'])

    def test_cleanup_keeps_initial_file_check(self):
        self.assertEqual(self.run_control('host:export.cleanup', 2), [
            '/api/me/export/download/tested-resource', '/api/me/export/download/other-resource'])

    def test_control_export_setup_failure_is_loud(self):
        with patch.object(job_rows, '_start_export', return_value=(None, 'refused')):
            with self.assertRaises(RuntimeError):
                export_check(Client(), {}, 'host:export.build', True)


class RecordingControls(unittest.TestCase):
    def run_control(self, worker='completed', fresh=True):
        import job_rows_fixtures as rows
        peer = [{'kind': 'speech', 'path': '/v1/audio/transcriptions', 'seq': 1}]

        class RecordingClient:
            paths = []

            def call(self, method, path, body=None, **kwargs):
                self.paths.append(path)
                if method == 'POST':
                    return 201, {'meeting': {'id': 'other'}}
                return 200, {'segments': []}

            def call_raw(self, *args, **kwargs):
                return 200, {}

        def row(client, ctx):
            self.assertNotIn('import_result', ctx)
            client.call_raw('PUT', '/upload', b'actual audio')
            client.call('GET', '/api/m/meetings/records/tested/transcript?maxSegments=50')
            if fresh:
                peer.append({'kind': 'speech', 'path': '/v1/audio/transcriptions', 'seq': 2})
            return rows.judge_run({'state': worker}, False)

        client = RecordingClient()
        with patch.object(rows, 'job_recording_import', row):
            result = recording_check(client, {'import_result': ('pass', '')}, lambda: peer, True)
        return result, client.paths

    def test_redirects_real_transcript_after_upload(self):
        result, paths = self.run_control()
        self.assertTrue(result['controlDetected'])
        self.assertEqual(paths[-1], '/api/m/meetings/records/other/transcript?maxSegments=50')
        self.assertEqual([r['seq'] for r in result['receipts']], [2])

    def test_failed_worker_or_previous_receipt_is_not_control(self):
        self.assertFalse(self.run_control(worker='failed')[0]['controlDetected'])
        self.assertFalse(self.run_control(fresh=False)[0]['controlDetected'])


if __name__ == '__main__':
    unittest.main()
