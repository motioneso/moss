#!/usr/bin/python3
"""Privileged, install-time provisioning. Runtime sharing never calls this helper.

Inputs are public instance identifiers/ports, not credentials. Root-owned receipts
also let package removal stop registered user services without searching user data.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import shutil
import subprocess
import tempfile
import uuid

SERVICES = Path('/etc/firewalld/services')
REGISTRY = Path('/var/lib/moss-launcher/instances')
RECEIPT = 'firewalld-service.json'


def command(args, allowed=(0,), *, user=None, group=None):
    result = subprocess.run([str(a) for a in args], capture_output=True, text=True,
                            timeout=230, env={'PATH': '/usr/sbin:/usr/bin:/sbin:/bin', 'LC_ALL': 'C'},
                            user=user, group=group, extra_groups=[] if user is not None else None)
    if result.returncode not in allowed:
        message = f'Installer command failed: {Path(args[0]).name} ({result.returncode})'
        if user is not None:
            detail = next((line for line in result.stderr.splitlines()
                           if line.startswith('Moss installation: ')), 'Owner cleanup did not finish')
            message = f'Installer cleanup for owner {user}: {detail}'
        raise RuntimeError(message)
    return result.stdout.strip()


def service_name(folder):
    return 'moss-' + ''.join(c if c.isascii() and (c.isalnum() or c in '-_.') else '-'
                           for c in folder.name)[:24]


def xml(receipt):
    return ('<?xml version="1.0" encoding="utf-8"?>\n<service>\n'
            f'  <short>{receipt["service"]}</short>\n'
            f'  <description>{receipt["token"]}</description>\n'
            f'  <port port="{receipt["port"]}" protocol="tcp"/>\n</service>\n')


def validate_receipt(value, folder, port=None):
    if (not isinstance(value, dict) or set(value) != {'service', 'token', 'port', 'zone'}
            or value['service'] != service_name(folder)
            or not isinstance(value['token'], str)
            or not re.fullmatch('[a-f0-9]{32}', value['token'])
            or type(value['port']) is not int or not 1 <= value['port'] <= 65535
            or not isinstance(value['zone'], str)
            or not re.fullmatch('[A-Za-z0-9_.-]{1,64}', value['zone'])):
        raise ValueError('Invalid installer firewall receipt')
    if port is not None and port != value['port']:
        raise ValueError('Port changed; remove the old installer definition before reprovisioning')
    return value


def atomic(path, data, mode=0o600, uid=None):
    fd, temporary = tempfile.mkstemp(prefix='.moss-install-', dir=path.parent)
    try:
        with os.fdopen(fd, 'w') as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
            os.fchmod(stream.fileno(), mode)
            if uid is not None:
                os.fchown(stream.fileno(), uid, -1)
        os.replace(temporary, path)
    finally:
        Path(temporary).unlink(missing_ok=True)


def provision(folder, port, services=SERVICES, run=command, identity=None):
    """Called with the instance directory pinned by an open descriptor in main()."""
    identity = identity or folder
    receipt_path = folder / RECEIPT
    if receipt_path.is_symlink():
        raise ValueError('Refusing a redirected installer receipt')
    existing = json.loads(receipt_path.read_text()) if receipt_path.exists() else None
    if existing:
        receipt = validate_receipt(existing, identity)
        if receipt['port'] != port:
            remove_definition(receipt, services, run)
            receipt['port'] = port
    else:
        receipt = {'service': service_name(identity), 'token': uuid.uuid4().hex,
                   'port': port, 'zone': run(['firewall-cmd', '--get-default-zone'])}
        validate_receipt(receipt, identity, port)
    definition = services / (receipt['service'] + '.xml')
    if definition.is_symlink():
        raise ValueError('Refusing a redirected firewall definition')
    if definition.exists() and (not existing or definition.read_text() != xml(receipt)):
        raise ValueError('A foreign firewall definition already uses this instance name')
    services.mkdir(parents=True, exist_ok=True)
    # Save the public ownership marker before loading. An interrupted install can resume
    # with the same token and can identify its definition on retry.
    atomic(receipt_path, json.dumps(receipt) + '\n', uid=folder.stat().st_uid)
    atomic(definition, xml(receipt), 0o644)
    run(['firewall-cmd', '--reload'])
    # Install never assigns the service to a zone, and runtime never reloads it.
    live = run(['firewall-cmd', '--info-service=' + receipt['service']])
    live_ports = [line.split(':', 1)[1].strip() for line in live.splitlines()
                  if line.strip().startswith('ports:')]
    if live_ports != [f'{port}/tcp']:
        raise RuntimeError('Installed firewall service was not loaded')
    return receipt


def remove_definition(receipt, services=SERVICES, run=command):
    definition = services / (receipt['service'] + '.xml')
    if definition.is_symlink() or (definition.exists() and definition.read_text() != xml(receipt)):
        raise ValueError('Firewall definition changed; leave it for the owner')
    # A missing definition does not establish ownership of a live service with that name.
    if not definition.exists():
        return
    for permanent in (False, True):
        args = ['firewall-cmd'] + (['--permanent'] if permanent else [])
        zone = '--zone=' + receipt['zone']
        assigned = run(args + [zone, '--list-services']).split()
        if receipt['service'] in assigned:
            run(args + [zone, '--remove-service=' + receipt['service']])
    definition.unlink()
    # Deleting an unassigned definition opens no port. No uninstall/runtime reload.


def unit_name(folder):
    value = 0xcbf29ce484222325
    for byte in str(folder).encode():
        value = ((value ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
    return f'moss-server-{value:016x}.service'


def remove_all():
    owners = {}
    for file in sorted(REGISTRY.glob('*.json')):
        record = json.loads(file.read_text())
        if record.get('removed'):
            home = record.get('home')
            # Completed history keeps the reinstall token, not a dependency on an
            # account that may since have been deleted or its numeric UID reused.
            if not home or not (Path(home) / '.local/lib/moss/current').is_file():
                continue
        uid = record['uid']
        if type(uid) is not int or uid <= 0:
            raise ValueError('Invalid installer owner')
        try:
            account = pwd.getpwuid(uid)
        except KeyError:
            account = None
        changed_home = account is not None and record.get('home', account.pw_dir) != account.pw_dir
        offline = account is None or changed_home
        if offline:
            # Deleted/replaced accounts retain only the root-recorded home and GID.
            # Never contact a replacement account's user manager with this UID.
            home, gid = record.get('home'), record.get('gid')
            if not isinstance(home, str) or not Path(home).is_absolute() or type(gid) is not int or gid < 0:
                raise RuntimeError(f'Installer owner {uid} has no saved identity; restore the account before removal')
        else:
            home, gid = account.pw_dir, account.pw_gid
        owners[(uid, home)] = gid
        if record.get('removed'):
            continue
        folder = Path(record['instance'])
        # Invoke only the root-installed script, as the ordinary owner. Never execute a
        # user-writable program or import user Python modules with root privileges.
        args = ['/usr/bin/env', f'HOME={home}', f'XDG_RUNTIME_DIR=/run/user/{uid}',
                f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus',
                f'XDG_CONFIG_HOME={record["config"]}', '/usr/bin/python3', '-I',
                str(Path(__file__).with_name('bootstrap.py')),
                '--offline-user-remove' if offline else '--user-remove', str(folder)]
        command(args, user=uid, group=gid)
        # Reuse the server's exact OS-rule ownership checks, from the root-owned
        # package seed. Do not run an executable from a user's version directory as root.
        public = command(args + ['--rule'], user=uid, group=gid).strip()
        if public:
            rule = json.loads(public)
            seed = Path(__file__).parent / 'seed' / (Path(__file__).parent / 'version').read_text().strip()
            server = seed / 'moss-server'
            remove = [server, 'firewall-rule', 'remove', '--program', server]
            for key in ('name', 'port', 'token', 'manager', 'zone', 'service', 'entry_added'):
                if rule.get(key) is not None:
                    remove += ['--' + key.replace('_', '-'), str(rule[key]).lower() if isinstance(rule[key], bool) else str(rule[key])]
            command(remove)
        if record.get('firewalld'):
            remove_definition(validate_receipt(record['firewalld'], folder))
        # Only the owner's process unlinks files inside the instance/config directory.
        command(args + ['--finish'], user=uid, group=gid)
        record['removed'] = True
        # Keep the public token across uninstall/reinstall; instance receipt and
        # definition are removed, while data, keys and this installer history remain.
        atomic(file, json.dumps(record) + '\n')
    for account in pwd.getpwall():
        if account.pw_uid > 0 and (Path(account.pw_dir) / '.local/lib/moss/current').is_file():
            owners.setdefault((account.pw_uid, account.pw_dir), account.pw_gid)
    for (uid, home), gid in owners.items():
        command(['/usr/bin/env', f'HOME={home}', '/usr/bin/python3', '-I',
                 str(Path(__file__).with_name('bootstrap.py')), '--programs-remove'], user=uid, group=gid)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--instance', type=Path)
    p.add_argument('--port', type=int)
    p.add_argument('--config', type=Path)
    p.add_argument('--remove-all', action='store_true')
    a = p.parse_args()
    if os.geteuid() != 0:
        p.error('The package installer must authorize this operation')
    if a.remove_all:
        if 'PKEXEC_UID' in os.environ:
            p.error('Package removal is not a polkit operation')
        remove_all()
        return
    uid = int(os.environ.get('PKEXEC_UID', '-1'))
    if uid <= 0 or not a.instance or not a.config or not a.port or not 1 <= a.port <= 65535:
        p.error('Expected the installing owner, instance, configuration folder and TCP port')
    # Pin the directory inode before writing a receipt. Rename/symlink changes by its
    # owner cannot redirect a root write to a different directory.
    folder = a.instance.resolve(strict=True)
    fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        if os.fstat(fd).st_uid != uid:
            p.error('The instance must belong to the installing owner')
        registry_id = hashlib.sha256(f'{uid}:{folder}'.encode()).hexdigest()
        REGISTRY.mkdir(parents=True, mode=0o700, exist_ok=True)
        account = pwd.getpwuid(uid)
        record = {'uid': uid, 'home': account.pw_dir, 'gid': account.pw_gid,
                  'instance': str(folder), 'config': str(a.config), 'firewalld': None}
        record_path = REGISTRY / (registry_id + '.json')
        if shutil.which('firewall-cmd'):
            # Enter the pinned directory: all relative instance writes stay on that inode.
            os.fchdir(fd)
            previous = json.loads(record_path.read_text()) if record_path.exists() else None
            if previous and previous.get('firewalld') and not Path(RECEIPT).exists():
                prior = validate_receipt(previous['firewalld'], folder)
                atomic(Path(RECEIPT), json.dumps(prior) + '\n', uid=uid)
            try:
                record['firewalld'] = provision(Path('.'), a.port, identity=folder)
            finally:
                if Path(RECEIPT).is_file() and not Path(RECEIPT).is_symlink():
                    record['firewalld'] = validate_receipt(json.loads(Path(RECEIPT).read_text()), folder)
                    atomic(record_path, json.dumps(record) + '\n')
        atomic(record_path, json.dumps(record) + '\n')
        atomic(Path('/proc/self/fd') / str(fd) / 'package-installed.json',
               json.dumps({'port': a.port}) + '\n', uid=uid)
    finally:
        os.close(fd)


if __name__ == '__main__':
    main()
