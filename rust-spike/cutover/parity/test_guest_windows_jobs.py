import unittest
from pathlib import Path
from unittest import mock
import guest_jobs
import guest_setup_writes
import guest_windows
import guest_windows_jobs
import job_rows_fixtures


class Bind(unittest.TestCase):
    def test_swaps_in_windows_seams(self):
        orig = (guest_jobs.psql, guest_jobs.open_admin, guest_setup_writes.FOLDER, guest_jobs.FOLDER_DB,
                job_rows_fixtures._restart_server)
        try:
            guest_windows_jobs.bind()
            self.assertIs(guest_jobs.psql, guest_windows.psql)
            self.assertIs(guest_jobs.open_admin, guest_windows.open_admin)
            self.assertEqual(guest_setup_writes.FOLDER, guest_windows.FOLDER)
            self.assertIs(job_rows_fixtures._restart_server, guest_windows_jobs.restart_server)
        finally:
            (guest_jobs.psql, guest_jobs.open_admin, guest_setup_writes.FOLDER, guest_jobs.FOLDER_DB,
             job_rows_fixtures._restart_server) = orig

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


if __name__ == '__main__':
    unittest.main()
