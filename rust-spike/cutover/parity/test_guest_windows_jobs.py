import json
import socket
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path
from unittest import mock
import guest_jobs
import guest_setup_writes
import guest_windows
import guest_windows_jobs
import job_rows_fixtures
import job_rows_model
import la_time
import parity_core


class Bind(unittest.TestCase):
    def test_swaps_in_windows_seams(self):
        orig = (guest_jobs.psql, guest_jobs.open_admin, guest_setup_writes.FOLDER, guest_jobs.FOLDER_DB,
                job_rows_fixtures._restart_server, job_rows_model.AGENT_INSTALLER)
        try:
            guest_windows_jobs.bind()
            self.assertIs(guest_jobs.psql, guest_windows.psql)
            self.assertIs(guest_jobs.open_admin, guest_windows.open_admin)
            self.assertEqual(guest_setup_writes.FOLDER, guest_windows.FOLDER)
            self.assertIs(job_rows_fixtures._restart_server, guest_windows_jobs.restart_server)
            self.assertIs(job_rows_model.AGENT_INSTALLER, guest_windows.install_agent)
        finally:
            (guest_jobs.psql, guest_jobs.open_admin, guest_setup_writes.FOLDER, guest_jobs.FOLDER_DB,
             job_rows_fixtures._restart_server, job_rows_model.AGENT_INSTALLER) = orig

    def test_restart_uses_windows_service_and_refreshes_origin_after_it_answers(self):
        client = mock.Mock(origin='https://old')
        fresh = mock.Mock(origin='https://new')
        with mock.patch.object(guest_windows, 'program_dir', return_value=Path('programs')), \
                mock.patch.object(guest_windows, 'sh') as sh, \
                mock.patch.object(guest_setup_writes, 'client', side_effect=[OSError('starting'), fresh]), \
                mock.patch.object(guest_windows_jobs.time, 'sleep') as sleep:
            guest_windows_jobs.restart_server(client)
        self.assertEqual(sh.call_args_list, [
            mock.call(Path('programs/moss-launcher.exe'), 'service-stop', guest_windows.FOLDER),
            mock.call(Path('programs/moss-launcher.exe'), 'service-start', guest_windows.FOLDER)])
        sleep.assert_called_once_with(3)
        fresh.wait.assert_called_once_with('/api/modules/catalog-view', ok=(200, 401, 403), deadline=5)
        self.assertEqual(client.origin, 'https://new')


class ModelFixtures(unittest.TestCase):
    def test_fixtures_sets_the_ai_key_and_restarts(self):
        with tempfile.TemporaryDirectory() as d:
            home, folder = Path(d), Path(d) / 'instance'
            folder.mkdir()
            (folder / 'modules.json').write_text(json.dumps({'keep': 1}))
            with mock.patch.object(guest_windows, 'HOME', home), mock.patch.object(guest_windows, 'FOLDER', folder), \
                    mock.patch.object(guest_windows_jobs, 'restart_service') as restart:
                self.assertEqual(guest_windows_jobs.fixtures(None), 0)
                first = json.loads((folder / 'modules.json').read_text())
                guest_windows_jobs.fixtures(None)
                second = json.loads((folder / 'modules.json').read_text())
            self.assertEqual(first['keep'], 1)
            self.assertEqual(len(first['ai_key']), 48)
            self.assertEqual(first['ai_key'], second['ai_key'])
            self.assertEqual(restart.call_count, 2)

    def test_relay_listens_on_the_fixed_model_port(self):
        with socket.socket() as probe:
            probe.bind(('127.0.0.1', 0))
            port = probe.getsockname()[1]
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / 'fixtures.json').write_text(json.dumps({'modelPort': port, 'hostModel': 'http://127.0.0.1:9'}))
            with guest_windows_jobs.model_relay(True, Path(d)) as relay:
                self.assertEqual(relay.url, f'http://127.0.0.1:{port}')
                socket.create_connection(('127.0.0.1', port), timeout=3).close()
            with guest_windows_jobs.model_relay(False) as none:
                self.assertIsNone(none)

    def test_seal_program_prefers_the_windows_exe(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / 'p').mkdir()
            (Path(d) / 'p/seal-ai-credential.exe').write_text('')
            with mock.patch.object(job_rows_fixtures, 'HOME', Path(d)):
                self.assertEqual(job_rows_fixtures.seal_program().name, 'seal-ai-credential.exe')
            (Path(d) / 'p/seal-ai-credential.exe').unlink()
            with mock.patch.object(job_rows_fixtures, 'HOME', Path(d)):
                self.assertEqual(job_rows_fixtures.seal_program().name, 'seal-ai-credential')


class LosAngelesTime(unittest.TestCase):
    def test_matches_the_zone_rules_across_dst_edges(self):
        zone = __import__('zoneinfo').ZoneInfo('America/Los_Angeles')
        for iso in ('2026-12-10T21:00:00', '2026-07-01T12:00:00', '2026-03-08T09:59:00', '2026-03-08T10:01:00',
                    '2026-11-01T08:59:00', '2026-11-01T09:01:00', '2027-03-14T10:30:00'):
            now = datetime.fromisoformat(iso).replace(tzinfo=timezone.utc)
            self.assertEqual(la_time.la_now(now), now.astimezone(zone).replace(tzinfo=None), iso)


class OnlyList(unittest.TestCase):
    def test_only_accepts_a_comma_list(self):
        rows = [r for r in parity_core.build_checklist() if r.id.startswith('job:')][:3]
        parity_core.run_jobs(rows, None, {'only': f'{rows[0].id},{rows[2].id}'})
        self.assertFalse(rows[0].reason.startswith('not selected'))
        self.assertTrue(rows[1].reason.startswith('not selected'))
        self.assertFalse(rows[2].reason.startswith('not selected'))


if __name__ == '__main__':
    unittest.main()
