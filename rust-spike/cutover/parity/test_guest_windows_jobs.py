import unittest
import guest_jobs
import guest_setup_writes
import guest_windows
import guest_windows_jobs


class Bind(unittest.TestCase):
    def test_swaps_in_windows_seams(self):
        orig = (guest_jobs.psql, guest_jobs.open_admin, guest_setup_writes.FOLDER)
        try:
            guest_windows_jobs.bind()
            self.assertIs(guest_jobs.psql, guest_windows.psql)
            self.assertIs(guest_jobs.open_admin, guest_windows.open_admin)
            self.assertEqual(guest_setup_writes.FOLDER, guest_windows.FOLDER)
        finally:
            guest_jobs.psql, guest_jobs.open_admin, guest_setup_writes.FOLDER = orig


if __name__ == '__main__':
    unittest.main()
