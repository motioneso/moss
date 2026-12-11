"""Artifact boundaries and installer policy, not graphical installation proof."""
import hashlib
import importlib.util
import functools
import json
import os
from pathlib import Path
from types import SimpleNamespace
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
        self.names = ('moss-app', 'moss-server', 'moss-db', 'moss-launcher', 'moss-update',
                      'moss-runner', 'moss-tool-gateway', 'moss-confine', 'web/index.html')
        for name in self.names:
            file = self.staged / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(b'fixture program, not a real application')
        self.inventory()

    def inventory(self):
        self.files = {name: hashlib.sha256((self.staged / name).read_bytes()).hexdigest()
                      for name in self.names}
        (self.staged / 'install-manifest.json').write_text(json.dumps({'format': 1, 'signed': False, 'files': self.files}))

    @unittest.skipUnless(sys.platform == 'linux' and os.getuid() != 0, 'Linux ordinary-owner removal')
    def test_removal_stops_own_notifier_but_keeps_window_and_foreign_notifier(self):
        bootstrap = load('bootstrap')
        programs = self.root / 'programs'
        version = programs / 'versions/7.0.0'
        version.mkdir(parents=True)
        executable = version / 'moss-app'
        shutil.copy2('/bin/sh', executable)
        (version / 'install-manifest.json').write_text(json.dumps({
            'format': 1, 'files': {'moss-app': hashlib.sha256(executable.read_bytes()).hexdigest()}}))
        (programs / 'current').write_text('7.0.0')
        for name in ('notifier', 'window'):
            (self.root / name).write_text('printf "ready\\n"\nread line\n')

        def spawn(binary, role):
            child = subprocess.Popen([str(binary), role, 'run'], cwd=self.root,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE)
            self.addCleanup(lambda: child.poll() is None and child.kill())
            self.addCleanup(child.stdin.close)
            self.addCleanup(child.stdout.close)
            self.assertEqual(child.stdout.readline(), b'ready\n')
            return child

        notifier = spawn(executable, 'notifier')
        window = spawn(executable, 'window')
        foreign_binary = self.root / 'foreign/moss-app'
        foreign_binary.parent.mkdir()
        shutil.copy2('/bin/sh', foreign_binary)
        foreign = spawn(foreign_binary, 'notifier')
        with mock.patch.object(bootstrap, 'programs', return_value=programs), \
                mock.patch.object(bootstrap, 'HERE', HERE.parent / 'tools'):
            with self.assertRaisesRegex(RuntimeError, 'Quit the Moss window'):
                bootstrap.remove_programs()
            self.assertIsNotNone(notifier.poll(), 'The background notifier must stop before the live-window guard')
            self.assertIsNone(window.poll())
            self.assertIsNone(foreign.poll(), 'A foreign installation notifier must keep running')
            self.assertTrue(executable.exists())
            window.terminate()
            window.wait(timeout=5)
            bootstrap.remove_programs()
        self.assertFalse(executable.exists())
        self.assertIsNone(foreign.poll())
        foreign.terminate()
        foreign.wait(timeout=5)

    def test_payload_copies_only_inventoried_programs(self):
        (self.staged / 'user-data').write_text('synthetic data that must not enter the package')
        package = self.root / 'package'
        self.builder.layout(package, self.staged, '7.0.0')
        seed = package / 'usr/lib/moss-launcher/seed/7.0.0'
        self.assertFalse((seed / 'user-data').exists())
        self.assertEqual((seed / 'moss-server').read_bytes(), (self.staged / 'moss-server').read_bytes())
        self.assertTrue((package / 'usr/share/polkit-1/actions/org.moss.package-install.policy').is_file())
        self.assertIn('Exec=moss\n', (package / 'usr/share/applications/moss.desktop').read_text())

    def test_release_without_updater_refuses_before_packaging(self):
        (self.staged / 'moss-update').unlink()
        self.names = tuple(name for name in self.names if name != 'moss-update')
        self.inventory()
        with self.assertRaisesRegex(ValueError, 'Missing staged program: moss-update'):
            self.builder.layout(self.root / 'package', self.staged, '7.0.0')
        self.assertFalse((self.root / 'package').exists())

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

    @unittest.skipUnless(sys.platform == 'linux' and shutil.which('systemctl'), 'Linux user units')
    def test_logged_out_removal_disables_unit_without_a_user_bus(self):
        self.assert_offline_removal(False)

    @unittest.skipUnless(sys.platform == 'linux' and shutil.which('systemctl'), 'Linux user units')
    def test_reused_uid_removal_does_not_contact_the_replacement_bus(self):
        self.assert_offline_removal(True)

    def assert_offline_removal(self, replacement_bus):
        bootstrap = load('bootstrap')
        firewall = load('firewalld_install')
        helpers = self.root / 'helpers'
        helpers.mkdir()
        shutil.copy2(HERE / 'firewalld_install.py', helpers)
        shutil.copy2(HERE.parent / 'tools/uninstall.py', helpers)
        folder = self.root / 'data/servers/default'
        folder.mkdir(parents=True)
        config = self.root / 'config'
        unit = config / 'systemd/user' / firewall.unit_name(folder)
        unit.parent.mkdir(parents=True)
        unit.write_text('[Unit]\nDescription=Package fixture\n[Service]\nExecStart=/bin/true\n'
                        '[Install]\nWantedBy=default.target\n')
        link = unit.parent / 'default.target.wants' / unit.name
        link.parent.mkdir()
        link.symlink_to(unit)
        programs = self.root / 'programs'
        programs.mkdir()
        launcher = programs / 'moss-launcher'
        launcher.write_text('#!/bin/sh\nexec systemctl --user stop ' + unit.name + '\n')
        launcher.chmod(0o755)
        marker = folder / 'synthetic-retained-data'
        marker.write_text('fixture')
        env = {'XDG_CONFIG_HOME': str(config), 'XDG_RUNTIME_DIR': str(self.root / 'no-session'),
               'DBUS_SESSION_BUS_ADDRESS': 'unix:path=' + str(self.root / 'no-session/bus')}
        if replacement_bus:
            runtime = self.root / 'no-session'
            runtime.mkdir()
            (runtime / 'bus').touch()
        if not replacement_bus:
            self.assertFalse(bootstrap.user_manager_answers(self.root / 'no-session'))
        # Isolated login files and a real process: no account, bus or service is created.
        # A replacement account's manager answers on its bus; removal must still not use it.
        with mock.patch.dict(os.environ, env), \
                mock.patch.object(bootstrap, 'programs', return_value=programs), \
                mock.patch.object(bootstrap, 'user_manager_answers', return_value=replacement_bus), \
                mock.patch.object(bootstrap, 'HERE', helpers):
            sleeper = programs / 'sleeper'
            shutil.copy2(shutil.which('sleep'), sleeper)
            process = subprocess.Popen([sleeper, '30'])
            try:
                with self.assertRaisesRegex(RuntimeError, 'still running without'):
                    bootstrap.user_remove(folder, offline=replacement_bus)
                self.assertTrue(unit.exists())
                self.assertTrue(link.is_symlink())
            finally:
                process.terminate()
                process.wait(timeout=10)
            link.unlink()
            foreign = unit.parent / 'foreign.service'
            foreign.write_text('foreign fixture')
            link.symlink_to(foreign)
            with self.assertRaisesRegex(RuntimeError, 'sign-in link changed'):
                bootstrap.user_remove(folder, offline=replacement_bus)
            self.assertTrue(link.is_symlink())
            self.assertEqual(foreign.read_text(), 'foreign fixture')
            link.unlink()
            link.symlink_to(unit)
            bootstrap.user_remove(folder, offline=replacement_bus)
        self.assertFalse(unit.exists())
        self.assertFalse(link.is_symlink(), 'removed service must not start at the next login')
        self.assertTrue((folder / 'service-stopped').is_file())
        self.assertEqual(marker.read_text(), 'fixture')

    @unittest.skipUnless(sys.platform == 'linux', 'Linux bootstrap')
    def test_stale_bus_socket_is_not_a_live_user_manager(self):
        bootstrap = load('bootstrap')
        runtime = self.root / 'stale-session'
        runtime.mkdir()
        (runtime / 'bus').touch()
        with mock.patch.dict(os.environ, {'XDG_RUNTIME_DIR': str(runtime),
                                          'DBUS_SESSION_BUS_ADDRESS': 'unix:path=' + str(runtime / 'bus')}):
            self.assertFalse(bootstrap.user_manager_answers(runtime))

    @unittest.skipUnless(sys.platform == 'linux', 'Linux bootstrap')
    def test_launch_never_asks_for_authorization_and_opens_with_pending_servers(self):
        package = self.root / 'package'
        self.builder.layout(package, self.staged, '7.0.0')
        bootstrap = load('bootstrap').module('pending_bootstrap', package / 'usr/lib/moss-launcher/bootstrap.py')
        home = self.root / 'home'
        servers = home / '.local/share/moss/servers'
        for name, network, marker in (('ready', {'listen': '0.0.0.0:5199'}, {'port': 5199}),
                                      ('restored-elsewhere', {'listen': '0.0.0.0:5200'}, None),
                                      ('malformed', 'not json', None)):
            folder = servers / name
            folder.mkdir(parents=True)
            (folder / 'network.json').write_text(network if isinstance(network, str) else json.dumps(network))
            if marker:
                (folder / 'package-installed.json').write_text(json.dumps(marker))
        with mock.patch.dict(os.environ, {'HOME': str(home), 'XDG_DATA_HOME': ''}), \
                mock.patch.object(sys, 'argv', ['moss']), \
                mock.patch.object(os, 'geteuid', return_value=1000), \
                mock.patch.object(subprocess, 'run') as child, \
                mock.patch.object(os, 'execv') as execute:
            bootstrap.main()
            pending = bootstrap.pending_setup(home / '.local/share/moss')
        child.assert_not_called()
        execute.assert_called_once()
        self.assertEqual([p.name for p in pending], ['malformed', 'restored-elsewhere'])

    @unittest.skipUnless(sys.platform == 'linux', 'Linux package bootstrap')
    def test_setup_failure_reports_a_desktop_notification_without_starting(self):
        bootstrap = load('bootstrap')
        for error in (subprocess.CalledProcessError(126, ['pkexec']), KeyError('listen')):
            with self.subTest(error=type(error).__name__), \
                    mock.patch.object(bootstrap, 'main', side_effect=error), \
                    mock.patch.object(os, 'geteuid', return_value=1000), \
                    mock.patch.object(subprocess, 'run') as notify:
                self.assertEqual(bootstrap.entry(), 1)
                args = notify.call_args.args[0]
                self.assertEqual(args[0], 'gdbus')
                self.assertIn('org.freedesktop.Notifications.Notify', args)
                self.assertIn('Your data is kept.', ' '.join(args))
                self.assertNotIn('firewall', ' '.join(args).lower())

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
        self.uid = self.folder.stat().st_uid

    def fake_command(self, args):
        self.calls.append(args)
        if '--get-default-zone' in args:
            return 'public'
        if '--get-ports' in args:
            raise RuntimeError('--get-ports requires the permanent service configuration API')
        if any(a.startswith('--info-service=') for a in args):
            return self.firewall.service_name(self.folder, self.uid) + '\n  ports: 5199/tcp\n  protocols:\n'
        if '--list-services' in args:
            return self.firewall.service_name(self.folder, self.uid)
        return ''

    def provision(self):
        return self.firewall.provision(self.folder, 5199, self.services, self.fake_command)

    def test_completed_removal_history_does_not_require_the_deleted_account(self):
        registry = self.root / 'registry'
        registry.mkdir()
        history = registry / 'old.json'
        history.write_text(json.dumps({'uid': 12345, 'gid': 12345,
                                       'home': str(self.root / 'deleted-owner'), 'removed': True}))
        before = history.read_bytes()
        with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                mock.patch.object(self.firewall.pwd, 'getpwuid', side_effect=KeyError), \
                mock.patch.object(self.firewall.pwd, 'getpwall', return_value=[]):
            self.firewall.remove_all()
        self.assertEqual(history.read_bytes(), before, 'public reinstall history must remain')

    def test_reused_uid_cleans_both_homes_without_using_the_replacement_bus(self):
        registry = self.root / 'registry'
        registry.mkdir()
        old_home, new_home = self.root / 'old-owner', self.root / 'new-owner'
        current = new_home / '.local/lib/moss/current'
        current.parent.mkdir(parents=True)
        current.write_text('7.0.0\n')
        history = registry / 'active.json'
        history.write_text(json.dumps({'uid': 12345, 'gid': 23456, 'home': str(old_home),
                                       'instance': str(self.folder), 'config': str(old_home / '.config')}))
        replacement = SimpleNamespace(pw_uid=12345, pw_gid=34567, pw_dir=str(new_home))
        with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                mock.patch.object(self.firewall.pwd, 'getpwuid', return_value=replacement), \
                mock.patch.object(self.firewall.pwd, 'getpwall', return_value=[replacement]), \
                mock.patch.object(self.firewall, 'command', return_value='') as cleanup:
            self.firewall.remove_all()
        calls = cleanup.call_args_list
        owner_calls = [call for call in calls if '--offline-user-remove' in call.args[0]]
        self.assertEqual(len(owner_calls), 3, 'old-home stop, rule and finish must avoid the replacement bus')
        for call in owner_calls:
            self.assertIn('HOME=' + str(old_home), call.args[0])
            self.assertEqual(call.kwargs, {'user': 12345, 'group': 23456})
        homes = {arg for call in calls if '--programs-remove' in call.args[0]
                 for arg in call.args[0] if arg.startswith('HOME=')}
        self.assertEqual(homes, {'HOME=' + str(old_home), 'HOME=' + str(new_home)})
        self.assertTrue(json.loads(history.read_text())['removed'])

    def test_install_loads_once_without_assigning_and_reinstall_keeps_token(self):
        receipt = self.provision()
        self.assertEqual(receipt['service'], f'moss-{self.uid}-instance-with-unicode--')
        self.assertEqual(self.calls.count(['firewall-cmd', '--reload']), 1)
        self.assertFalse(any('--add-service=' in str(a) for call in self.calls for a in call))
        self.assertEqual((self.services / (receipt['service'] + '.xml')).read_text(), self.firewall.xml(receipt))
        self.calls.clear()
        self.assertEqual(receipt, self.provision())
        self.assertFalse(any('--get-default-zone' in call for call in self.calls))

    def test_each_account_gets_its_own_definition_for_its_default_server(self):
        receipts = []
        for uid in (1001, 1002):
            folder = self.root / f'home-{uid}/servers/default'
            folder.mkdir(parents=True)
            receipts.append(self.firewall.provision(folder, 5199, self.services, self.fake_command,
                                                    uid=uid))
        self.assertEqual([r['service'] for r in receipts], ['moss-1001-default', 'moss-1002-default'])
        for receipt in receipts:
            self.assertEqual((self.services / (receipt['service'] + '.xml')).read_text(),
                             self.firewall.xml(receipt))

    def registry_record(self, registry, name, **fields):
        record = {'uid': self.uid, 'gid': os.getgid(), 'home': str(self.root / 'owner'),
                  'instance': str(self.folder), 'config': str(self.root / 'owner/.config'),
                  'port': 5199, 'firewalld': None, 'removed': True}
        record.update(fields)
        (registry / name).write_text(json.dumps(record))
        return registry / name

    def restore(self, registry, run=None):
        owner = SimpleNamespace(pw_uid=self.uid, pw_gid=os.getgid(), pw_dir=str(self.root / 'owner'))
        with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                mock.patch.object(self.firewall.pwd, 'getpwuid', return_value=owner), \
                mock.patch.object(self.firewall.shutil, 'which', return_value='/usr/bin/firewall-cmd'):
            self.firewall.restore_all(self.services, run or self.fake_command)

    def test_package_install_restores_retained_servers_with_one_reload(self):
        before = self.provision()
        self.firewall.remove_definition(before, self.services, self.fake_command)
        (self.folder / 'firewalld-service.json').unlink()
        second = self.root / 'second'
        second.mkdir()
        registry = self.root / 'registry'
        registry.mkdir()
        first = self.registry_record(registry, 'a.json', firewalld=before)
        other = self.registry_record(registry, 'b.json', instance=str(second), port=5200)
        moved = self.registry_record(registry, 'c.json', home=str(self.root / 'someone-else'))
        moved_before = moved.read_bytes()
        self.calls.clear()
        self.restore(registry)
        self.assertEqual(self.calls.count(['firewall-cmd', '--reload']), 1)
        receipt = json.loads((self.folder / 'firewalld-service.json').read_text())
        self.assertEqual(receipt, before, 'reinstall keeps the public token')
        self.assertTrue((self.services / (before['service'] + '.xml')).is_file())
        self.assertEqual(json.loads((self.folder / 'package-installed.json').read_text()), {'port': 5199})
        self.assertEqual(json.loads((second / 'package-installed.json').read_text()), {'port': 5200})
        self.assertFalse(json.loads(first.read_text())['removed'])
        self.assertFalse(json.loads(other.read_text())['removed'])
        self.assertEqual(moved.read_bytes(), moved_before, 'an owner whose home moved is skipped')

    def stopped_daemon(self, args):
        self.calls.append(args)
        if args[0] == 'firewall-offline-cmd':
            return self.fake_command(args)
        if args[0] == 'firewall-cmd':
            raise RuntimeError('Installer command failed: firewall-cmd (252)')
        raise AssertionError(f'unexpected command: {args}')

    def test_installed_but_stopped_firewalld_is_not_an_error(self):
        self.assertFalse(self.firewall.firewalld_running(self.stopped_daemon))
        self.assertTrue(self.firewall.firewalld_running(self.fake_command))

        def broken(args):
            raise RuntimeError('Installer command failed: firewall-cmd (1)')
        with self.assertRaises(RuntimeError):
            self.firewall.firewalld_running(broken)

    def test_restore_with_stopped_firewalld_saves_the_definition_for_the_next_start(self):
        registry = self.root / 'registry'
        registry.mkdir()
        before = self.provision()
        self.firewall.remove_definition(before, self.services, self.fake_command)
        (self.folder / 'firewalld-service.json').unlink()
        record = self.registry_record(registry, 'a.json', firewalld=before)
        self.calls.clear()
        self.restore(registry, self.stopped_daemon)
        self.assertFalse(json.loads(record.read_text())['removed'])
        self.assertEqual(json.loads((self.folder / 'package-installed.json').read_text()), {'port': 5199})
        self.assertTrue((self.services / (before['service'] + '.xml')).is_file())
        self.assertFalse(any(call[0] == 'firewall-cmd' and call != ['firewall-cmd', '--state']
                             for call in self.calls), 'a stopped daemon is never asked for more')

    def test_install_with_stopped_firewalld_saves_the_definition_for_the_next_start(self):
        registry = self.root / 'registry'

        def stopped(args, **kwargs):
            if args[0] == 'firewall-offline-cmd':
                return subprocess.CompletedProcess(args, 0, 'public\n', '')
            return subprocess.CompletedProcess(args, 252, '', 'FirewallD is not running')
        owner = SimpleNamespace(pw_uid=self.uid, pw_gid=os.getgid(), pw_dir=str(self.root / 'owner'))
        env = {'PKEXEC_UID': str(self.uid)}
        argv = ['x', '--instance', str(self.folder), '--port', '5199', '--config', str(self.root / 'cfg')]
        with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                mock.patch.object(self.firewall.os, 'geteuid', return_value=0), \
                mock.patch.object(self.firewall.pwd, 'getpwuid', return_value=owner), \
                mock.patch.object(self.firewall.shutil, 'which', return_value='/usr/bin/firewall-cmd'), \
                mock.patch.object(self.firewall, 'SERVICES', self.services), \
                mock.patch.object(self.firewall, 'write_receipt',
                                  functools.partial(self.firewall.write_receipt, services=self.services)), \
                mock.patch.object(self.firewall.subprocess, 'run', side_effect=stopped), \
                mock.patch.dict(os.environ, env), mock.patch.object(sys, 'argv', argv):
            self.firewall.main()
        saved = json.loads(next(registry.glob('*.json')).read_text())
        receipt = json.loads((self.folder / 'firewalld-service.json').read_text())
        self.assertEqual(saved['firewalld'], receipt)
        self.assertEqual(receipt['zone'], 'public')
        self.assertEqual((self.services / (receipt['service'] + '.xml')).read_text(), self.firewall.xml(receipt))
        self.assertEqual(json.loads((self.folder / 'package-installed.json').read_text()), {'port': 5199})

    def test_removal_with_stopped_firewalld_edits_saved_config_and_deletes_the_definition(self):
        receipt = self.provision()
        self.calls.clear()
        self.firewall.remove_definition(receipt, self.services, self.stopped_daemon, offline=True)
        self.assertFalse((self.services / (receipt['service'] + '.xml')).exists())
        self.assertIn(['firewall-offline-cmd', '--zone=public', '--remove-service-from-zone=' + receipt['service']],
                      self.calls)
        self.assertFalse(any(call[0] == 'firewall-cmd' for call in self.calls))

    def test_failed_reload_leaves_servers_pending_and_removable(self):
        before = self.provision()
        self.firewall.remove_definition(before, self.services, self.fake_command)
        (self.folder / 'firewalld-service.json').unlink()
        registry = self.root / 'registry'
        registry.mkdir()
        record = self.registry_record(registry, 'a.json', firewalld=before)

        def stopped(args):
            if args == ['firewall-cmd', '--reload']:
                raise RuntimeError('Installer command failed: firewall-cmd (252)')
            return self.fake_command(args)

        self.restore(registry, stopped)
        self.assertFalse((self.folder / 'package-installed.json').exists())
        self.assertTrue((self.services / (before['service'] + '.xml')).is_file())
        self.assertFalse(json.loads(record.read_text())['removed'],
                         'package removal must still find the written definition')

    def test_recorded_home_owned_by_another_account_is_skipped_at_removal(self):
        registry = self.root / 'registry'
        registry.mkdir()
        home = self.root / 'recreated-home'
        home.mkdir()
        history = registry / 'stale.json'
        history.write_text(json.dumps({'uid': self.uid + 1, 'gid': 1, 'home': str(home),
                                       'instance': str(home / 'servers/default'),
                                       'config': str(home / '.config')}))
        before = history.read_bytes()
        with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                mock.patch.object(self.firewall.pwd, 'getpwuid', side_effect=KeyError), \
                mock.patch.object(self.firewall.pwd, 'getpwall', return_value=[]), \
                mock.patch.object(self.firewall, 'command', return_value='') as cleanup:
            self.firewall.remove_all()
        cleanup.assert_not_called()
        self.assertEqual(history.read_bytes(), before)

    def test_removal_refuses_a_rule_record_naming_another_accounts_service(self):
        # Public tokens are readable by every account, so a forged record could otherwise make
        # root close another account's sharing rule.
        registry = self.root / 'registry'
        registry.mkdir()
        record = self.registry_record(registry, 'a.json', removed=False)
        owner = SimpleNamespace(pw_uid=self.uid, pw_gid=os.getgid(), pw_dir=str(self.root / 'owner'))
        other = f'moss-{self.uid + 1}-default'
        forged = [{'name': other + '-' + 'a' * 32, 'token': 'a' * 32, 'port': 5199,
                   'manager': 'firewalld', 'zone': 'public'},
                  {'name': other + '-' + 'a' * 32, 'token': 'a' * 32, 'port': 5199,
                   'manager': 'firewalld', 'zone': 'public', 'service': other}]
        for rule in forged:
            with self.subTest(service=rule.get('service')):
                before = record.read_bytes()
                def owner_command(args, **_):
                    return json.dumps(rule) if args[-1] == '--rule' else ''
                with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                        mock.patch.object(self.firewall.pwd, 'getpwuid', return_value=owner), \
                        mock.patch.object(self.firewall.pwd, 'getpwall', return_value=[]), \
                        mock.patch.object(self.firewall, 'seed_server', return_value=Path('/seed/moss-server')), \
                        mock.patch.object(self.firewall, 'command', side_effect=owner_command) as calls:
                    with self.assertRaisesRegex(ValueError, 'names another service'):
                        self.firewall.remove_all()
                self.assertFalse(any('firewall-rule' in map(str, c.args[0]) for c in calls.call_args_list))
                self.assertEqual(record.read_bytes(), before)

    def test_port_change_with_stopped_firewalld_does_not_ask_the_daemon(self):
        receipt = self.provision()
        self.calls.clear()
        changed = self.firewall.write_receipt(self.folder, 5300, self.services, self.stopped_daemon,
                                              uid=self.uid, offline=True)
        self.assertEqual(changed['port'], 5300)
        self.assertEqual(changed['token'], receipt['token'])
        self.assertFalse(any(call[0] == 'firewall-cmd' for call in self.calls))

    def test_removal_with_a_shared_rule_and_stopped_firewalld_edits_saved_config(self):
        registry = self.root / 'registry'
        registry.mkdir()
        receipt = self.provision()
        record = self.registry_record(registry, 'a.json', removed=False, firewalld=receipt)
        owner = SimpleNamespace(pw_uid=self.uid, pw_gid=os.getgid(), pw_dir=str(self.root / 'owner'))
        rule = {'name': receipt['service'] + '-' + receipt['token'], 'token': receipt['token'],
                'port': 5199, 'manager': 'firewalld', 'zone': 'public', 'service': receipt['service']}
        self.calls.clear()

        def run(args, **_):
            self.calls.append(args)
            if args[-1] == '--rule':
                return json.dumps(rule)
            if args[0] == 'firewall-cmd' and '--state' in args:
                raise RuntimeError('Installer command failed: firewall-cmd (252)')
            if args[0] == 'firewall-offline-cmd':
                return self.fake_command(args)
            if args[0] == 'firewall-cmd':
                raise AssertionError(f'a stopped daemon must not be asked: {args}')
            return ''
        def command(args, **kwargs):
            if 'firewall-rule' in map(str, args):
                raise AssertionError('the server cannot remove a rule from a stopped daemon')
            return run(args, **kwargs)
        with mock.patch.object(self.firewall, 'REGISTRY', registry), \
                mock.patch.object(self.firewall.pwd, 'getpwuid', return_value=owner), \
                mock.patch.object(self.firewall.pwd, 'getpwall', return_value=[]), \
                mock.patch.object(self.firewall.shutil, 'which', return_value='/usr/bin/firewall-cmd'), \
                mock.patch.object(self.firewall, 'seed_server', return_value=Path('/seed/moss-server')), \
                mock.patch.object(self.firewall, 'SERVICES', self.services), \
                mock.patch.object(self.firewall, 'remove_definition',
                                  functools.partial(self.firewall.remove_definition, services=self.services, run=run)), \
                mock.patch.object(self.firewall, 'command', side_effect=command):
            self.firewall.remove_all()
        self.assertFalse((self.services / (receipt['service'] + '.xml')).exists())
        self.assertIn(['firewall-offline-cmd', '--zone=public',
                       '--remove-service-from-zone=' + receipt['service']], self.calls)
        self.assertTrue(json.loads(record.read_text())['removed'])

    def test_receipt_that_is_not_a_regular_file_is_refused_without_blocking(self):
        os.mkfifo(self.folder / 'firewalld-service.json')
        with self.assertRaisesRegex(ValueError, 'redirected installer receipt'):
            self.provision()
        self.assertFalse(any('--reload' in c for c in self.calls))

    def test_one_unreadable_registry_record_does_not_stop_the_others_restoring(self):
        registry = self.root / 'registry'
        registry.mkdir()
        (registry / 'a.json').write_text('{not json')
        (registry / 'b.json').write_text('[]')
        good = self.registry_record(registry, 'c.json')
        self.restore(registry)
        self.assertFalse(json.loads(good.read_text())['removed'])
        self.assertEqual(json.loads((self.folder / 'package-installed.json').read_text()), {'port': 5199})

    def test_install_refuses_a_missing_or_different_live_port(self):
        for ports in ('', '5200/tcp', '5199/tcp 5200/tcp'):
            with self.subTest(ports=ports):
                def wrong_port(args):
                    if any(a.startswith('--info-service=') for a in args):
                        return self.firewall.service_name(self.folder, self.uid) + '\n  ports: ' + ports + '\n'
                    return self.fake_command(args)

                with self.assertRaisesRegex(RuntimeError, 'not loaded'):
                    self.firewall.provision(self.folder, 5199, self.services, wrong_port)

    def test_foreign_definition_is_not_overwritten(self):
        definition = self.services / (self.firewall.service_name(self.folder, self.uid) + '.xml')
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
