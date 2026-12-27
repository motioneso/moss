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
import stat
import subprocess
import sys
import tempfile
import uuid

SERVICES = Path('/etc/firewalld/services')
REGISTRY = Path('/var/lib/moss-launcher/instances')
RECEIPT = 'firewalld-service.json'
OFFLINE = 'firewall-offline-cmd'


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


def service_name(folder, uid):
    # Every account's first server is named "default". The owner's numeric account id keeps
    # each account's definition separate; the server derives the same name from the folder owner.
    return f'moss-{uid}-' + ''.join(c if c.isascii() and (c.isalnum() or c in '-_.') else '-'
                                    for c in folder.name)[:24]


def xml(receipt):
    return ('<?xml version="1.0" encoding="utf-8"?>\n<service>\n'
            f'  <short>{receipt["service"]}</short>\n'
            f'  <description>{receipt["token"]}</description>\n'
            f'  <port port="{receipt["port"]}" protocol="tcp"/>\n</service>\n')


def validate_receipt(value, folder, uid, port=None):
    if (not isinstance(value, dict) or set(value) != {'service', 'token', 'port', 'zone'}
            or value['service'] != service_name(folder, uid)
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


def owner_json(path, limit=65536):
    """Read a small JSON file from an owner's folder, or None when it is absent.

    The owner controls this path, so root never follows a link, blocks on a FIFO or reads
    an unbounded file.
    """
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC)
    except FileNotFoundError:
        return None
    except OSError as error:
        raise ValueError('Refusing a redirected installer receipt') from error
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError('Refusing a redirected installer receipt')
        data = os.read(fd, limit + 1)
    finally:
        os.close(fd)
    if len(data) > limit:
        raise ValueError('Installer receipt is too large')
    return json.loads(data)


def write_receipt(folder, port, services=SERVICES, run=command, identity=None, uid=None, offline=False):
    """Save the receipt and definition without loading them. Returns the receipt.

    With the daemon stopped, the default zone comes from firewall-offline-cmd; firewalld
    loads the definition when it next starts.

    Called with the instance directory pinned by an open descriptor.
    """
    identity = identity or folder
    uid = folder.stat().st_uid if uid is None else uid
    receipt_path = folder / RECEIPT
    existing = owner_json(receipt_path)
    if existing:
        receipt = validate_receipt(existing, identity, uid)
        if receipt['port'] != port:
            remove_definition(receipt, services, run, offline=offline)
            receipt['port'] = port
    else:
        receipt = {'service': service_name(identity, uid), 'token': uuid.uuid4().hex,
                   'port': port,
                   'zone': run([OFFLINE if offline else 'firewall-cmd', '--get-default-zone'])}
        validate_receipt(receipt, identity, uid, port)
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
    return receipt


def check_loaded(receipt, run=command):
    # Install never assigns the service to a zone, and runtime never reloads it.
    live = run(['firewall-cmd', '--info-service=' + receipt['service']])
    live_ports = [line.split(':', 1)[1].strip() for line in live.splitlines()
                  if line.strip().startswith('ports:')]
    if live_ports != [f'{receipt["port"]}/tcp']:
        raise RuntimeError('Installed firewall service was not loaded')


def firewalld_running(run=command):
    """False only when firewall-cmd is installed but the daemon is stopped (exit 252). Any other failure stays loud."""
    try:
        run(['firewall-cmd', '--state'])
    except RuntimeError as error:
        if '(252)' in str(error):
            return False
        raise
    return True


def provision(folder, port, services=SERVICES, run=command, identity=None, uid=None):
    receipt = write_receipt(folder, port, services, run, identity, uid)
    run(['firewall-cmd', '--reload'])
    check_loaded(receipt, run)
    return receipt


def remove_definition(receipt, services=SERVICES, run=command, offline=False):
    definition = services / (receipt['service'] + '.xml')
    if definition.is_symlink() or (definition.exists() and definition.read_text() != xml(receipt)):
        raise ValueError('Firewall definition changed; leave it for the owner')
    # A missing definition does not establish ownership of a live service with that name.
    if not definition.exists():
        return
    # A stopped daemon has no live state; the saved configuration is edited directly.
    for permanent in ((True,) if offline else (False, True)):
        args = [OFFLINE] if offline else ['firewall-cmd'] + (['--permanent'] if permanent else [])
        zone = '--zone=' + receipt['zone']
        assigned = run(args + [zone, '--list-services']).split()
        if receipt['service'] in assigned:
            # firewall-offline-cmd reads a bare --remove-service as a lokkit option.
            flag = '--remove-service-from-zone=' if offline else '--remove-service='
            run(args + [zone, flag + receipt['service']])
    definition.unlink()
    # Deleting an unassigned definition opens no port. No uninstall/runtime reload.


def unit_name(folder):
    value = 0xcbf29ce484222325
    for byte in str(folder).encode():
        value = ((value ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
    return f'moss-server-{value:016x}.service'


def warn(message):
    print(f'Moss installation: {message}', file=sys.stderr, flush=True)


def home_owned_by_other(home, uid):
    # A deleted owner's home path can be recreated by a different account. Cleanup as the
    # old numeric owner cannot read it, and must not touch it.
    try:
        return os.stat(home).st_uid != uid
    except FileNotFoundError:
        return False


def seed_server():
    """The root-owned packaged server, never one from a user's version directory."""
    here = Path(__file__).parent
    return here / 'seed' / (here / 'version').read_text().strip() / 'moss-server'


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
            if home_owned_by_other(home, uid):
                warn(f'skipped owner {uid}: its recorded home now belongs to another account')
                continue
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
        stopped = bool(public or record.get('firewalld')) and shutil.which('firewall-cmd') is not None \
            and not firewalld_running(command)
        if public:
            rule = json.loads(public)
            # The owner's record is user-writable and public tokens are readable by anyone.
            # A firewalld rule must name this owner's own service; without one, the server
            # would derive a service from the record's name.
            own = service_name(folder, uid)
            if rule.get('service') not in (None, own) or (
                    rule.get('manager') == 'firewalld' and rule.get('service') != own):
                raise ValueError('Firewall rule record names another service; leave it for the owner')
            server = seed_server()
            remove = [server, 'firewall-rule', 'remove', '--program', server]
            for key in ('name', 'port', 'token', 'manager', 'zone', 'service', 'entry_added'):
                if rule.get(key) is not None:
                    remove += ['--' + key.replace('_', '-'), str(rule[key]).lower() if isinstance(rule[key], bool) else str(rule[key])]
            # The server's own removal reads the live daemon. With the daemon stopped, the
            # zone assignment is removed below from the saved configuration instead.
            if not (stopped and rule.get('manager') == 'firewalld'):
                command(remove)
        if record.get('firewalld'):
            remove_definition(validate_receipt(record['firewalld'], folder, uid), offline=stopped)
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


def pinned(record):
    """Open a recorded instance folder that still belongs to its recorded owner."""
    uid = record.get('uid')
    if type(uid) is not int or uid <= 0:
        raise ValueError('invalid installer owner')
    try:
        account = pwd.getpwuid(uid)
    except KeyError:
        raise ValueError(f'owner {uid} no longer exists') from None
    if account.pw_dir != record.get('home'):
        raise ValueError(f'owner {uid} now belongs to another account')
    fd = os.open(record['instance'], os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    if os.fstat(fd).st_uid != uid:
        os.close(fd)
        raise ValueError(f'instance for owner {uid} changed owner')
    return fd


def restore_all(services=SERVICES, run=command):
    """Package install: restore instances a previous removal retained. Never prompts.

    Each restored definition is written first, then one reload loads them all. An instance
    that cannot be restored is skipped with a warning; Moss opens and reports it as pending.
    """
    restored = []
    firewalld = shutil.which('firewall-cmd') is not None
    offline = firewalld and not firewalld_running(run)
    if offline:
        warn('firewalld is installed but stopped; the firewall definition is saved and loads when it starts')
    for file in sorted(REGISTRY.glob('*.json')):
        try:
            record = json.loads(file.read_text())
        except (OSError, ValueError) as error:
            warn(f'skipped {file.name}: {error}')
            continue
        if not isinstance(record, dict) or not record.get('removed'):
            continue
        port = record.get('port')
        if type(port) is not int or not 1 <= port <= 65535:
            warn(f'skipped {file.name}: no recorded port')
            continue
        try:
            fd = pinned(record)
        except (OSError, ValueError) as error:
            warn(f'skipped {file.name}: {error}')
            continue
        try:
            os.fchdir(fd)
            if firewalld and record.get('firewalld'):
                prior = validate_receipt(record['firewalld'], Path(record['instance']), record['uid'], port)
                if not Path(RECEIPT).exists():
                    atomic(Path(RECEIPT), json.dumps(prior) + '\n', uid=record['uid'])
                receipt = write_receipt(Path('.'), port, services, run,
                                        identity=Path(record['instance']), uid=record['uid'],
                                        offline=offline)
                record['firewalld'] = receipt
            # The definition exists from here, so package removal must see this record again.
            record['removed'] = False
            atomic(file, json.dumps(record) + '\n')
            restored.append((fd, record))
        except (OSError, ValueError, RuntimeError) as error:
            warn(f'skipped {file.name}: {error}')
            os.close(fd)
    try:
        if firewalld and not offline and any(record.get('firewalld') for _, record in restored):
            try:
                run(['firewall-cmd', '--reload'])
            except RuntimeError as error:
                warn(f'firewall reload failed; sharing stays off until setup is repeated: {error}')
                return
        for fd, record in restored:
            try:
                if firewalld and not offline and record.get('firewalld'):
                    check_loaded(record['firewalld'], run)
                atomic(Path('/proc/self/fd') / str(fd) / 'package-installed.json',
                       json.dumps({'port': record['port']}) + '\n', uid=record['uid'])
            except (OSError, RuntimeError) as error:
                warn(f'instance for owner {record["uid"]} is not set up: {error}')
    finally:
        for fd, _ in restored:
            os.close(fd)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--instance', type=Path)
    p.add_argument('--port', type=int)
    p.add_argument('--config', type=Path)
    p.add_argument('--remove-all', action='store_true')
    p.add_argument('--restore-all', action='store_true')
    a = p.parse_args()
    if os.geteuid() != 0:
        p.error('The package installer must authorize this operation')
    if a.remove_all or a.restore_all:
        if 'PKEXEC_UID' in os.environ:
            p.error('Package install and removal are not polkit operations')
        remove_all() if a.remove_all else restore_all()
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
                  'instance': str(folder), 'config': str(a.config), 'port': a.port, 'firewalld': None}
        record_path = REGISTRY / (registry_id + '.json')
        if shutil.which('firewall-cmd'):
            # Enter the pinned directory: all relative instance writes stay on that inode.
            os.fchdir(fd)
            previous = json.loads(record_path.read_text()) if record_path.exists() else None
            if previous and previous.get('firewalld') and not Path(RECEIPT).exists():
                prior = validate_receipt(previous['firewalld'], folder, uid)
                atomic(Path(RECEIPT), json.dumps(prior) + '\n', uid=uid)
            try:
                if firewalld_running():
                    record['firewalld'] = provision(Path('.'), a.port, identity=folder, uid=uid)
                else:
                    warn('firewalld is installed but stopped; the firewall definition is saved and loads when it starts')
                    record['firewalld'] = write_receipt(Path('.'), a.port, identity=folder, uid=uid,
                                                        offline=True)
            finally:
                written = owner_json(Path(RECEIPT))
                if written:
                    record['firewalld'] = validate_receipt(written, folder, uid)
                    atomic(record_path, json.dumps(record) + '\n')
        atomic(record_path, json.dumps(record) + '\n')
        atomic(Path('/proc/self/fd') / str(fd) / 'package-installed.json',
               json.dumps({'port': a.port}) + '\n', uid=uid)
    finally:
        os.close(fd)


if __name__ == '__main__':
    main()
