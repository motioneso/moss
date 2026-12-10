"""Host checks for Windows orchestration and real TCP relay traffic. No VM or database needed."""
import argparse
import http.server
import json
import socket
import sys
import tempfile
import threading
import unittest
import urllib.request
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_windows
import parity_core as core
import phase8_parity_windows as windows
from guest_tcp_relay import Relay


def receipts():
    rows = core.build_checklist()
    for row in rows:
        row.set(core.PASS)
    return core.report(rows), {'rows': [r.as_json() for r in rows if r.id.startswith('job:')],
                               'kinds': ['tasks:tasks-deferred-status'], 'isolation': {'status': core.PASS, 'reason': ''}}


class Results(unittest.TestCase):
    def test_overlay_is_downloaded_and_passed_to_setup(self):
        command = windows.prepare('http://host:9', 'py.zip', 'Moss-7.0.0-setup.exe', 'instance-fixture.exe', 'gnu.zip')
        self.assertIn('http://host:9/gnu.zip', command)
        self.assertIn('Expand-Archive overlay.zip in\\overlay', command)
        self.assertIn('--overlay', windows.guest_step('setup', overlay=True))

    def test_job_failure_replaces_core_placeholder_and_changes_verdict(self):
        baseline, jobs = receipts()
        row = jobs['rows'][0]
        row.update(status=core.FAIL, reason='the job did not write its expected result')
        result = windows.combine(baseline, jobs, build_flavor='gnu')
        found = {r['id']: r for r in result['rows']}[row['id']]
        self.assertEqual(found, row)
        self.assertEqual(result['verdict'], core.FAIL)
        self.assertEqual(result['counts'][core.FAIL], 1)
        self.assertTrue(result['msvcRerunRequired'])

    def test_missing_job_receipt_does_not_reuse_core_passes(self):
        baseline, _ = receipts()
        result = windows.combine(baseline, {}, {'jobs': 'job driver timed out'})
        jobs = [r for r in result['rows'] if r['id'].startswith('job:')]
        self.assertTrue(jobs)
        self.assertTrue(all(r['status'] == core.INCOMPLETE and r['reason'] == 'job driver timed out' for r in jobs))
        self.assertEqual(result['verdict'], core.INCOMPLETE)
        self.assertEqual(sum(result['counts'].values()), len(result['rows']))

    def test_isolation_and_kinds_failures_are_counted(self):
        baseline, jobs = receipts()
        jobs.update(kinds='FAILED: an unknown kind has no row', isolation={'status': core.FAIL, 'reason': 'wrong owner'})
        result = windows.combine(baseline, jobs)
        self.assertEqual(result['counts'][core.FAIL], 2)

    def test_both_drivers_run_and_raw_receipts_are_saved(self):
        baseline, jobs = receipts()
        with tempfile.TemporaryDirectory() as d, mock.patch.object(windows, 'guest', side_effect=[
                'core log', json.dumps(baseline), 'job log', json.dumps(jobs)]) as guest:
            result = windows.run_rows('exec', Path(d), 'http://host:9', 'no-agent', 'wrong-task', 'gnu')
            self.assertEqual(result['verdict'], core.PASS)
            self.assertIn('guest_windows.py run', guest.call_args_list[0].args[1])
            self.assertIn('guest_windows_jobs.py rows', guest.call_args_list[2].args[1])
            self.assertIn('--negative wrong-task', guest.call_args_list[2].args[1])
            self.assertNotIn('--model-url', guest.call_args_list[2].args[1])
            self.assertEqual(json.loads((Path(d) / 'jobs.json').read_text()), jobs)

    def test_core_crash_still_attempts_jobs_and_reports_every_row(self):
        _, jobs = receipts()
        with tempfile.TemporaryDirectory() as d, mock.patch.object(windows, 'guest', side_effect=[
                TimeoutError('core command'), 'job log', json.dumps(jobs)]):
            result = windows.run_rows('exec', Path(d), 'http://host:9')
        self.assertEqual(len(result['rows']), len(core.build_checklist()) + 2)
        self.assertIn('core', result['driverErrors'])
        self.assertTrue(all(r['status'] == core.PASS for r in result['rows'] if r['id'].startswith('job:')))


class LoopbackRelay(unittest.TestCase):
    def test_real_request_and_response_reach_host_and_listener_closes(self):
        received = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                received.append((self.path, self.rfile.read(int(self.headers['Content-Length']))))
                self.send_response(200)
                self.send_header('Content-Length', '12')
                self.end_headers()
                self.wfile.write(b'host-answer\n')

        with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler) as host:
            thread = threading.Thread(target=host.serve_forever, daemon=True)
            thread.start()
            try:
                with Relay(f'http://127.0.0.1:{host.server_port}/v1/test') as relay:
                    port = relay.server.server_address[1]
                    self.assertEqual(relay.server.server_address[0], '127.0.0.1')
                    with urllib.request.urlopen(relay.url, data=b'guest-body', timeout=5) as response:
                        self.assertEqual(response.read(), b'host-answer\n')
                    self.assertEqual(received, [('/v1/test', b'guest-body')])
                with self.assertRaises(OSError):
                    socket.create_connection(('127.0.0.1', port), timeout=1)
            finally:
                host.shutdown()
                thread.join(timeout=5)

    def test_windows_chat_gets_loopback_url_and_original_is_restored_on_failure(self):
        args = argparse.Namespace(model_url='http://host:9')
        relay = mock.MagicMock()
        relay.__enter__.return_value.url = 'http://127.0.0.1:12345'

        def run(a, **kw):
            self.assertEqual(a.model_url, 'http://127.0.0.1:12345')
            raise RuntimeError('guest failed')

        with mock.patch.object(guest_windows, 'Relay', return_value=relay), \
                mock.patch.object(guest_windows.guest_linux, 'run', side_effect=run):
            with self.assertRaises(RuntimeError):
                guest_windows.run(args)
        self.assertEqual(args.model_url, 'http://host:9')
        relay.__exit__.assert_called_once()


if __name__ == '__main__':
    unittest.main()
