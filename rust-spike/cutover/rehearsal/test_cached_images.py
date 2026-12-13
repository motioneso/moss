"""A sealed rehearsal must use preloaded fixture images, never attempt a pull."""
import importlib.util
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SOURCE = Path(__file__).resolve().parents[2] / 'backup/tools/phase7_docker_export.py'
spec = importlib.util.spec_from_file_location('rehearsal_docker_export', SOURCE)
exporter = importlib.util.module_from_spec(spec)
spec.loader.exec_module(exporter)


class ImagesReady(Exception):
    pass


class CachedImagesTest(unittest.TestCase):
    def run_setup(self, offline, missing=False):
        calls = []

        def command(args, **kwargs):
            calls.append(args)
            if args[:2] == ['devports', 'claim']:
                output = b'5200'
            elif args[:3] == ['docker', 'image', 'inspect']:
                if missing:
                    raise RuntimeError('cached fixture image is missing')
                output = b'sha256:fixture'
            elif args[:2] == ['docker', 'run'] and args[-2:] == ['-c', 'id -u; id -g']:
                output = b'1000\n1000\n'
            else:
                output = b''
            return subprocess.CompletedProcess(args, 0, output, b'')

        with tempfile.TemporaryDirectory() as tmp, \
                patch.dict(os.environ, {'PHASE7_DOCKER_OFFLINE': offline}), \
                patch.object(exporter, 'command', side_effect=command), \
                patch.object(exporter.shutil, 'which', return_value='/fixture/devports'), \
                patch.object(exporter.Stack, 'compose', side_effect=ImagesReady):
            stack = exporter.Stack(Path(tmp))
            with self.assertRaises(RuntimeError if missing else ImagesReady):
                stack.setup()
        return calls

    def test_offline_checks_both_cached_images_without_pulling(self):
        calls = self.run_setup('1')
        self.assertFalse(any(c[:2] == ['docker', 'pull'] for c in calls))
        self.assertEqual(sum(c[:3] == ['docker', 'image', 'inspect'] for c in calls), 2)
        self.assertTrue(all('--pull=never' in c for c in calls if c[:2] == ['docker', 'run']))

    def test_missing_cached_image_fails_without_network_fallback(self):
        calls = self.run_setup('1', missing=True)
        self.assertFalse(any(c[:2] == ['docker', 'pull'] for c in calls))

    def test_default_mode_still_pulls_both_images(self):
        calls = self.run_setup('0')
        self.assertEqual(sum(c[:2] == ['docker', 'pull'] for c in calls), 2)


if __name__ == '__main__':
    unittest.main()
