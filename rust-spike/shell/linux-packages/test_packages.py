"""Artifact boundaries and installer policy, not graphical installation proof."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location('moss_package_' + name, HERE / (name + '.py'))
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


class PackageInputs(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.staged = self.root / 'stage'
        self.staged.mkdir()
        self.builder = load('build')
        self.names = ('moss-app', 'moss-server', 'moss-db', 'moss-launcher', 'web/index.html')
        for name in self.names:
            file = self.staged / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(b'fixture program, not a real application')
        self.inventory()

    def inventory(self):
        self.files = {name: hashlib.sha256((self.staged / name).read_bytes()).hexdigest()
                      for name in self.names}
        (self.staged / 'install-manifest.json').write_text(json.dumps({'format': 1, 'signed': False, 'files': self.files}))

    def test_payload_copies_only_inventoried_programs(self):
        (self.staged / 'user-data').write_text('synthetic data that must not enter the package')
        package = self.root / 'package'
        self.builder.layout(package, self.staged, '7.0.0')
        seed = package / 'usr/lib/moss-launcher/seed/7.0.0'
        self.assertFalse((seed / 'user-data').exists())
        self.assertEqual((seed / 'moss-server').read_bytes(), (self.staged / 'moss-server').read_bytes())
        self.assertTrue((package / 'usr/share/polkit-1/actions/org.moss.package-install.policy').is_file())
        self.assertIn('Exec=moss\n', (package / 'usr/share/applications/moss.desktop').read_text())

    def test_changed_release_input_refuses_before_packaging(self):
        (self.staged / 'moss-server').write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'digest mismatch'):
            self.builder.layout(self.root / 'package', self.staged, '7.0.0')
        self.assertFalse((self.root / 'package').exists())

    def test_inventory_cannot_escape_the_release(self):
        manifest = {'format': 1, 'files': self.files | {'../outside': 'bad'}}
        (self.staged / 'install-manifest.json').write_text(json.dumps(manifest))
        with self.assertRaisesRegex(ValueError, 'leaves'):
            self.builder.validate(self.staged)

    def test_appimage_rejects_a_different_runtime(self):
        runtime = self.root / 'runtime'
        runtime.write_bytes(b'changed upstream executable')
        with self.assertRaisesRegex(ValueError, 'digest mismatch'):
            self.builder.appimage(self.root, self.root, '7.0.0', runtime, '0' * 64, self.root)

    @unittest.skipUnless(sys.platform == 'linux', 'Disposable Linux lifecycle account')
    def test_lifecycle_account_does_not_inherit_runner_settings(self):
        lifecycle = load('ci-lifecycle')
        account = lifecycle.Account.__new__(lifecycle.Account)
        account.name = 'fixture'
        account.env = [f'HOME={self.root}']
        probe = [sys.executable, '-c',
                 "import os; assert os.environ['HOME'] == " + repr(str(self.root)) +
                 "; assert 'XDG_CONFIG_HOME' not in os.environ; assert 'XDG_DATA_HOME' not in os.environ"]
        # Exercise the real env command without runuser or creating an OS account.
        with mock.patch.dict(os.environ, {'XDG_CONFIG_HOME': '/runner/config',
                                         'XDG_DATA_HOME': '/runner/data'}):
            result = subprocess.run(account.args(probe)[4:], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    @unittest.skipUnless(sys.platform == 'linux', 'Linux bootstrap')
    def test_first_launch_creates_data_root_in_a_fresh_profile(self):
        package = self.root / 'package'
        self.builder.layout(package, self.staged, '7.0.0')
        bootstrap = load('bootstrap').module('fresh_profile_bootstrap',
                                             package / 'usr/lib/moss-launcher/bootstrap.py')
        for xdg in ('', str(self.root / 'custom/missing/share')):
            with self.subTest(xdg=xdg):
                home = self.root / ('default-home' if not xdg else 'xdg-home')
                home.mkdir()
                data = Path(xdg or home / '.local/share') / 'moss'
                with mock.patch.dict(os.environ, {'HOME': str(home), 'XDG_DATA_HOME': xdg}), \
                        mock.patch.object(sys, 'argv', ['moss']), \
                        mock.patch.object(os, 'geteuid', return_value=1000), \
                        mock.patch.object(os, 'execv') as execute:
                    bootstrap.main()
                execute.assert_called_once()
                self.assertTrue(data.is_dir(), 'fresh profile must reach the one-window lock')

    @unittest.skipUnless(sys.platform == 'linux', 'Linux bootstrap')
    def test_package_reinstall_preserves_updater_selection(self):
        bootstrap = load('bootstrap')
        package = self.root / 'package'
        self.builder.layout(package, self.staged, '7.0.0')
        source = package / 'usr/lib/moss-launcher'
        programs = self.root / 'programs'
        bootstrap.seed(programs, source)
        (programs / 'versions/7.1.0').mkdir()
        (programs / 'current').write_text('7.1.0\n')
        bootstrap.seed(programs, source)
        self.assertEqual((programs / 'current').read_text(), '7.1.0\n')
        self.assertTrue((programs / 'versions/7.0.0/moss-server').is_file())

    @unittest.skipUnless(sys.platform == 'linux' and os.getuid() != 0, 'ordinary Linux owner')
    def test_changed_later_version_leaves_every_version_and_selector_intact(self):
        bootstrap = load('bootstrap')
        package = self.root / 'package'
        self.builder.layout(package, self.staged, '7.0.0')
        programs = self.root / 'programs'
        bootstrap.seed(programs, package / 'usr/lib/moss-launcher')
        old = programs / 'versions/7.0.0'
        later = programs / 'versions/7.1.0'
        shutil.copytree(old, later)
        (later / 'moss-server').write_bytes(b'changed synthetic later version')
        (programs / 'current').write_text('7.1.0\n')
        before = {str(p.relative_to(programs)): p.read_bytes()
                  for p in programs.rglob('*') if p.is_file()}
        with mock.patch.object(bootstrap, 'programs', return_value=programs), mock.patch.object(
                bootstrap, 'HERE', package / 'usr/lib/moss-launcher'):
            with self.assertRaisesRegex(ValueError, 'Install file changed'):
                bootstrap.remove_programs()
        after = {str(p.relative_to(programs)): p.read_bytes()
                 for p in programs.rglob('*') if p.is_file()}
        self.assertEqual(before, after, 'preflight must precede removal of any version')


@unittest.skipUnless(sys.platform == 'linux', 'Linux firewalld installer')
class FirewallInstaller(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.folder = self.root / 'instance with unicode é'
        self.folder.mkdir()
        self.services = self.root / 'services'
        self.services.mkdir()
        self.calls = []
        self.firewall = load('firewalld_install')

    def fake_command(self, args):
        self.calls.append(args)
        if '--get-default-zone' in args:
            return 'public'
        if '--get-ports' in args:
            raise RuntimeError('--get-ports requires the permanent service configuration API')
        if any(a.startswith('--info-service=') for a in args):
            return self.firewall.service_name(self.folder) + '\n  ports: 5199/tcp\n  protocols:\n'
        if '--list-services' in args:
            return self.firewall.service_name(self.folder)
        return ''

    def provision(self):
        return self.firewall.provision(self.folder, 5199, self.services, self.fake_command)

    def test_install_loads_once_without_assigning_and_reinstall_keeps_token(self):
        receipt = self.provision()
        self.assertEqual(receipt['service'], 'moss-instance-with-unicode--')
        self.assertEqual(self.calls.count(['firewall-cmd', '--reload']), 1)
        self.assertFalse(any('--add-service=' in str(a) for call in self.calls for a in call))
        self.assertEqual((self.services / (receipt['service'] + '.xml')).read_text(), self.firewall.xml(receipt))
        self.calls.clear()
        self.assertEqual(receipt, self.provision())
        self.assertFalse(any('--get-default-zone' in call for call in self.calls))

    def test_install_refuses_a_missing_or_different_live_port(self):
        for ports in ('', '5200/tcp', '5199/tcp 5200/tcp'):
            with self.subTest(ports=ports):
                def wrong_port(args):
                    if any(a.startswith('--info-service=') for a in args):
                        return self.firewall.service_name(self.folder) + '\n  ports: ' + ports + '\n'
                    return self.fake_command(args)

                with self.assertRaisesRegex(RuntimeError, 'not loaded'):
                    self.firewall.provision(self.folder, 5199, self.services, wrong_port)

    def test_foreign_definition_is_not_overwritten(self):
        definition = self.services / (self.firewall.service_name(self.folder) + '.xml')
        original = '<service><description>foreign synthetic marker</description></service>\n'
        definition.write_text(original)
        with self.assertRaisesRegex(ValueError, 'foreign'):
            self.provision()
        self.assertEqual(definition.read_text(), original)
        self.assertFalse((self.folder / 'firewalld-service.json').exists())
        self.assertNotIn(['firewall-cmd', '--reload'], self.calls)

    def test_uninstall_closes_both_assignments_before_definition_without_reload(self):
        receipt = self.provision()
        self.calls.clear()
        self.firewall.remove_definition(receipt, self.services, self.fake_command)
        deletes = [c for c in self.calls if any(a.startswith('--remove-service=') for a in c)]
        self.assertEqual(len(deletes), 2)
        self.assertIn('--permanent', deletes[1])
        self.assertNotIn(['firewall-cmd', '--reload'], self.calls)
        self.assertFalse((self.services / (receipt['service'] + '.xml')).exists())

    def test_changed_definition_refuses_uninstall(self):
        receipt = self.provision()
        definition = self.services / (receipt['service'] + '.xml')
        definition.write_text(self.firewall.xml(receipt).replace(str(receipt['port']), '5200'))
        self.calls.clear()
        with self.assertRaisesRegex(ValueError, 'changed'):
            self.firewall.remove_definition(receipt, self.services, self.fake_command)
        self.assertEqual(self.calls, [])


if __name__ == '__main__':
    unittest.main()
