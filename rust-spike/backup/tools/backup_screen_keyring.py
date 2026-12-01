"""A process-owned Secret Service for each real Linux screen journey."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

SESSION = 'MOSS_BACKUP_SCREEN_PRIVATE_SESSION'
CONTROL = 'MOSS_BACKUP_SCREEN_CONTROL_DIRECTORY'


def in_private_session():
    return os.environ.get(SESSION) == '1'


def run_private_session():
    # Set HOME before starting D-Bus: service activation inherits the bus's environment.
    with tempfile.TemporaryDirectory(prefix='backup-screen-keyring-') as scratch:
        root = Path(scratch)
        for name in ('home', 'runtime', 'data', 'config'):
            (root / name).mkdir(mode=0o700)
        # Keep the login runtime directory: systemd-run needs its user-manager socket.
        # The keyring's socket and on-disk store still have their own private directories.
        env = dict(os.environ, HOME=str(root / 'home'), XDG_DATA_HOME=str(root / 'data'),
                   XDG_CONFIG_HOME=str(root / 'config'))
        env[CONTROL] = str(root / 'runtime')
        env.setdefault('CARGO_HOME', str(Path.home() / '.cargo'))
        env.setdefault('RUSTUP_HOME', str(Path.home() / '.rustup'))
        env.pop('GNOME_KEYRING_CONTROL', None)
        env[SESSION] = '1'
        return subprocess.run(['dbus-run-session', '--', sys.executable, *sys.argv], env=env).returncode


class LinuxKeyring:
    def __init__(self):
        folder = Path(os.environ['XDG_DATA_HOME']) / 'keyrings'
        folder.mkdir(mode=0o700)
        (folder / 'default').write_text('login')
        self.process = subprocess.Popen(
            ['gnome-keyring-daemon', '--foreground', '--unlock', '--components=secrets',
             '--control-directory=' + os.environ[CONTROL]],
            stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            self.process.stdin.write(b'fixture-password\n')
            self.process.stdin.close()
            deadline = time.monotonic() + 15
            while True:
                # NameHasOwner does not activate a second daemon during initialization.
                ready = subprocess.run(
                    ['gdbus', 'call', '--session', '--dest', 'org.freedesktop.DBus',
                     '--object-path', '/org/freedesktop/DBus', '--method',
                     'org.freedesktop.DBus.NameHasOwner', 'org.freedesktop.secrets'],
                    capture_output=True, text=True, timeout=5)
                if ready.returncode == 0 and ready.stdout.strip() == '(true,)':
                    break
                if self.process.poll() is not None or time.monotonic() >= deadline:
                    raise AssertionError('disposable Secret Service did not start')
                time.sleep(0.1)
        except BaseException:
            self.close()
            raise

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
