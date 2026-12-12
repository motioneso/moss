"""Host checks of real stage copying; no native compilation or installer claims."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

from test_windows_packages import fake_stage

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location('debug_package', HERE / 'debug-package.py')
DEBUG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DEBUG)


class DebugPackage(unittest.TestCase):
    def test_debug_stage_changes_only_server_and_keeps_release_bytes(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            source = fake_stage(root)
            before = {p.relative_to(source): p.read_bytes() for p in source.rglob('*') if p.is_file()}
            server = root / 'debug-server.exe'
            server.write_bytes(b'MZfixture-enabled-server')
            copied = DEBUG.prepare(root, server)
            after = {p.relative_to(source): p.read_bytes() for p in source.rglob('*') if p.is_file()}
            self.assertEqual(before, after)
            changed = {p for p, data in before.items() if (copied / p).read_bytes() != data}
            self.assertEqual(changed, {Path('moss-server.exe'), Path('install-manifest.json')})
            manifest = json.loads((copied / 'install-manifest.json').read_text())
            self.assertEqual(manifest['files']['moss-server.exe'], DEBUG.sha256(server))
            DEBUG.BUILD.validate(copied)

    def test_refuses_release_server_as_debug_and_corrupt_release_stage(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            source = fake_stage(root)
            with self.assertRaisesRegex(ValueError, 'must differ'):
                DEBUG.prepare(root, source / 'moss-server.exe')
            (source / 'moss-server.exe').write_bytes(b'bad inventory')
            with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                DEBUG.prepare(root, source / 'moss-server.exe')


if __name__ == '__main__':
    unittest.main()
