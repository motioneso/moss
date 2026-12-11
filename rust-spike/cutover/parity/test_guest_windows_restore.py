"""Tests for the Windows restore and sharing guest driver. No Windows needed."""
import base64
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_windows_restore as gwr  # noqa: E402

BROWSER = (Path(__file__).resolve().parents[2] / 'backup/tools/restore-browser.mjs').read_text()


class Helpers(unittest.TestCase):
    def test_browser_script_gets_the_long_wait(self):
        fixed = gwr.with_channel(gwr.retarget_import(BROWSER))
        self.assertIn('page.setDefaultTimeout(600_000)', fixed)
        self.assertNotIn('120_000', fixed)

    def test_long_wait_edit_fails_loudly_when_the_line_changes(self):
        changed = BROWSER.replace('page.setDefaultTimeout(120_000)', 'page.setDefaultTimeout(5)')
        with self.assertRaises(AssertionError):
            gwr.with_channel(gwr.retarget_import(changed))

    def test_backup_is_retried_until_it_passes(self):
        results = iter([False, False, True])

        def fake_backup(client, rows):
            ok = next(results)
            for r in rows:
                r.set(gwr.core.PASS if ok else gwr.core.FAIL, '')
            return 'bid1' if ok else None
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(gwr, 'HOME', Path(d)), mock.patch.object(gwr, 'BACKUP_PAUSE', 0), \
                mock.patch.object(gwr, 'account', return_value={'email': 'e', 'password': 'p'}), \
                mock.patch.object(gwr, 'client') as client, mock.patch.object(gwr.core, 'run_backup', fake_backup):
            client.return_value.call.return_value = (200, {})
            self.assertEqual(gwr.a_prepare(mock.Mock(lock_probe=False)), None)
            self.assertEqual((Path(d) / 'backup-id').read_text(), 'bid1')

    def test_backup_gives_up_after_the_attempts(self):
        def never(client, rows):
            rows[0].set(gwr.core.FAIL, 'x')
            return None
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(gwr, 'HOME', Path(d)), mock.patch.object(gwr, 'BACKUP_PAUSE', 0), \
                mock.patch.object(gwr, 'account', return_value={'email': 'e', 'password': 'p'}), \
                mock.patch.object(gwr, 'client') as client, mock.patch.object(gwr.core, 'run_backup', never):
            client.return_value.call.return_value = (200, {})
            with self.assertRaises(AssertionError):
                gwr.a_prepare(mock.Mock(lock_probe=False))

    def test_link_local_address_is_found_in_ipconfig_text(self):
        text = ('Ethernet adapter Ethernet:\n   IPv4 Address. . . : 10.0.2.15\n'
                'Ethernet adapter Ethernet 2:\n   Autoconfiguration IPv4 Address. . : 169.254.12.7(Preferred)\n')
        self.assertEqual(gwr.link_local_address(text), '169.254.12.7')
        self.assertIsNone(gwr.link_local_address('IPv4 Address. . . : 10.0.2.15'))

    def test_browser_script_gets_the_library_and_channel_the_guest_has(self):
        fixed = gwr.with_channel(gwr.retarget_import(BROWSER))
        self.assertIn('from "playwright-core"', fixed)
        self.assertNotIn('@playwright/test', fixed)
        self.assertIn('process.env.MOSS_BROWSER_CHANNEL', fixed)

    def test_browser_script_edits_fail_loudly_when_the_script_changes(self):
        with self.assertRaises(AssertionError):
            gwr.retarget_import('import x from "other";')
        with self.assertRaises(AssertionError):
            gwr.with_channel('nothing')

    def test_the_script_in_the_repo_keeps_working_on_linux(self):
        # The change to the shared script only adds an optional channel.
        self.assertIn('chromium.launch({ args:', BROWSER)


class Archive(unittest.TestCase):
    def test_newest_archive_is_chosen(self):
        with tempfile.TemporaryDirectory() as d:
            old, new = Path(d) / 'a.mossbak', Path(d) / 'b.mossbak'
            old.write_bytes(b'1'); new.write_bytes(b'22')
            import os
            os.utime(old, (1, 1))
            self.assertEqual(gwr.newest_archive(Path(d)), new)

    def test_none_found_fails_plainly(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(AssertionError):
                gwr.newest_archive(Path(d))


class Store(unittest.TestCase):
    def test_store_writes_both_private_files(self):
        data = {'words': ['one', 'two'], 'account': {'email': 'e@example.test', 'password': 'p'}}
        blob = base64.b64encode(json.dumps(data).encode()).decode()
        with tempfile.TemporaryDirectory() as d, mock.patch.object(gwr, 'HOME', Path(d)):
            gwr.b_store(mock.Mock(data=blob))
            self.assertEqual((Path(d) / '.moss-parity-words-a').read_text(), 'one two')
            self.assertEqual(json.loads((Path(d) / '.moss-parity-account-a').read_text()), data['account'])


IPCONFIG = """Ethernet adapter Ethernet:

   Physical Address. . . . . . . . . : 52-54-00-AA-BB-01
   Autoconfiguration IPv4 Address. . : 10.0.2.15(Preferred)

Ethernet adapter Ethernet 2:

   Physical Address. . . . . . . . . : 52-54-00-AA-BB-02
   Link-local IPv6 Address . . . . . : fe80::1%7(Preferred)
   Autoconfiguration IPv4 Address. . : 169.254.7.20(Preferred)
"""
ARP = """Interface: 169.254.7.21 --- 0x7
  Internet Address      Physical Address      Type
  169.254.7.20          52-54-00-aa-bb-02     dynamic
  169.254.7.2           52-54-00-aa-bb-99     dynamic
"""


class Control(unittest.TestCase):
    def test_final_restore_is_replaced_by_the_wrong_key_refusal(self):
        out = gwr.wrong_words_control(BROWSER)
        self.assertNotIn('Your Moss is ready', out.split('control wrong words')[0].rsplit('restore(config.archive, config.words)', 1)[1])
        self.assertIn('app_backup_wrong_key', out.split('control wrong words')[0].rsplit('restore(config.archive, config.words)', 1)[1])
        self.assertIn(gwr.CONTROL_REFUSED, out)
        self.assertIn('config.damaged', out)  # the damaged-archive step stays ahead of the control

    def test_control_edit_fails_loudly_when_the_script_changes(self):
        with self.assertRaises(AssertionError):
            gwr.wrong_words_control(BROWSER.replace('Your Moss is ready', 'Done'))

    def test_the_damaged_step_runs_in_both_runs(self):
        for words in (False, True):
            with tempfile.TemporaryDirectory() as d, mock.patch.object(gwr, 'HOME', Path(d)), \
                    mock.patch.object(gwr, 'WORK', Path(d) / 'w'), mock.patch.object(gwr, 'RUN', Path(d)), \
                    mock.patch.object(gwr.gw, 'use_staged_node', return_value=True), \
                    mock.patch.object(gwr.gw, 'program_dir', return_value=Path(d)), \
                    mock.patch.object(gwr.gw, 'sh'), mock.patch.object(gwr.socket.socket, 'connect_ex', return_value=0), \
                    mock.patch.object(gwr.subprocess, 'Popen') as popen, mock.patch.object(gwr.subprocess, 'run') as sub:
                (Path(d) / 'restore-archive').mkdir()
                (Path(d) / 'restore-archive/a.mossbak').write_bytes(b'abc')
                (Path(d) / '.moss-parity-words-a').write_text('one two three')
                (Path(d) / '.moss-parity-account-a').write_text(json.dumps({'name': 'n', 'email': 'e', 'password': 'p'}))
                (Path(d) / 'w').mkdir()
                (Path(d) / 'w/restore-browser.mjs').write_text('plain')
                (Path(d) / 'w/restore-browser-control.mjs').write_text('control')
                sub.return_value = mock.Mock(returncode=0, stdout='', stderr='')
                popen.return_value.wait.return_value = 0
                gwr.b_restore(mock.Mock(out=str(Path(d) / 'out.json'), source_name='PC', wrong_words=words))
                config = json.loads(sub.call_args.kwargs['input'])
                self.assertIn('damaged', config)
                self.assertTrue(sub.call_args.args[0][1].endswith('restore-browser-control.mjs' if words else 'restore-browser.mjs'))
                self.assertEqual(config['words'] != ['one', 'two', 'three'], words)


class LockProbe(unittest.TestCase):
    def test_probe_starts_only_when_asked_and_every_attempt_is_recorded(self):
        def fake_backup(client, rows):
            for r in rows:
                r.set(gwr.core.FAIL, 'HTTP 422')
            return None
        for asked in (False, True):
            with tempfile.TemporaryDirectory() as d, mock.patch.object(gwr, 'HOME', Path(d)), \
                    mock.patch.object(gwr, 'ATTEMPTS', Path(d) / 'a.json'), mock.patch.object(gwr, 'LOCK_LOG', Path(d) / 'l.log'), \
                    mock.patch.object(gwr, 'BACKUP_PAUSE', 0), mock.patch.object(gwr, 'BACKUP_ATTEMPTS', 2), \
                    mock.patch.object(gwr, 'account', return_value={'email': 'e', 'password': 'p'}), \
                    mock.patch.object(gwr, 'client') as client, mock.patch.object(gwr, 'start_lock_probe') as start, \
                    mock.patch.object(gwr.core, 'run_backup', fake_backup):
                client.return_value.call.return_value = (200, {})
                with self.assertRaises(AssertionError):
                    gwr.a_prepare(mock.Mock(lock_probe=asked))
                self.assertEqual(start.called, asked)
                self.assertEqual(len(json.loads((Path(d) / 'a.json').read_text())), 2)


class Link(unittest.TestCase):
    def test_address_belongs_to_the_adapter_block_that_lists_it(self):
        self.assertEqual(gwr.mac_for_address(IPCONFIG, '169.254.7.20'), '52-54-00-aa-bb-02')
        self.assertIsNone(gwr.mac_for_address(IPCONFIG, '169.254.7.2'))  # not a prefix match

    def test_neighbour_entry_is_read_by_exact_address(self):
        self.assertEqual(gwr.neighbor_mac(ARP, '169.254.7.20'), '52-54-00-aa-bb-02')
        self.assertEqual(gwr.neighbor_mac(ARP, '169.254.7.2'), '52-54-00-aa-bb-99')
        self.assertIsNone(gwr.neighbor_mac(ARP, '169.254.7.9'))
        self.assertIsNone(gwr.neighbor_mac('  169.254.7.20  ff-ff-ff-ff-ff-ff-ff dynamic', '169.254.7.20'))

    def test_link_is_alive_only_when_the_neighbour_is_machine_a(self):
        for arp, alive in ((ARP, True), ('', False)):
            with mock.patch.object(gwr.gw, 'sh', return_value=mock.Mock(stdout=arp)), \
                    mock.patch.object(gwr.socket.socket, 'connect_ex', return_value=111), \
                    mock.patch('builtins.print') as shown:
                gwr.b_link(mock.Mock(ip='169.254.7.20', mac='52-54-00-AA-BB-02'))
                self.assertEqual(json.loads(shown.call_args.args[0])['alive'], alive)
        with mock.patch.object(gwr.gw, 'sh', return_value=mock.Mock(stdout=ARP)), \
                mock.patch.object(gwr.socket.socket, 'connect_ex', return_value=111), mock.patch('builtins.print') as shown:
            gwr.b_link(mock.Mock(ip='169.254.7.20', mac='52-54-00-00-00-00'))
            self.assertFalse(json.loads(shown.call_args.args[0])['alive'])


class Sharing(unittest.TestCase):
    def test_result_file_per_state(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(gwr, 'HOME', Path(d)):
            self.assertNotEqual(gwr.sharing_result_file('on'), gwr.sharing_result_file('off'))

    def test_failure_is_written_for_the_host_to_read(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(gwr, 'HOME', Path(d)), \
                mock.patch.object(gwr, 'client', side_effect=OSError('no server')):
            (Path(d) / '.moss-parity-account').write_text(json.dumps({'email': 'a', 'password': 'b'}))
            gwr.a_sharing_run(mock.Mock(state='on'))
            got = json.loads(gwr.sharing_result_file('on').read_text())
            self.assertFalse(got['ok'])
            self.assertIn('OSError', got['error'])

    def test_success_needs_the_asked_state(self):
        class Fake:
            def call(self, method, path, body=None, timeout=60):
                return (200, {'sharing': True}) if method == 'PUT' else (200, {})
        with tempfile.TemporaryDirectory() as d, mock.patch.object(gwr, 'HOME', Path(d)), \
                mock.patch.object(gwr, 'client', return_value=Fake()):
            (Path(d) / '.moss-parity-account').write_text(json.dumps({'email': 'a', 'password': 'b'}))
            gwr.a_sharing_run(mock.Mock(state='on'))
            self.assertTrue(json.loads(gwr.sharing_result_file('on').read_text())['ok'])
            gwr.a_sharing_run(mock.Mock(state='off'))
            self.assertFalse(json.loads(gwr.sharing_result_file('off').read_text())['ok'])


if __name__ == '__main__':
    unittest.main()
