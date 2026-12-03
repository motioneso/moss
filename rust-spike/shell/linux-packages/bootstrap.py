#!/usr/bin/python3
"""Native package entrypoint. Seed programs once; keep update selection and user data."""
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def programs():
    return Path.home() / '.local/lib/moss'


def data_root():
    return Path(os.environ.get('XDG_DATA_HOME') or Path.home() / '.local/share') / 'moss'


def config_root():
    return Path(os.environ.get('XDG_CONFIG_HOME') or Path.home() / '.config')


def seed(root, source=HERE):
    root.mkdir(parents=True, mode=0o700, exist_ok=True)
    with (root / 'package.lock').open('w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        version = (source / 'version').read_text().strip()
        if (root / 'current').exists():
            # Package upgrades/reinstalls do not bypass the database snapshot/switch
            # protocol, and must never downgrade a version selected by the updater.
            return root / 'moss-launcher'
        installer = module('moss_install_version', source / 'install-version.py')
        target = root / 'versions' / version
        if target.exists():
            # A failed copy or interrupted selector write is not a complete install.
            raise RuntimeError('An unfinished Moss install needs repair; retained files were not changed')
        installer.install_version(source / 'seed' / version, root, version)
    return root / 'moss-launcher'


def pending_setup(data):
    """Servers whose install-time setup is missing. Startup never asks for authorization.

    Package install restores retained servers. A server it could not restore keeps its data
    and still opens; only sharing it with other devices stays unavailable.
    """
    pending = []
    for folder in sorted((data / 'servers').glob('*')):
        try:
            network = folder / 'network.json'
            if not network.is_file():
                continue
            port = int(json.loads(network.read_text())['listen'].rsplit(':', 1)[1])
            marker = folder / 'package-installed.json'
            if marker.is_file() and json.loads(marker.read_text()).get('port') == port:
                continue
        except (OSError, KeyError, TypeError, ValueError, AttributeError, IndexError):
            pass
        pending.append(folder)
    for folder in pending:
        print(f'Moss installation: setup is pending for {folder.name}; reinstall the package to finish it',
              file=sys.stderr, flush=True)
    return pending


def user_manager_answers(runtime):
    # A stale bus socket can outlive its manager. Ask the manager instead of trusting the file.
    if not (runtime / 'bus').exists():
        return False
    try:
        return subprocess.run(['systemctl', '--user', 'show-environment'], stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, timeout=10).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def user_remove(folder, mode='stop', *, offline=False):
    firewall = module('moss_install_firewall', HERE / 'firewalld_install.py')
    if mode == '--rule':
        record = folder / 'firewall.json'
        if record.is_file():
            value = json.loads(record.read_text())
            if value.get('preexisting'):
                return
            if value.get('confirmed') or value.get('added'):
                rule = value['rule']
                if not rule.get('token'):
                    raise RuntimeError('Close legacy sharing before removing Moss')
                fields = ('name', 'port', 'token', 'manager', 'zone', 'service', 'entry_added')
                print(json.dumps({key: rule[key] for key in fields if key in rule}))
        return
    unit = config_root() / 'systemd/user' / firewall.unit_name(folder)
    if mode != '--finish':
        if unit.exists():
            runtime = Path(os.environ.get('XDG_RUNTIME_DIR') or f'/run/user/{os.getuid()}')
            if not offline and user_manager_answers(runtime):
                subprocess.run([programs() / 'moss-launcher', 'service-stop', folder], check=True, timeout=230)
                unit.unlink()
                subprocess.run(['systemctl', '--user', 'daemon-reload'], check=True)
            else:
                # Logout without linger removes the manager and its bus. Disable the
                # on-disk login link without contacting it, only after programs stopped.
                uninstaller = module('moss_offline_uninstall', HERE / 'uninstall.py')
                if any(uninstaller.running_from(p, programs().resolve())
                       for p in Path('/proc').iterdir() if p.name.isdecimal()):
                    raise RuntimeError('Moss is still running without its sign-in service; stop it before removal')
                # register() enables only this default.target link. systemctl's
                # user mode still needs a bus even with --no-reload on some versions.
                link = unit.parent / 'default.target.wants' / unit.name
                if link.exists() or link.is_symlink():
                    if not link.is_symlink() or link.resolve() != unit.resolve():
                        raise RuntimeError('Moss sign-in link changed; leave it for the owner')
                    link.unlink()
                (folder / 'service-stopped').write_text('Stopped by package removal\n')
                unit.unlink()
        # Disable the app's own login entry for this data root, preserving foreign entries.
        for entry in (config_root() / 'autostart').glob('moss-*.desktop'):
            if str(programs() / 'moss-launcher') in entry.read_text():
                entry.unlink()
        return
    (folder / 'firewalld-service.json').unlink(missing_ok=True)
    (folder / 'package-installed.json').unlink(missing_ok=True)
    # The privileged package remover has completed the server's verified rule cleanup.
    (folder / 'firewall.json').unlink(missing_ok=True)


def stop_notifiers(root):
    """Stop only this owner's headless notifier, with its process identity pinned."""
    import select
    import signal
    for process in Path('/proc').iterdir():
        if not process.name.isdecimal():
            continue
        descriptor = None
        try:
            descriptor = os.pidfd_open(int(process.name))
            if process.stat().st_uid != os.getuid():
                continue
            executable = (process / 'exe').resolve(strict=True)
            if executable.name != 'moss-app' or not executable.is_relative_to(root / 'versions'):
                continue
            # Read only the executable and two fixed role fields, never other arguments.
            fields, field = [], bytearray()
            with (process / 'cmdline').open('rb', buffering=0) as stream:
                for _ in range(4096):
                    byte = stream.read(1)
                    if not byte:
                        break
                    if byte == b'\0':
                        fields.append(bytes(field))
                        field.clear()
                        if len(fields) == 3:
                            break
                    else:
                        field.extend(byte)
            if fields[1:] != [b'notifier', b'run']:
                continue
            signal.pidfd_send_signal(descriptor, signal.SIGTERM)
            if not select.select([descriptor], [], [], 5)[0]:
                raise RuntimeError('The Moss notifier did not stop; your data is retained')
        except (ProcessLookupError, FileNotFoundError, PermissionError):
            continue
        finally:
            if descriptor is not None:
                os.close(descriptor)


def remove_programs():
    root = programs()
    if not root.exists():
        return
    stop_notifiers(root.resolve())
    uninstaller = module('moss_program_uninstall', HERE / 'uninstall.py')
    if any(uninstaller.running_from(p, root.resolve()) for p in Path('/proc').iterdir() if p.name.isdecimal()):
        raise RuntimeError('Quit the Moss window before removing the package; your data is retained')
    versions = sorted((root / 'versions').iterdir())
    for version in versions:
        uninstaller.uninstall(version, validate_only=True)
    for version in versions:
        uninstaller.uninstall(version)
    for name in ('moss-launcher', 'current', 'package.lock'):
        (root / name).unlink(missing_ok=True)


def main():
    if sys.argv[1:] in (['--package-remove'], ['--package-restore']):
        if os.geteuid() != 0:
            raise RuntimeError('Package changes must run through the desktop software installer')
        firewall = module('moss_install_firewall', HERE / 'firewalld_install.py')
        firewall.remove_all() if sys.argv[1] == '--package-remove' else firewall.restore_all()
        return
    if os.geteuid() == 0:
        raise RuntimeError('Start Moss as your ordinary desktop account')
    if sys.argv[1:] == ['--programs-remove']:
        remove_programs()
        return
    if len(sys.argv) in (3, 4) and sys.argv[1] in ('--user-remove', '--offline-user-remove'):
        user_remove(Path(sys.argv[2]), sys.argv[3] if len(sys.argv) == 4 else 'stop',
                    offline=sys.argv[1] == '--offline-user-remove')
        return
    launcher = seed(programs())
    data = data_root()
    # Fresh desktop profiles may not have the XDG parent yet. The app creates
    # only the final directory before taking its one-window lock.
    data.mkdir(parents=True, mode=0o700, exist_ok=True)
    pending_setup(data)
    # Desktop-file opening is not a URL import API. Keep the existing app's argument
    # contract; the package adds no screen or import behavior.
    if sys.argv[1:]:
        raise RuntimeError('Open Moss from the application menu')
    os.execv(launcher, [str(launcher), 'moss-app'])


def entry():
    try:
        main()
        return 0
    except (OSError, KeyError, TypeError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(f'Moss installation: {error}', file=sys.stderr)
        if os.geteuid() != 0:
            # Desktop menu launches have no terminal. Report incomplete setup through
            # the desktop's notification service; never treat refusal as authorization.
            try:
                subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.freedesktop.Notifications',
                                '--object-path', '/org/freedesktop/Notifications', '--method',
                                'org.freedesktop.Notifications.Notify', 'Moss', '0', 'dialog-error',
                                'Moss could not start',
                                'Your data is kept. Open Moss again. If it still does not start, reinstall Moss.',
                                '[]', '{}', '0'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               timeout=10)
            except (OSError, subprocess.SubprocessError):
                pass
        return 1


if __name__ == '__main__':
    sys.exit(entry())
