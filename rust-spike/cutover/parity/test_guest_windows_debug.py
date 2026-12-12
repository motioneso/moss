"""Host adapter checks; these are deliberately not Windows job qualifications."""
import contextlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import guest_windows_debug as debug


class WindowsDebugAdapters(unittest.TestCase):
    def test_exact_fifteen_rows_have_executable_checkers(self):
        expected = {
            'job:calendar:calendar-day-plan-apply', 'job:connectors:calendar-monitor',
            'job:connectors:email-refresh-google', 'job:connectors:google-sync',
            'job:connectors:google-sync-sweep', 'job:connectors:outlook-calendar',
            'job:finance:finance.connect-poll', 'job:finance:finance.sync-run',
            'job:meetings:meetings.recording-notice', 'job:host:chat.deliver-reminder',
            'job:host:chat.heartbeat-notify', 'job:host:connectors.email-refresh-account',
            'job:host:connectors.google-sync-continuation',
            'job:host:notifications.push.deliver', 'job:host:notifications.push.summary',
        }
        self.assertEqual(debug.ROWS, expected)
        for row in expected - debug.push.ROWS:
            self.assertTrue(callable(debug.standins.STANDIN_ROWS[row]))

    def test_fixture_settings_use_guest_loopback_and_guest_certificate(self):
        urls = {name: f'http://127.0.0.1:{port}' for name, port in debug.PORTS.items()}
        patch = debug.settings_patch({'mail': {'certificate': r'C:\mossagent\mail.crt'}}, 'owner', urls)
        self.assertEqual(patch['test_only_google_token_url'], 'http://127.0.0.1:5396/token')
        self.assertEqual(patch['test_only_plaid_url'], 'http://127.0.0.1:5398')
        self.assertEqual(patch['outlook_browser']['owner'], 'owner')
        self.assertEqual(patch['test_only_mail']['trusted_certificate'], r'C:\mossagent\mail.crt')
        self.assertEqual(patch['test_only_mail']['smtp_security'], 'implicit_tls')
        plain = debug.settings_patch({'mail': {'tls': False}}, 'owner', urls)
        self.assertEqual(plain['test_only_mail']['smtp_security'], 'none')

    def test_configuration_preserves_settings_and_passes_push_environment_to_start(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            (folder / 'modules.json').write_text(json.dumps({'ai_key': 'existing-fixture-key', 'keep': True}))
            account = folder / 'account'
            account.write_text('{}')
            seen = []
            with mock.patch.object(debug.guest_windows, 'FOLDER', folder), \
                    mock.patch.object(debug.guest_windows, 'HOME', folder), \
                    mock.patch.object(debug.guest_setup_writes, 'ACCOUNT', account), \
                    mock.patch.object(debug.guest_setup_writes, 'client'), \
                    mock.patch.object(debug.guest_jobs, 'sign_in', return_value={'user': {'id': 'owner'}}), \
                    mock.patch.object(debug.guest_windows_jobs, 'restart_service',
                                      side_effect=lambda: seen.append(debug.os.environ['MOSS_TEST_ONLY_PUSH_PEER'])):
                urls = {key: f'http://127.0.0.1:{port}' for key, port in debug.PORTS.items()}
                debug.configure({'mail': {}}, urls)
            self.assertEqual(seen, ['push.example.com=http://127.0.0.1:5399'])
            self.assertEqual((folder / '.moss-proof-ai-key').read_text().strip(), 'existing-fixture-key')
            self.assertTrue(json.loads((folder / 'modules.json').read_text())['keep'])

    def test_relays_close_earlier_listeners_if_a_later_one_cannot_bind(self):
        closed = []

        @contextlib.contextmanager
        def relay(url, port):
            if port == 2:
                raise OSError('port already held')
            try:
                yield mock.Mock(url=url)
            finally:
                closed.append(port)

        with mock.patch.object(debug, 'Relay', relay), self.assertRaises(OSError):
            with debug.relays({'upstreams': {'google': 'http://one:1', 'push': 'http://two:2'}},
                              {'google': 1, 'push': 2}):
                self.fail('partial setup must not yield')
        self.assertEqual(closed, [1])

    def test_unknown_row_cannot_open_a_database(self):
        with mock.patch.object(debug.guest_setup_writes, 'client') as client, self.assertRaises(ValueError):
            debug.run_row({}, {}, 'job:host:system.upgrade-check')
        client.assert_not_called()

    def test_push_sealing_requires_existing_node_without_installing_it(self):
        with mock.patch.object(debug.shutil, 'which', return_value=None), self.assertRaisesRegex(RuntimeError, 'existing Node'):
            debug.push_context('http://127.0.0.1:5399', 'synthetic-key', 'v1')


if __name__ == '__main__':
    unittest.main()
