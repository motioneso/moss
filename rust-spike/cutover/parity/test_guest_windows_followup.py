import json
import tempfile
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import guest_windows_followup as followup


class LocalFixtures(unittest.TestCase):
    def test_model_control_actually_stops_the_endpoint_and_fresh_run_recovers(self):
        with followup.fixtures() as fx:
            url = f'http://127.0.0.1:{fx["modelPort"]}/v1/embeddings'
            request = urllib.request.Request(url, json.dumps({'input': 'garden', 'model': 'proof'}).encode(),
                                             headers={'Content-Type': 'application/json'})
            with urllib.request.urlopen(request, timeout=3) as reply:
                self.assertTrue(json.load(reply)['data'])
            urllib.request.urlopen(f'http://127.0.0.1:{fx["controlPort"]}/stop-model', timeout=3).close()
            with self.assertRaises(urllib.error.URLError):
                urllib.request.urlopen(request, timeout=3)
        with followup.fixtures() as fx:
            urllib.request.urlopen(f'http://127.0.0.1:{fx["controlPort"]}/state', timeout=3).close()

    def test_speech_marker_matches_the_real_fixture_response(self):
        with followup.fixtures() as fx:
            request = urllib.request.Request(f'http://127.0.0.1:{fx["speechPort"]}/v1/audio/transcriptions',
                                             b'fixture audio', method='POST')
            with urllib.request.urlopen(request, timeout=3) as reply:
                self.assertIn(fx['speechMarker'], json.load(reply)['text'])

    def test_fixture_servers_close_on_driver_error(self):
        servers = []
        with self.assertRaisesRegex(RuntimeError, 'driver failed'):
            with followup.fixtures() as fx:
                servers.extend(value for key, value in fx.items() if key.endswith('Port'))
                raise RuntimeError('driver failed')
        import socket
        for port in servers:
            with self.assertRaises(OSError):
                socket.create_connection(('127.0.0.1', port), timeout=1)


class Dispatch(unittest.TestCase):
    def test_jobs_keeps_selection_control_and_failure_exit(self):
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(followup.guest_windows, 'HOME', Path(d)), \
                mock.patch.object(followup, 'fixtures') as fixtures, \
                mock.patch.object(followup.guest_jobs, 'rows', return_value=1) as rows:
            fixtures.return_value.__enter__.return_value = {'modelPort': 42}
            args = SimpleNamespace(out='receipt.json', negative='stop-model', only='job:host:chat.embed-turn')
            self.assertEqual(followup.jobs(args), 1)
            passed = rows.call_args.args[0]
            self.assertEqual((passed.out, passed.negative, passed.only), (args.out, args.negative, args.only))
            self.assertTrue(passed.fixtures)
            self.assertEqual(json.loads((Path(d) / 'fixtures.json').read_text()), {'modelPort': 42})

    def test_jobs_without_selection_cannot_start_fixtures(self):
        with mock.patch.object(followup.guest_windows_jobs, 'bind'), \
                mock.patch.object(followup, 'fixtures') as fixtures, self.assertRaises(SystemExit):
            followup.main(['jobs', '--out', 'receipt.json'])
        fixtures.assert_not_called()


if __name__ == '__main__':
    unittest.main()
