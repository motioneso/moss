import contextlib
import copy
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import guest_windows_backup_hold as hold


class HoldProof(unittest.TestCase):
    def test_backup_occurs_inside_live_hold_and_control_recovers(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            runtime = folder / 'modules/modules/host.lock'
            runtime.parent.mkdir(parents=True)
            runtime.write_bytes(b'0')
            active = set()

            @contextlib.contextmanager
            def lock(path):
                Path(path).touch()
                active.add(path)
                try:
                    yield
                finally:
                    active.remove(path)

            def locked(path):
                self.assertIn(path, active)
                return 33

            def backup(client, rows):
                self.assertIn(runtime, active)
                control = len(active) == 2
                rows[0].set('fail' if control else 'pass',
                            'HTTP 422: failed (app_backup_failed)' if control else '')
                rows[1].set('incomplete' if control else 'pass')

            with mock.patch.object(hold, 'hold', lock), mock.patch.object(hold, 'locked', locked), \
                    mock.patch.object(hold.core, 'run_backup', backup):
                receipt = hold.run(object(), folder)
            self.assertTrue(hold.qualifies(receipt))
            self.assertEqual(active, set())
            self.assertFalse((folder / 'f19-user-file-control').exists())
            broken = copy.deepcopy(receipt)
            broken[0]['rows'][0]['status'] = 'fail'
            self.assertFalse(hold.qualifies(broken), 'broken baseline must not qualify a control')
            broken = copy.deepcopy(receipt)
            broken[1]['rows'][0]['reason'] = 'HTTP 422: unrelated error'
            self.assertFalse(hold.qualifies(broken))
            broken = copy.deepcopy(receipt)
            broken[2]['readAfter'] = None
            self.assertFalse(hold.qualifies(broken))

    def test_readable_file_cannot_be_called_a_live_hold(self):
        with mock.patch.object(hold, 'read_first_byte'):
            with self.assertRaisesRegex(AssertionError, 'did not observe'):
                hold.locked(Path('file'))

    def test_other_read_errors_are_not_lock_proof(self):
        error = OSError('access denied')
        error.winerror = 5
        with mock.patch.object(hold, 'read_first_byte', side_effect=error):
            with self.assertRaises(OSError):
                hold.locked(Path('file'))

    def test_native_lock_is_released_after_failure(self):
        native = mock.Mock(LK_NBLCK=1, LK_UNLCK=0)
        with tempfile.TemporaryDirectory() as d, mock.patch.dict('sys.modules', {'msvcrt': native}):
            with self.assertRaisesRegex(RuntimeError, 'backup'):
                with hold.hold(Path(d) / 'host.lock'):
                    raise RuntimeError('backup')
            self.assertEqual([c.args[1:] for c in native.locking.call_args_list], [(1, 1), (0, 1)])


if __name__ == '__main__':
    unittest.main()
