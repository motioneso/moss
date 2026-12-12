import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'parity'))
import job_rows
from moved_job_controls import export_check, control_detected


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


if __name__ == '__main__':
    unittest.main()
