import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'parity'))
import job_rows
from moved_job_controls import export_check, control_detected, recording_check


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
