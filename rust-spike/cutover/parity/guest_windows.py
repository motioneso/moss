"""Windows guest driver for the parity runner (phase 8 part 6b). Runs as a standard user on a clean Windows 11 machine.

all    installs the package, creates the test instance, moves its keys into the DPAPI key store,
       starts the login service, drives the shared core and writes one results file.
setup  and run do the two halves on their own.
uninstall  rechecks the login service and the uninstall after the rows and writes what is left.

Same rows and same results file as guest_linux. The row logic lives in parity_core and run() is
guest_linux.run with this OS's instance folder, database access and stand-in agent installer.
Standard library only.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_linux  # noqa: E402
from guest_tcp_relay import Relay  # noqa: E402

HOME = Path.home()
LOCAL = Path(os.environ.get('LOCALAPPDATA') or HOME / 'AppData/Local')
PROGRAMS = LOCAL / 'Programs/Moss'
FOLDER = LOCAL / 'Moss/servers/default'
PORT = '5199'
PRIVATE = ('.moss-parity-words', '.moss-parity-account', 'results.json', 'backup-id')
HBA_LINE = 'host   all   moss_admin   127.0.0.1/32   trust\n'


def sh(*cmd, check=True, timeout=900, stdin=None):
    return subprocess.run([str(c) for c in cmd], check=check, timeout=timeout, input=stdin, text=True,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def program_dir(programs=PROGRAMS):
    """The staged program folder the install's selector names."""
    return programs / 'versions' / (programs / 'current').read_text().strip()


def find_inputs(folder):
    """The installer and the fixture inside one folder. Fails with a plain message."""
    folder = Path(folder)
    setups = sorted(folder.glob('Moss-*-setup.exe'))
    fixture = folder / 'instance-fixture.exe'
    if len(setups) != 1:
        raise SystemExit(f'Expected exactly one Moss-*-setup.exe in {folder}, found {len(setups)}.')
    if not fixture.is_file():
        raise SystemExit(f'No instance-fixture.exe in {folder}.')
    return setups[0], fixture


def run_uninstaller(programs=PROGRAMS, timeout=300):
    """Runs the installer's own uninstaller and waits for the programs folder to go."""
    unins = programs / 'unins000.exe'
    if not unins.is_file():
        return False
    sh(unins, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', check=False, timeout=timeout)
    end = time.monotonic() + timeout
    # The uninstaller hands off to a temporary copy of itself, so its own exit is not the end.
    while programs.exists() and time.monotonic() < end:
        time.sleep(2)
    return not programs.exists()


def reset():
    """Back to a fresh install: stop and remove the login service, uninstall, drop the instance."""
    try:
        launcher = program_dir() / 'moss-launcher.exe'
        sh(launcher, 'service-stop', FOLDER, check=False)
        sh(launcher, 'service-remove', FOLDER, check=False)
    except (OSError, subprocess.SubprocessError):
        pass
    run_uninstaller()
    sh('taskkill', '/F', '/IM', 'moss-server.exe', '/IM', 'moss-runner.exe', '/IM', 'moss-tool-gateway.exe', check=False)
    sh('cmd', '/c', 'rmdir', '/S', '/Q', str(FOLDER.parent), check=False)
    for n in PRIVATE:
        (HOME / n).unlink(missing_ok=True)


def migrate_keys(program):
    """Moves the plain credentials into the DPAPI key store. The words stay in a private file."""
    out = sh(program / 'moss-server.exe', 'migrate-keys', '--instance', FOLDER, stdin='SAVED\n').stdout
    (HOME / '.moss-parity-words').write_text(out.splitlines()[1].strip() + '\n')


def db_port(folder=FOLDER):
    """The loopback port the instance's database listens on, from its run state."""
    state = json.loads((folder / 'database/run/state.json').read_text())
    return int(state['endpoint']['port'])


def psql_exe(program=None):
    return (program or program_dir()) / 'postgres/bin/psql.exe'


def open_admin():
    """Test VM only. Lets the database admin in over loopback without a password (the product keeps
    the admin password out of reach), then reloads the server. Safe to run twice."""
    db = FOLDER / 'database/db'
    hba = db / 'pg_hba.conf'
    text = hba.read_text()
    if not text.startswith(HBA_LINE):
        hba.write_text(HBA_LINE + text)
        sh(psql_exe().with_name('pg_ctl.exe'), 'reload', '-D', db)


def psql(sql, role=None, actor=None):
    """Runs SQL as the database admin on the guest (see open_admin)."""
    pre = ''
    if role:
        pre = f"SET ROLE {role}; SELECT set_config('app.actor_user_id','{actor or ''}',false);"
    r = subprocess.run([str(psql_exe()), '-h', '127.0.0.1', '-p', str(db_port()), '-U', 'moss_admin', '-d', 'moss',
                        '-Atq', '-c', pre + sql], capture_output=True, text=True, encoding='utf-8',
                       env={**os.environ, 'PGCLIENTENCODING': 'UTF8'})
    assert r.returncode == 0, f'psql failed: {r.stderr[-300:]}'
    lines = r.stdout.splitlines()
    return [x for x in (lines[1:] if role else lines) if x]


def share_config(ip, port=int(PORT), program=None):
    """Test VM setup. Listen on every interface and name this machine's address in the certificate and
    the trusted origins, so a second machine can reach the server once sharing is on. Sharing stays off.
    Runs between instance creation and the first server start."""
    program = program or program_dir()
    openssl = program / 'openssl'
    tls = FOLDER / 'tls'
    env = dict(os.environ, OPENSSL_CONF=str(openssl / 'openssl.cnf'), OPENSSL_MODULES=str(openssl))
    subprocess.run([str(openssl / 'openssl.exe'), 'req', '-x509', '-newkey', 'rsa:3072', '-sha256', '-nodes',
                    '-days', '30', '-subj', '/CN=Moss local', '-addext',
                    f'subjectAltName=DNS:localhost,IP:127.0.0.1,IP:{ip}',
                    '-addext', 'basicConstraints=critical,CA:FALSE', '-addext', 'extendedKeyUsage=serverAuth',
                    '-keyout', str(tls / 'key.pem'), '-out', str(tls / 'certificate.pem')],
                   env=env, check=True, stdin=subprocess.DEVNULL, capture_output=True, timeout=120)
    path = FOLDER / 'network.json'
    config = json.loads(path.read_text())
    config['listen'] = f'0.0.0.0:{port}'
    config['origins'].append(f'https://{ip}:{port}')
    config['sharing'] = False
    path.write_text(json.dumps(config))


def install_agent(runner, owner, agent_source, fixture_url):
    """Puts the stand-in agent where the server looks for an agent program. Windows cannot run a bare
    file, so the program is a .cmd that starts the system Python on the stand-in script."""
    programs = Path(runner) / 'programs'
    programs.mkdir(parents=True, exist_ok=True)
    script = programs / 'standin_agent.py'
    script.write_bytes(Path(agent_source).read_bytes())
    (programs / 'opencode.cmd').write_text(f'@echo off\r\n"{sys.executable}" -I "{script}" %*\r\n')
    home = Path(runner) / 'accounts' / owner / 'home'
    home.mkdir(parents=True, exist_ok=True)
    (home / 'standin.json').write_text(json.dumps({'url': fixture_url}))


def setup(args):
    setup_exe, fixture = find_inputs(args.inputs)
    reset()
    sh(setup_exe, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', f'/LOG={HOME / "install.log"}')
    program = program_dir()
    if getattr(args, 'overlay', None):
        # Match stage-install.py's CHAT_PROGRAMS_WINDOWS. A GNU build may also emit
        # moss-confine.exe, but it only exits 126 on Windows; its presence makes the
        # runner wrap every agent in that unsupported helper.
        shutil.copytree(args.overlay, program, dirs_exist_ok=True,
                        ignore=shutil.ignore_patterns('moss-confine.exe'))
        # Login tasks invoke the install-root launcher, outside the selected version.
        # Keep its supervisor in step with the overlaid server and runner too.
        launcher = Path(args.overlay) / 'moss-launcher.exe'
        if launcher.is_file():
            shutil.copy2(launcher, program.parents[1] / launcher.name)
    if getattr(args, 'no_instance', False):
        print('setup done (no instance)')
        return
    FOLDER.parent.mkdir(parents=True, exist_ok=True)
    sh(fixture, program, FOLDER, PORT)
    if getattr(args, 'share_ip', None):
        share_config(args.share_ip)
    migrate_keys(program)
    sh(program / 'moss-launcher.exe', 'service-start', FOLDER)
    end = time.monotonic() + 240
    while not (FOLDER / 'running.json').is_file():
        assert time.monotonic() < end, 'server never wrote running.json'
        time.sleep(2)
    print('setup done')


def use_staged_node(run_dir=None, environ=None):
    """If the run folder holds a staged node, put it on PATH and drive the installed Edge for Today."""
    run_dir = Path(run_dir or HOME / 'run')
    environ = os.environ if environ is None else environ
    if (run_dir / 'node/node.exe').is_file():
        environ['PATH'] = str(run_dir / 'node') + os.pathsep + environ.get('PATH', '')
        environ.setdefault('MOSS_BROWSER_CHANNEL', 'msedge')
        return True
    return False


def run(args):
    use_staged_node()
    if args.model_url:
        # The agent's stand-in accepts a loopback fixture. The host fixture binds to host
        # loopback, reached via the VM harness address, so relay it inside the guest first.
        original = args.model_url
        with Relay(original) as relay:
            args.model_url = relay.url
            try:
                return guest_linux.run(args, folder=FOLDER, db=(psql, open_admin), agent=install_agent)
            finally:
                args.model_url = original
    return guest_linux.run(args, folder=FOLDER, db=(psql, open_admin), agent=install_agent)


def listening(port):
    out = sh('netstat', '-ano', check=False).stdout
    return any(f':{port} ' in l and 'LISTENING' in l for l in out.splitlines())


def uninstall(args):
    """Service and uninstall recheck. Removes the login service, runs the uninstaller and reports
    what is left. Exit 0 only when no program, service entry or server remains."""
    launcher = program_dir() / 'moss-launcher.exe'
    origin = json.loads((FOLDER / 'running.json').read_text())['origin']
    port = int(origin.rsplit(':', 1)[1])
    tasks_before = sh('schtasks', '/Query', '/FO', 'CSV', '/NH', check=False).stdout
    sh(launcher, 'service-stop', FOLDER, check=False)
    gone = run_uninstaller()
    tasks = sh('schtasks', '/Query', '/FO', 'CSV', '/NH', check=False).stdout
    runkey = sh('reg', 'query', r'HKCU\Software\Microsoft\Windows\CurrentVersion\Run', check=False).stdout
    procs = sh('tasklist', check=False).stdout
    result = {
        'task_present_before': 'moss-server' in tasks_before,
        'programs_removed': gone,
        'task_left': 'moss-server' in tasks,
        'run_key_left': 'Moss-' in runkey,
        'server_running': any(n in procs for n in ('moss-server.exe', 'moss-runner.exe', 'moss-tool-gateway.exe')),
        'port_listening': listening(port),
        'data_kept': FOLDER.is_dir(),
    }
    Path(args.out).write_text(json.dumps(result, indent=1))
    print(json.dumps(result))
    ok = gone and not (result['task_left'] or result['run_key_left'] or result['server_running'] or result['port_listening'])
    return 0 if ok else 1


def run_all(args):
    setup(args)
    return run(args)


def parser():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    for name in ('all', 'setup', 'run', 'uninstall'):
        p = sub.add_parser(name)
        if name in ('all', 'setup'):
            p.add_argument('--inputs', required=True, help='folder holding Moss-*-setup.exe and instance-fixture.exe')
            p.add_argument('--overlay', help='program files to overlay after install and before creating the instance')
            p.add_argument('--share-ip', help='name this address in the certificate and listen on every interface (sharing stays off)')
            p.add_argument('--no-instance', action='store_true', help='install only, as the restore target machine')
        if name != 'setup':
            p.add_argument('--out', required=True)
        if name in ('all', 'run'):
            p.add_argument('--model-url')
            p.add_argument('--negative')
    return ap


if __name__ == '__main__':
    a = parser().parse_args()
    sys.exit({'all': run_all, 'setup': lambda x: setup(x) or 0, 'run': run, 'uninstall': uninstall}[a.cmd](a))
