#!/usr/bin/env python3
"""Real package-manager lifecycle on disposable CI; not desktop software-tool proof.

Root orchestrates apt/dnf only. Moss, its database fixture and services run as a
fresh ordinary account. No credential-bearing output or instance files are saved
in evidence. D5 blocks the separate graphical installer qualification.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import pwd
import secrets
import signal
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location('package_gate_' + name, HERE / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run(args, check=True, **kwargs):
    # Commands contain paths and public identifiers only; API credentials never use argv.
    print('COMMAND:', subprocess.list2cmdline([str(a) for a in args]), flush=True)
    result = subprocess.run([str(a) for a in args], timeout=300, **kwargs)
    print('EXIT:', result.returncode, flush=True)
    if check:
        result.check_returncode()
    return result


def wait_for(assertion, label, seconds=210):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if assertion():
            print('PASS:', label, flush=True)
            return
        time.sleep(1)
    raise AssertionError(label)


class Account:
    def __init__(self, name, uid=None):
        try:
            pwd.getpwnam(name)
        except KeyError:
            pass
        else:
            raise AssertionError('CI account already exists; use a fresh runner')
        run(['useradd', '--create-home', '--shell', '/bin/bash',
             *(['--uid', str(uid)] if uid is not None else []), name])
        self.name = name
        self.uid = pwd.getpwnam(name).pw_uid
        self.home = Path(pwd.getpwnam(name).pw_dir)
        self.programs = self.home / '.local/lib/moss'
        self.folder = self.home / '.local/share/moss/servers/default'
        self.env = [f'HOME={self.home}', f'USER={name}', f'LOGNAME={name}',
                    'PATH=/usr/local/bin:/usr/bin:/bin', 'DISPLAY=:98',
                    f'XDG_RUNTIME_DIR=/run/user/{self.uid}',
                    f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{self.uid}/bus',
                    'LIBGL_ALWAYS_SOFTWARE=1', 'GDK_BACKEND=x11', 'NO_AT_BRIDGE=1']
        run(['loginctl', 'enable-linger', name])
        run(['systemctl', 'start', f'user@{self.uid}.service'])
        self.run(['systemctl', '--user', 'show', '--property=Version'])

    def args(self, args):
        # Runner XDG settings must not select the original runner's folders/bus.
        return ['runuser', '-u', self.name, '--', 'env', '-i', *self.env, *map(str, args)]

    def run(self, args, **kwargs):
        return run(self.args(args), **kwargs)

    def launcher(self, *args):
        return self.run([self.programs / 'moss-launcher', *args])

    def processes(self, names):
        found = []
        for path in Path('/proc').iterdir():
            if not path.name.isdecimal():
                continue
            try:
                uid = next(line.split()[1] for line in (path / 'status').read_text().splitlines()
                           if line.startswith('Uid:'))
                if int(uid) == self.uid and (path / 'comm').read_text().strip() in names:
                    found.append(int(path.name))
            except (OSError, StopIteration):
                pass
        return found

    def app_window(self, entry, screenshot=None):
        process = subprocess.Popen(self.args(entry), stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, start_new_session=True)
        try:
            def window():
                if process.poll() is not None:
                    raise AssertionError('Packaged desktop entry exited before opening a window')
                result = subprocess.run(self.args(['xdotool', 'search', '--onlyvisible', '--name', '^Moss$']),
                                        capture_output=True, timeout=10)
                return result.returncode == 0
            wait_for(window, 'real packaged Moss window is visible under Xvfb', seconds=60)
            wait_for(lambda: self.processes({'WebKitWebProces'}),
                     'native WebKit web process started for the packaged window', seconds=60)
            # A title and a WebKit process can precede the first painted frame.
            # Keep only the initial chooser in evidence, before any instance exists.
            window_id = self.run(['xdotool', 'search', '--onlyvisible', '--name', '^Moss$'],
                                 capture_output=True, text=True).stdout.splitlines()[0]
            with tempfile.TemporaryDirectory(prefix='moss-window-') as scratch:
                image = screenshot if screenshot is not None else Path(scratch) / 'window.png'
                def painted():
                    subprocess.run(['env', 'DISPLAY=:98', 'import', '-window', window_id, str(image)],
                                   check=True, capture_output=True, timeout=15)
                    colors = subprocess.run(['identify', '-format', '%k', str(image)], check=True,
                                            capture_output=True, text=True, timeout=15)
                    return int(colors.stdout) > 16
                wait_for(painted, 'packaged Moss window has rendered desktop content', seconds=60)
        finally:
            for pid in self.processes({'moss-app'}):
                try:
                    os.kill(pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=30)

    def fixture(self, example):
        self.run(['python3', '-I', '-c',
                  "from pathlib import Path; (Path.home()/'.local/share/moss/servers').mkdir(parents=True, exist_ok=True, mode=0o700)"])
        version = (self.programs / 'current').read_text().strip()
        self.install = self.programs / 'versions' / version
        self.run([example, self.install, self.folder, '5199'])

    def provision_package(self):
        # Exercise the real privileged installer. Authentication UI is explicitly unproven.
        run(['env', f'PKEXEC_UID={self.uid}', '/usr/libexec/moss-package-install',
             '--instance', self.folder, '--port', '5199', '--config', self.home / '.config'])

    def start(self):
        try:
            self.launcher('service-start', self.folder)
        except subprocess.CalledProcessError:
            # Only public manager state: never print server logs or fixture credentials.
            self.run(['systemctl', '--user', 'show', load('firewalld_install').unit_name(self.folder),
                      '--property=LoadState,ActiveState,Result,ExecMainStatus'])
            raise
        wait_for(lambda: (self.folder / 'running.json').is_file(), 'installed service starts its native listener')
        gate = load('phase7_linux_packages')
        origin, client = gate.opener(self.folder)
        wait_for(lambda: gate.request(origin, client, '/api/hello')['api']['current'] == 1,
                 'real server answers HTTPS hello')
        return gate, origin, client

    def create_owner(self):
        gate, origin, client = self.start()
        self.account = {'name': 'Package CI fixture', 'email': 'package-ci@example.test',
                        'password': secrets.token_urlsafe(32)}
        gate.request(origin, client, '/api/auth/sign-up/email', self.account)
        self.before = gate.request(origin, client, '/api/me')
        self.modules_before = load('check_first_start').check(gate, origin, client)
        self.marker = secrets.token_bytes(32)
        marker = self.folder / 'package-gate-fixture'
        marker.write_bytes(self.marker)
        marker.chmod(0o600)
        os.chown(marker, self.uid, -1)
        print('PASS: native server created a generated test owner and retained fixture', flush=True)

    def log_out(self):
        run(['loginctl', 'disable-linger', self.name])
        run(['systemctl', 'stop', f'user@{self.uid}.service'])
        bus = Path(f'/run/user/{self.uid}/bus')
        end = time.monotonic() + 30
        while bus.exists() and time.monotonic() < end:
            time.sleep(1)
        if bus.exists():
            # Fedora CI kept a reused UID's runtime directory after its manager stopped.
            # Stopping the runtime-directory service clears it; the login lines are diagnostics.
            run(['loginctl', 'user-status', self.uid, '--no-pager', '--lines=0'], check=False)
            run(['loginctl', 'terminate-user', self.uid], check=False)
            run(['systemctl', 'stop', f'user-runtime-dir@{self.uid}.service'], check=False)
        wait_for(lambda: not bus.exists(),
                 'logged-out owner has no user manager bus')
        wait_for(lambda: not self.processes({'moss-server', 'moss-db', 'postgres'}),
                 'logout stopped the service processes')

    def log_in(self):
        run(['loginctl', 'enable-linger', self.name])
        run(['systemctl', 'start', f'user@{self.uid}.service'])
        self.run(['systemctl', '--user', 'show', '--property=Version'])

    def assert_down(self):
        wait_for(lambda: not (self.folder / 'running.json').exists(), 'uninstall stopped the server')
        wait_for(lambda: not self.processes({'moss-server', 'moss-db', 'postgres'}),
                 'uninstall stopped the ordinary owner server and database processes')
        assert (self.folder / 'package-gate-fixture').read_bytes() == self.marker, 'uninstall lost data'
        assert not (self.programs / 'moss-launcher').exists(), 'stable launcher survived program removal'
        assert not list((self.programs / 'versions').glob('*/install-manifest.json')), 'a program version survived removal'
        print('PASS: program files removed while synthetic owner data remains', flush=True)

    def assert_retained(self):
        gate, origin, client = self.start()
        gate.request(origin, client, '/api/auth/sign-in/email',
                     {'email': self.account['email'], 'password': self.account['password']})
        assert gate.request(origin, client, '/api/me') == self.before, 'reinstall lost the native owner'
        assert load('check_first_start').check(gate, origin, client) == self.modules_before, 'reinstall changed bundled modules'
        assert (self.folder / 'package-gate-fixture').read_bytes() == self.marker, 'reinstall lost fixture'
        print('PASS: fresh authenticated sign-in and data survived reinstall', flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--disposable-ci', action='store_true', required=True)
    p.add_argument('--package', type=Path, required=True)
    p.add_argument('--fixture', type=Path, required=True)
    p.add_argument('--appimage', type=Path)
    p.add_argument('--evidence', type=Path, required=True)
    a = p.parse_args()
    assert os.environ.get('GITHUB_ACTIONS') == 'true' and os.geteuid() == 0, 'Disposable root CI only'
    release = dict(line.split('=', 1) for line in Path('/etc/os-release').read_text().splitlines() if '=' in line)
    distro = release['ID'].strip('"')
    version = release['VERSION_ID'].strip('"')
    assert (distro, version) in (('ubuntu', '24.04'), ('fedora', '45'))
    assert a.package.is_file() and a.fixture.is_file() and not a.evidence.exists()
    a.evidence.mkdir(parents=True)
    result = {'distro': distro, 'version': version, 'complete': False, 'events': [],
              'package_sha256': hashlib.sha256(a.package.read_bytes()).hexdigest(),
              'not_proven': ['Desktop software-tool installation and graphical authorization: D5 VMs not set up yet',
                             'Declined or unavailable polkit, first-instance installer invocation and desktop notification delivery',
                             'Removal of a runtime-opened sharing rule and removal with the original owner session or Moss window still open',
                             'AppImage standalone dependencies, no-chmod and FUSE-free graphical launch',
                             'AppImage firewall integration',
                             'Real package signing']}
    def checkpoint(event):
        result['events'].append(event)
        (a.evidence / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    checkpoint('started disposable CI package lifecycle')
    manager = (['apt-get', 'install', '-y', str(a.package.resolve())] if distro == 'ubuntu'
               else ['dnf', 'install', '-y', str(a.package.resolve())])
    removal = (['apt-get', 'remove', '-y', 'moss-launcher'] if distro == 'ubuntu'
               else ['dnf', '--setopt=clean_requirements_on_remove=False', 'remove', '-y', 'moss-launcher'])
    run(manager)
    assert load('phase7_linux_packages').package_installed(distro)
    user = Account('moss-package-proof')
    xserver = subprocess.Popen(['Xvfb', ':98', '-screen', '0', '1280x800x24', '-ac'],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_for(lambda: Path('/tmp/.X11-unix/X98').exists(), 'isolated Xvfb desktop started', seconds=20)
        user.app_window(['/usr/bin/moss'], a.evidence / 'installed-window.png')
        user.fixture(a.fixture.resolve())
        user.provision_package()
        receipt = user.folder / 'firewalld-service.json'
        before = json.loads(receipt.read_text()) if receipt.exists() else None
        user.create_owner()
        checkpoint('apt/dnf install opened real Moss/WebKit window and started native database/server')
        # Every account's first server is named "default". A second account sets up its own.
        second = Account('moss-second-account-proof')
        second.app_window(['/usr/bin/moss'])
        second.fixture(a.fixture.resolve())
        second.provision_package()
        second_receipt = second.folder / 'firewalld-service.json'
        services = Path('/etc/firewalld/services')
        if before:
            other = json.loads(second_receipt.read_text())
            assert before['service'] == f'moss-{user.uid}-default', 'first account service is not per-account'
            assert other['service'] == f'moss-{second.uid}-default', 'second account service is not per-account'
            assert all((services / (r['service'] + '.xml')).is_file() for r in (before, other))
            checkpoint('a second account set up its own default server beside the first account')
        second.log_out()
        user.log_out()
        run(removal)
        assert not load('phase7_linux_packages').package_installed(distro)
        user.assert_down()
        assert not receipt.exists(), 'uninstall retained the installer receipt'
        assert not second_receipt.exists(), 'uninstall retained the second installer receipt'
        assert (second.folder / 'network.json').is_file(), 'uninstall lost the second account data'
        if before:
            assert not (services / (before['service'] + '.xml')).exists()
            assert not (services / (other['service'] + '.xml')).exists()
        checkpoint('native package removal without a logged-in owner removed programs and retained synthetic owner data')
        run(manager)
        # Package install restores retained servers. Launch never asks for authorization.
        for owner in (user, second):
            marker = json.loads((owner.folder / 'package-installed.json').read_text())
            assert marker == {'port': 5199}, 'package install did not restore a retained server'
        if before:
            assert json.loads(receipt.read_text()) == before, 'reinstall changed the firewall receipt'
            assert json.loads(second_receipt.read_text()) == other, 'reinstall changed the second receipt'
            assert all((services / (r['service'] + '.xml')).is_file() for r in (before, other))
        checkpoint('package install restored both accounts\' retained servers without a launch prompt')
        user.log_in()
        user.app_window(['/usr/bin/moss'])
        user.assert_retained()
        checkpoint('native package reinstall retained account, fixture and public firewall token')
        user.log_out()
        run(['userdel', user.name])
        replacement = Account('moss-reused-uid-proof', uid=user.uid)
        replacement_unit = replacement.home / '.config/systemd/user' / load('firewalld_install').unit_name(user.folder)
        sentinel = replacement.home / 'synthetic-retained-data'
        replacement.run(['python3', '-c',
                         'from pathlib import Path; import sys; '
                         'unit=Path(sys.argv[1]); unit.parent.mkdir(parents=True,exist_ok=True); '
                         'unit.write_text("[Service]\\nExecStart=/usr/bin/sleep 300\\n"); '
                         'Path(sys.argv[2]).write_text("replacement account fixture")',
                         replacement_unit, sentinel])
        replacement.run(['systemctl', '--user', 'daemon-reload'])
        replacement.run(['systemctl', '--user', 'start', replacement_unit.name])
        run(removal)
        user.assert_down()
        replacement.run(['systemctl', '--user', 'is-active', replacement_unit.name])
        assert sentinel.read_text() == 'replacement account fixture', 'removal changed the replacement home'
        replacement.log_out()
        run(['userdel', replacement.name])
        assert (second.folder / 'network.json').is_file(), 'removal lost the second account data'
        if before:
            assert not (services / (other['service'] + '.xml')).exists()
        checkpoint('removal after owner deletion and UID reuse retained old data and left the replacement account service and data alone')
        if a.appimage:
            image_user = Account('moss-appimage-proof')
            # Extraction mode is a real runtime path, but is not a no-repair/FUSE GUI claim.
            entry = [a.appimage.resolve(), '--appimage-extract-and-run']
            image_user.app_window(entry)
            image_user.fixture(a.fixture.resolve())
            image_user.create_owner()
            image_user.launcher('service-remove', image_user.folder)
            image_user.run([*entry, '--programs-remove'])
            image_user.assert_down()
            image_user.app_window(entry)
            image_user.assert_retained()
            image_user.launcher('service-remove', image_user.folder)
            image_user.run([*entry, '--programs-remove'])
            checkpoint('AppImage extraction-mode window, native service and data-retaining reinstall passed with distro dependencies')
        result['complete'] = True
        checkpoint('phase7_linux_packages scripted lifecycle passed; graphical installer gate remains blocked by D5')
    finally:
        xserver.terminate()
        xserver.wait(timeout=10)


if __name__ == '__main__':
    main()
