"""Host checks of real stage copying; no native compilation or installer claims."""
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest import mock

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

    def test_paired_record_and_release_installer_mutation_refusal(self):
        for mutate in (False, True):
            with self.subTest(mutate=mutate), tempfile.TemporaryDirectory() as name:
                root = Path(name)
                fake_stage(root)
                (root / 'out').mkdir()
                release = root / 'out/Moss-7.0.0-setup.exe'
                release.write_bytes(b'release installer')
                (root / 'debug').mkdir()
                (root / 'debug/moss-server.exe').write_bytes(b'debug server')

                def compile_fixture(argv, check):
                    if '--version' in argv:
                        out = root / 'debug-out'
                        out.mkdir()
                        (out / 'Moss-7.0.0-debug-setup.exe').write_bytes(b'debug installer')
                        if mutate:
                            release.write_bytes(b'changed release')

                with mock.patch.dict(os.environ, {'CARGO_TARGET_DIR': str(root),
                                                 'GITHUB_SHA': 'same-commit', 'GITHUB_RUN_ID': '42'}), \
                        mock.patch.object(DEBUG.sys, 'argv', ['debug-package.py', '--work', str(root), '--version', '7.0.0']), \
                        mock.patch.object(DEBUG.subprocess, 'run', side_effect=compile_fixture):
                    if mutate:
                        with self.assertRaisesRegex(ValueError, 'changed the release installer'):
                            DEBUG.main()
                        self.assertFalse((root / 'debug-out/paired-build.json').exists())
                    else:
                        DEBUG.main()
                        record = json.loads((root / 'debug-out/paired-build.json').read_text())
                        self.assertEqual(record['commit'], 'same-commit')
                        self.assertEqual(record['releaseRunId'], record['debugRunId'])
                        self.assertEqual(record['releaseSha256Before'], record['releaseSha256After'])


if __name__ == '__main__':
    unittest.main()
