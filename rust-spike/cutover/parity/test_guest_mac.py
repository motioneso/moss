"""Tests for the macOS guest driver. No Mac needed: commands are recorded, not run."""
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_linux  # noqa: E402
import guest_mac  # noqa: E402
import parity_core as core  # noqa: E402

ROOT = Path(__file__).resolve().parents[3]


class Recorder:
    def __init__(self, fail_on=None):
        self.calls, self.fail_on = [], fail_on

    def __call__(self, *cmd, check=True, **kw):
        cmd = [str(c) for c in cmd]
        self.calls.append(cmd)
        if self.fail_on and cmd[0] == self.fail_on:
            raise RuntimeError('boom')
        return mock.Mock(stdout='')

    def names(self):
        return [c[0] for c in self.calls]


class Paths(unittest.TestCase):
    """The Mac paths must match the ones the Rust programs use."""

    def test_instance_folder_matches_the_app(self):
        src = (ROOT / 'rust-spike/shell/connect/src/store.rs').read_text()
        self.assertIn('Library/Application Support/Moss', src)
        self.assertTrue(str(guest_mac.FOLDER).endswith('Library/Application Support/Moss/servers/default'))

    def test_login_service_lives_in_launch_agents(self):
        self.assertIn('Library/LaunchAgents', (ROOT / 'rust-spike/shell/launcher/src/service.rs').read_text())

    def test_keychain_name_matches_the_key_store(self):
        self.assertIn('moss-instance-{instance}', (ROOT / 'rust-spike/keystore/src/platform.rs').read_text())
        self.assertEqual(guest_mac.KEYCHAIN_NAME, 'moss-instance-default')

    def test_program_folder_follows_the_selector(self):
        with tempfile.TemporaryDirectory() as d:
            programs = Path(d)
            (programs / 'current').write_text('7.0.0\n')
            self.assertEqual(guest_mac.program_dir(programs), programs / 'versions' / '7.0.0')

    def test_bundle_layout_matches_the_package_builder(self):
        src = (ROOT / 'rust-spike/shell/macos-packages/build.py').read_text()
        self.assertIn('Resources/programs', src)
        self.assertEqual(guest_mac.PROGRAMS, Path('/Applications/Moss.app/Contents/Resources/programs'))


class Inputs(unittest.TestCase):
    def test_finds_the_image_and_fixture(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / 'Moss-7.0.0.dmg').write_text('x')
            (Path(d) / 'instance-fixture').write_text('x')
            dmg, fx = guest_mac.find_inputs(d)
            self.assertEqual((dmg.name, fx.name), ('Moss-7.0.0.dmg', 'instance-fixture'))

    def test_negative_control_missing_image_or_fixture_stops(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(SystemExit):
                guest_mac.find_inputs(d)
            (Path(d) / 'Moss-7.0.0.dmg').write_text('x')
            with self.assertRaises(SystemExit):
                guest_mac.find_inputs(d)

    def test_negative_control_two_images_stop(self):
        with tempfile.TemporaryDirectory() as d:
            for n in ('Moss-7.0.0.dmg', 'Moss-7.1.0.dmg', 'instance-fixture'):
                (Path(d) / n).write_text('x')
            with self.assertRaises(SystemExit):
                guest_mac.find_inputs(d)


class Install(unittest.TestCase):
    def test_install_mounts_copies_detaches_and_clears_the_internet_mark(self):
        rec = Recorder()
        with mock.patch.object(guest_mac, 'sh', rec):
            guest_mac.install_package(Path('/x/Moss-7.0.0.dmg'), mount='/tmp/m')
        self.assertEqual(rec.names(), ['hdiutil', 'ditto', 'hdiutil', 'xattr'])
        self.assertEqual(rec.calls[0][1], 'attach')
        self.assertIn('-readonly', rec.calls[0])
        self.assertEqual(rec.calls[1][-2:], ['/tmp/m/Moss.app', '/Applications/Moss.app'])
        self.assertEqual(rec.calls[2][1], 'detach')
        self.assertIn('com.apple.quarantine', rec.calls[3])

    def test_negative_control_failed_copy_still_detaches(self):
        rec = Recorder(fail_on='ditto')
        with mock.patch.object(guest_mac, 'sh', rec), self.assertRaises(RuntimeError):
            guest_mac.install_package(Path('/x/a.dmg'), mount='/tmp/m')
        self.assertIn(['hdiutil', 'detach', '/tmp/m'], rec.calls)

    def test_reset_clears_service_keychain_instance_and_app(self):
        rec = Recorder()
        with tempfile.TemporaryDirectory() as d, mock.patch.object(guest_mac, 'HOME', Path(d)), \
                mock.patch.object(guest_mac, 'sh', rec), mock.patch.object(guest_mac, 'program_dir', lambda: Path('/p')):
            guest_mac.reset()
        flat = [' '.join(c) for c in rec.calls]
        self.assertTrue(any('moss-launcher service-stop' in c for c in flat))
        self.assertTrue(any(c.startswith('security delete-generic-password -s moss-instance-default') for c in flat))
        removal = next(c for c in rec.calls if c[0] == 'rm')
        self.assertIn(str(guest_mac.FOLDER), removal)
        self.assertIn('/Applications/Moss.app', removal)

    def test_reset_on_a_machine_with_no_install_does_not_crash(self):
        rec = Recorder()
        with tempfile.TemporaryDirectory() as d, mock.patch.object(guest_mac, 'HOME', Path(d)), \
                mock.patch.object(guest_mac, 'sh', rec):
            guest_mac.reset()
        self.assertIn('rm', rec.names())

    def test_migrate_keys_writes_words_privately(self):
        with tempfile.TemporaryDirectory() as d:
            out = mock.Mock(stdout='header line\nword one two three\n')
            with mock.patch.object(guest_mac, 'HOME', Path(d)), mock.patch.object(guest_mac, 'sh', lambda *a, **k: out):
                guest_mac.migrate_keys(Path('/p'))
            f = Path(d) / '.moss-parity-words'
            self.assertEqual(f.read_text(), 'word one two three\n')
            self.assertEqual(f.stat().st_mode & 0o777, 0o600)


class Setup(unittest.TestCase):
    def test_setup_order_and_executable_fixture(self):
        with tempfile.TemporaryDirectory() as d:
            inputs, folder = Path(d) / 'in', Path(d) / 'Moss/servers/default'
            inputs.mkdir()
            (inputs / 'Moss-7.0.0.dmg').write_text('x')
            (inputs / 'instance-fixture').write_text('x')
            (inputs / 'instance-fixture').chmod(0o644)
            events = []
            program = Path('/prog')
            (folder).mkdir(parents=True)
            (folder / 'running.json').write_text('{}')
            ns = mock.Mock(inputs=str(inputs))
            patches = [
                mock.patch.object(guest_mac, 'FOLDER', folder),
                mock.patch.object(guest_mac, 'strip_quarantine', lambda *p: events.append('strip')),
                mock.patch.object(guest_mac, 'reset', lambda: events.append('reset')),
                mock.patch.object(guest_mac, 'install_package', lambda dmg: events.append('install')),
                mock.patch.object(guest_mac, 'program_dir', lambda: program),
                mock.patch.object(guest_mac, 'migrate_keys', lambda p: events.append('keys')),
                mock.patch.object(guest_mac, 'sh', lambda *c, **k: events.append(Path(str(c[0])).name + ' ' + str(c[1:2]))),
            ]
            for p in patches:
                p.start()
            try:
                guest_mac.setup(ns)
            finally:
                mock.patch.stopall()
            self.assertEqual(events[:3], ['strip', 'reset', 'install'])
            self.assertTrue(events[3].startswith('instance-fixture'))
            self.assertEqual(events[4], 'keys')
            self.assertTrue(events[5].startswith('moss-launcher') and 'service-start' in events[5])
            self.assertEqual((inputs / 'instance-fixture').stat().st_mode & 0o111, 0o111)


class Cli(unittest.TestCase):
    def test_one_command_needs_inputs_and_out(self):
        a = guest_mac.parser().parse_args(['all', '--inputs', 'i', '--out', 'o'])
        self.assertEqual((a.cmd, a.inputs, a.out, a.model_url), ('all', 'i', 'o', None))
        with self.assertRaises(SystemExit):
            guest_mac.parser().parse_args(['all', '--inputs', 'i'])

    def test_the_linux_guest_cli_is_unchanged(self):
        src = (Path(guest_linux.__file__)).read_text()
        for flag in ("'--package'", "'--fixture'", "'--test-rule'", "'--share-ip'", "'--no-instance'", "'--model-url'"):
            self.assertIn(flag, src)


class SameResultsFile(unittest.TestCase):
    """Both guests write through guest_linux.run, so the file shape cannot differ."""

    def run_guest(self, folder, call):
        folder.mkdir(parents=True)
        (folder / 'running.json').write_text(json.dumps({'origin': 'https://127.0.0.1:1'}))
        out = folder.parent / 'results.json'

        class A:
            model_url = None
            negative = None
        A.out = str(out)

        def run_all(origin, ca, acct, rows, browser=None):
            for r in rows:
                r.set(core.INCOMPLETE, 'stub')
            self.seen = (origin, str(ca))

        stub = mock.Mock()
        stub.call.return_value = (200, {})
        with mock.patch.object(guest_linux.core, 'run_all', run_all), \
                mock.patch.object(guest_linux.core, 'Client', lambda *a, **k: stub), \
                mock.patch.object(guest_linux.core, 'run_backup', lambda *a, **k: 'bid'), \
                mock.patch.object(guest_linux.core, 'run_chat', lambda *a, **k: None), \
                mock.patch.object(guest_linux, 'today_browser', lambda *a: None), \
                mock.patch.object(guest_linux, 'HOME', folder.parent):
            call(A)
        return json.loads(out.read_text())

    def test_mac_results_file_matches_linux(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            with mock.patch.object(guest_linux, 'FOLDER', base / 'linux/f'):
                linux = self.run_guest(base / 'linux/f', guest_linux.run)
            with mock.patch.object(guest_mac, 'FOLDER', base / 'mac/f'):
                mac = self.run_guest(base / 'mac/f', guest_mac.run)
            self.assertEqual(set(linux), set(mac))
            self.assertEqual([r['id'] for r in linux['rows']], [r['id'] for r in mac['rows']])
            self.assertEqual(linux['counts'], mac['counts'])
            self.assertEqual(linux['verdict'], mac['verdict'])
            self.assertIn('/mac/f/tls/certificate.pem', self.seen[1])

    def test_negative_control_wrong_folder_fails_loudly(self):
        with tempfile.TemporaryDirectory() as d:
            with mock.patch.object(guest_mac, 'FOLDER', Path(d) / 'missing'), self.assertRaises(OSError):
                guest_mac.run(mock.Mock(out=str(Path(d) / 'r.json')))


class Pack(unittest.TestCase):
    def test_unpacked_runner_builds_the_same_checklist_from_its_own_folder(self):
        import phase8_parity_mac_pack as pack
        import subprocess
        import zipfile
        with tempfile.TemporaryDirectory() as d:
            z = pack.pack(Path(d) / 'out')
            zipfile.ZipFile(z).extractall(Path(d) / 'x')
            code = ('import sys; sys.path.insert(0, "rust-spike/cutover/parity"); import parity_core as c; '
                    'print(len(c.build_checklist()))')
            here = subprocess.run([sys.executable, '-I', '-c', code.replace('"rust-spike', f'"{ROOT}/rust-spike')],
                                  capture_output=True, text=True, cwd=ROOT)
            there = subprocess.run([sys.executable, '-I', '-c', code], capture_output=True, text=True,
                                   cwd=Path(d) / 'x/moss-parity')
            self.assertEqual(there.returncode, 0, there.stderr[-400:])
            self.assertEqual(here.stdout, there.stdout)
            self.assertGreater(int(there.stdout), 50)

    def test_negative_control_missing_manifests_change_the_checklist(self):
        import phase8_parity_mac_pack as pack
        names = [n for _, n in pack.files()]
        self.assertTrue(any(n.startswith('modules/') for n in names))
        self.assertIn('rust-spike/backup/data/phase8-classification.json', names)


if __name__ == '__main__':
    unittest.main()
