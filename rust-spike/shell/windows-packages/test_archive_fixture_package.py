"""Real ZIP inventory and provenance controls for the fixture-only archive."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

from test_windows_packages import fake_stage

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location('archive_fixture', HERE / 'archive-fixture.py')
ARCHIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ARCHIVE)


class FixtureArchive(unittest.TestCase):
    def test_real_archive_is_complete_and_excludes_machine_uninstaller_records(self):
        with tempfile.TemporaryDirectory() as name:
            work = Path(name)
            stage = fake_stage(work)
            root = ARCHIVE.DEBUG.BUILD.layout(work / 'layout', stage, ARCHIVE.VERSION)
            (root / 'unins000.dat').write_text('machine-specific record')
            pair = {'debugServerSha256': ARCHIVE.DEBUG.sha256(stage / 'moss-server.exe')}
            archive, count = ARCHIVE.archive_payload(root, pair, work / 'out')
            with zipfile.ZipFile(archive) as zipped:
                self.assertNotIn('unins000.dat', zipped.namelist())
                self.assertEqual(zipped.read('current').decode().strip(), ARCHIVE.VERSION)
                zipped.extractall(work / 'unpacked')
            validated = ARCHIVE.DEBUG.BUILD.validate(work / 'unpacked/versions' / ARCHIVE.VERSION)
            self.assertEqual(count, len(validated['files']))
            with self.assertRaisesRegex(ValueError, 'Installed debug server changed'):
                ARCHIVE.archive_payload(root, {'debugServerSha256': '0' * 64}, work / 'wrong-server')
            original = (root / 'moss-launcher.exe').read_bytes()
            (root / 'moss-launcher.exe').write_bytes(b'wrong stable launcher')
            with self.assertRaisesRegex(ValueError, 'Stable launcher or runtime library changed'):
                ARCHIVE.archive_payload(root, pair, work / 'wrong-launcher')
            (root / 'moss-launcher.exe').write_bytes(original)
            # The very same archive predicate refuses a changed real payload file.
            (root / 'versions' / ARCHIVE.VERSION / 'moss-runner.exe').write_bytes(b'wrong worker')
            with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                ARCHIVE.archive_payload(root, pair, work / 'wrong')
            self.assertFalse((work / 'wrong').exists())

    def test_pair_rejects_wrong_source_run_commit_and_installer_bytes(self):
        with tempfile.TemporaryDirectory() as name:
            work = Path(name)
            release, fixtures = work / 'release', work / 'fixtures'
            release.mkdir()
            fixtures.mkdir()
            normal = release / 'Moss-7.0.0-setup.exe'
            debug = fixtures / 'Moss-7.0.0-debug-setup.exe'
            normal.write_bytes(b'original release')
            debug.write_bytes(b'original debug')
            pair = {'commit': 'a' * 40, 'releaseRunId': '42', 'debugRunId': '42',
                    'target': 'x86_64-pc-windows-msvc', 'profile': 'dev', 'features': ['fixture-web'],
                    'releaseSha256Before': ARCHIVE.DEBUG.sha256(normal),
                    'releaseSha256After': ARCHIVE.DEBUG.sha256(normal),
                    'debugSha256': ARCHIVE.DEBUG.sha256(debug)}
            (fixtures / 'paired-build.json').write_text(json.dumps(pair))
            self.assertEqual(ARCHIVE.verify_pair(release, fixtures, 'a' * 40, '42'), pair)
            for commit, run in [('b' * 40, '42'), ('a' * 40, '43')]:
                with self.assertRaisesRegex(ValueError, 'provenance'):
                    ARCHIVE.verify_pair(release, fixtures, commit, run)
            debug.write_bytes(b'changed debug')
            with self.assertRaisesRegex(ValueError, 'Debug installer changed'):
                ARCHIVE.verify_pair(release, fixtures, 'a' * 40, '42')
            debug.write_bytes(b'original debug')
            normal.write_bytes(b'changed release')
            with self.assertRaisesRegex(ValueError, 'Release installer changed'):
                ARCHIVE.verify_pair(release, fixtures, 'a' * 40, '42')


if __name__ == '__main__':
    unittest.main()
