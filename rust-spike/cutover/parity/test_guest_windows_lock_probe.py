"""Tests for the lock probe's pure parts. The Windows-only calls are not run here."""
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_windows_lock_probe as probe  # noqa: E402


class Err(OSError):
    def __init__(self, winerror):
        super().__init__(winerror, 'x')
        self.winerror = winerror


class Scan(unittest.TestCase):
    def test_only_lock_and_sharing_violations_count(self):
        self.assertTrue(probe.is_lock_error(Err(33)))
        self.assertTrue(probe.is_lock_error(Err(32)))
        self.assertFalse(probe.is_lock_error(Err(5)))
        self.assertFalse(probe.is_lock_error(OSError('plain')))

    def test_native_read_retains_the_lock_error_and_closes_the_handle(self):
        api = mock.Mock()
        api.CreateFile.return_value = 123
        api.ReadFile.side_effect = Err(33)
        with mock.patch.dict(sys.modules, {'_winapi': api}), self.assertRaises(Err) as got:
            probe.read_first_byte(Path('module-install.lock'))
        self.assertEqual(got.exception.winerror, 33)
        api.CloseHandle.assert_called_once_with(123)

    def test_scan_names_the_locked_file_and_skips_the_database_folder(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / 'database').mkdir()
            (root / 'database/x').write_text('1')
            (root / 'modules').mkdir()
            (root / 'modules/a.lock').write_text('1')
            (root / 'module-install.lock').write_text('1')
            (root / 'fine.txt').write_text('1')

            def fake(path):
                if str(path).endswith(('module-install.lock', 'a.lock', os.path.join('database', 'x'))):
                    raise Err(33)
            with mock.patch.object(probe, 'read_first_byte', fake):
                found = probe.scan(root)
        self.assertEqual(found, [('module-install.lock', 33), ('modules/a.lock', 33)])


if __name__ == '__main__':
    unittest.main()
