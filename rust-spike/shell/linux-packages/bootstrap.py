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


def provision_existing(data):
    if not Path('/usr/libexec/moss-package-install').is_file():
        return
    for folder in sorted((data / 'servers').glob('*')):
        network = folder / 'network.json'
        if not network.is_file():
            continue
        # Reinstall restores the public service receipt removed by package uninstall.
        value = json.loads(network.read_text())
        port = int(value['listen'].rsplit(':', 1)[1])
        marker = folder / 'package-installed.json'
        if marker.is_file() and json.loads(marker.read_text()).get('port') == port:
            continue
        subprocess.run(['pkexec', '/usr/libexec/moss-package-install', '--instance', str(folder),
                        '--port', str(port), '--config', str(config_root())], check=True)


def user_remove(folder, mode='stop'):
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
            subprocess.run([programs() / 'moss-launcher', 'service-stop', folder], check=True, timeout=230)
            unit.unlink()
            subprocess.run(['systemctl', '--user', 'daemon-reload'], check=True)
        # Disable the app's own login entry for this data root, preserving foreign entries.
        for entry in (config_root() / 'autostart').glob('moss-*.desktop'):
            if str(programs() / 'moss-launcher') in entry.read_text():
                entry.unlink()
        return
    (folder / 'firewalld-service.json').unlink(missing_ok=True)
    (folder / 'package-installed.json').unlink(missing_ok=True)
    # The privileged package remover has completed the server's verified rule cleanup.
    (folder / 'firewall.json').unlink(missing_ok=True)


def remove_programs():
    root = programs()
    if not root.exists():
        return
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
    if sys.argv[1:] == ['--package-remove']:
        if os.geteuid() != 0:
            raise RuntimeError('Package removal must run through the desktop software installer')
        module('moss_install_firewall', HERE / 'firewalld_install.py').remove_all()
        return
    if os.geteuid() == 0:
        raise RuntimeError('Start Moss as your ordinary desktop account')
    if sys.argv[1:] == ['--programs-remove']:
        remove_programs()
        return
    if len(sys.argv) in (3, 4) and sys.argv[1] == '--user-remove':
        user_remove(Path(sys.argv[2]), sys.argv[3] if len(sys.argv) == 4 else 'stop')
        return
    launcher = seed(programs())
    data = data_root()
    # Fresh desktop profiles may not have the XDG parent yet. The app creates
    # only the final directory before taking its one-window lock.
    data.mkdir(parents=True, mode=0o700, exist_ok=True)
    provision_existing(data)
    # Desktop-file opening is not a URL import API. Keep the existing app's argument
    # contract; the package adds no screen or import behavior.
    if sys.argv[1:]:
        raise RuntimeError('Open Moss from the application menu')
    os.execv(launcher, [str(launcher), 'moss-app'])


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(f'Moss installation: {error}', file=sys.stderr)
        sys.exit(1)
