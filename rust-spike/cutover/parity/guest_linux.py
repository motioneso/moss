"""Linux guest driver for phase8_parity_linux. Mirrors the package CI lifecycle.

setup  installs the package, opens the app once under a virtual screen so first launch
       installs the programs, creates the instance with the CI fixture, moves its keys
       into an unlocked key store the way a desktop login does, and starts the service.
run    drives the shared core against the running server and writes a results file.
"""
import argparse
import json
import os
import re
import secrets
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_core as core  # noqa: E402

HOME = Path.home()
FOLDER = HOME / '.local/share/moss/servers/default'
LIB = HOME / '.local/lib/moss'
# Windows has no user id and no session bus. Its own driver never calls the Linux-only helpers.
ENV = (dict(os.environ, DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{os.getuid()}/bus')
       if hasattr(os, 'getuid') else dict(os.environ))


def sh(*cmd, check=True, timeout=900, stdin=None, env=ENV):
    return subprocess.run([str(c) for c in cmd], check=check, timeout=timeout, env=env,
                          input=stdin, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def install_package(pkg):
    osr = Path('/etc/os-release').read_text()
    if re.search(r'^ID=("?)(ubuntu|debian)', osr, re.M):
        sh('sudo', 'apt-get', 'update')
        sh('sudo', 'apt-get', 'install', '-y', '--reinstall', 'xvfb', 'xdotool', 'imagemagick', 'gnome-keyring', 'libsecret-tools', pkg)
    else:
        sh('sudo', 'dnf', 'install', '-y', 'xorg-x11-server-Xvfb', 'xdotool', 'ImageMagick', 'gnome-keyring', 'libsecret', 'firewalld')
        # The package helper provisions firewalld before share_config is called.
        sh('sudo', 'systemctl', 'enable', '--now', 'firewalld')
        # Release and debug proof RPMs share a version. dnf install leaves an
        # already installed version untouched, even when the local bytes differ.
        name = sh('rpm', '-qp', '--qf', '%{NAME}', pkg).stdout.strip()
        installed = sh('rpm', '-q', name, check=False).returncode == 0
        sh('sudo', 'dnf', 'reinstall' if installed else 'install', '-y', pkg)


def reset():
    """Back to a fresh install: stop the service, drop the instance and the key store."""
    try:
        version = (LIB / 'current').read_text().strip()
        sh(LIB / 'versions' / version / 'moss-launcher', 'service-stop', FOLDER, check=False)
    except OSError:
        pass
    sh('pkill', 'gnome-keyring-d', check=False)
    time.sleep(2)
    sh('rm', '-rf', FOLDER, HOME / '.local/share/keyrings', KEYRING_WORD, HOME / '.moss-parity-words',
       HOME / '.moss-parity-account', HOME / 'results.json', HOME / 'backup-id', LIB)


POLKIT_RULE = Path('/etc/polkit-1/rules.d/49-moss-test-vm.rules')


def allow_test_prompts():
    """Test-VM setup. No person can answer the system permission prompt on a headless guest,
    so this rule pre-approves two prompts for this one account: the package install helper, and
    elevated programs under this account's own Moss program folder. Throwaway VMs only. That
    folder is writable by the account, so the rule is effectively root for it."""
    user, programs = os.environ.get('USER') or HOME.name, str(LIB / 'versions') + '/'
    rule = ('polkit.addRule(function (action, subject) {\n'
            f'  if (subject.user !== "{user}") return polkit.Result.NOT_HANDLED;\n'
            '  if (action.id === "org.moss.package-install") return polkit.Result.YES;\n'
            '  if (action.id === "org.freedesktop.policykit.exec" &&\n'
            f'      action.lookup("program").indexOf("{programs}") === 0) return polkit.Result.YES;\n'
            '  return polkit.Result.NOT_HANDLED;\n});\n')
    sh('sudo', 'tee', POLKIT_RULE, stdin=rule)


def share_config(ip, port=5199):
    """Test-VM setup. Listen on every interface and name this machine's address, so a second
    machine can reach the server once sharing is on. Sharing itself stays off."""
    tls = FOLDER / 'tls'
    sh('openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '30', '-subj', '/CN=moss',
       '-keyout', tls / 'key.pem', '-out', tls / 'certificate.pem',
       '-addext', f'subjectAltName=DNS:localhost,IP:127.0.0.1,IP:{ip}')
    (tls / 'key.pem').chmod(0o600)
    path = FOLDER / 'network.json'
    config = json.loads(path.read_text())
    config['listen'] = f'0.0.0.0:{port}'
    config['origins'].append(f'https://{ip}:{port}')
    config['sharing'] = False
    path.write_text(json.dumps(config))
    path.chmod(0o600)
    # A firewall that is on makes the sharing switch matter. SSH stays open for the host.
    if re.search(r'^ID=("?)(ubuntu|debian)', Path('/etc/os-release').read_text(), re.M):
        sh('sudo', 'ufw', 'allow', '22/tcp')
        sh('sudo', 'ufw', '--force', 'enable')
    else:
        sh('sudo', 'systemctl', 'enable', '--now', 'firewalld')
        sh('sudo', 'firewall-cmd', '--permanent', '--add-service=ssh')
        sh('sudo', 'firewall-cmd', '--add-service=ssh')


KEYRING_WORD = HOME / '.moss-parity-keyring'


def keyring_start():
    """A desktop login leaves an unlocked key store. This does the same for a headless guest. The
    password is kept so a later "login" after a restart opens the same key store."""
    if not KEYRING_WORD.is_file():
        KEYRING_WORD.write_text(secrets.token_hex(8))
        KEYRING_WORD.chmod(0o600)
    # A daemon the boot started is locked and ignores a second unlock, so it is stopped first.
    subprocess.run(['pkill', '-x', 'gnome-keyring-d'])
    time.sleep(1)
    subprocess.run('gnome-keyring-daemon --unlock --daemonize --components=secrets >/dev/null 2>&1',
                   shell=True, input=KEYRING_WORD.read_text() + '\n', text=True, env=ENV)


def setup(args):
    reset()
    install_package(args.package)
    if getattr(args, 'test_rule', False):
        allow_test_prompts()
    sh('xvfb-run', '-a', 'timeout', '45', '/usr/bin/moss', check=False)
    version = (LIB / 'current').read_text().strip()
    program = LIB / 'versions' / version
    FOLDER.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    if getattr(args, 'no_instance', False):
        # A second machine for restore starts with programs and a key store but no instance.
        keyring_start()
        print('setup done (no instance)')
        return
    sh(args.fixture, program, FOLDER, '5199')
    sh('sudo', 'env', f'PKEXEC_UID={os.getuid()}', '/usr/libexec/moss-package-install',
       '--instance', FOLDER, '--port', '5199', '--config', HOME / '.config')
    keyring_start()
    if getattr(args, 'share_ip', None):
        share_config(args.share_ip)
    words = HOME / '.moss-parity-words'
    old = os.umask(0o077)
    out = sh(program / 'moss-server', 'migrate-keys', '--instance', FOLDER, stdin='SAVED\n', timeout=900).stdout
    os.umask(old)
    # Recovery words stay in this guest. The file is mode 600 and never printed.
    words.write_text(out.splitlines()[1].strip() + '\n')
    words.chmod(0o600)
    sh(program / 'moss-launcher', 'service-start', FOLDER)
    end = time.monotonic() + 240
    while not (FOLDER / 'running.json').is_file():
        assert time.monotonic() < end, 'server never wrote running.json'
        time.sleep(2)
    print('setup done')


def chat_turn(args, acct, folder=None, db=None, agent=None):
    """The real chat turn for the chat row, or None when no model fixture address was given.

    `folder`, `db` (a `(sql, open_admin)` pair) and `agent` (the stand-in installer) let another
    OS use the same row with its own instance folder, database access and agent program."""
    if not getattr(args, 'model_url', None):
        return None

    def turn(client):
        import chat_row
        import guest_jobs
        sql, open_admin = db or (guest_jobs.psql, guest_jobs.open_admin)
        open_admin()
        status, me = client.call('GET', '/api/me')
        assert status == 200, f'/api/me returned HTTP {status}'
        owner = me['user']['id']
        return chat_row.run(client, sql, owner, (folder or FOLDER) / 'runner', Path(__file__).with_name('standin_agent.py'),
                            args.model_url, secrets.token_hex(4), getattr(args, 'negative', None),
                            **({'install': agent} if agent else {}))
    return turn


def today_browser(origin, acct):
    """Returns a callable that drives Today in a browser, or None when node is not on this machine."""
    import shutil
    home = Path.home()
    script = Path(__file__).resolve().parent / 'today-browser.mjs'
    if not (shutil.which('node') and script.is_file()):
        return None

    def drive(marker):
        out = home / 'today-browser.json'
        out.unlink(missing_ok=True)
        env = dict(os.environ, NODE_PATH=str(home / 'node_modules'))
        if (home / 'shots').is_dir():
            env['SHOTS_DIR'] = str(home / 'shots')
        account = home / '.moss-parity-account'
        r = subprocess.run(['node', str(script), origin, str(account), str(out), marker], env=env, text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=home, timeout=900)
        print(r.stdout[-1500:], flush=True)
        return json.loads(out.read_text()) if out.is_file() else None
    return drive


def run(args, folder=None, db=None, agent=None, browser=None):
    """Shared by the macOS and Windows guests, which pass their own instance folder. Windows also
    passes its database access, its stand-in agent installer and, when it has one, its Today browser."""
    folder = folder or FOLDER
    origin = json.loads((folder / 'running.json').read_text())['origin']
    ca = folder / 'tls/certificate.pem'
    saved = HOME / '.moss-parity-account'
    if saved.is_file():
        acct = json.loads(saved.read_text())
    else:
        acct = {'name': 'Parity', 'email': 'parity@example.test', 'password': secrets.token_urlsafe(24)}
        saved.write_text(json.dumps(acct))
        saved.chmod(0o600)
    # The running server's own job kinds come from the status route inside run_all.
    rows = core.build_checklist()
    core.run_all(origin, ca, acct, rows, browser=browser or today_browser(origin, acct))
    client = core.Client(origin, ca)
    client.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    core.run_chat(client, {r.id: r for r in rows}['chat-tools'], chat_turn(args, acct, folder, db, agent))
    core.run_sharing({r.id: r for r in rows}['phone-sharing'])
    bid = core.run_backup(client, rows)
    (Path(args.out).parent / 'backup-id').write_text(bid or '')
    Path(args.out).write_text(json.dumps(core.report(rows), indent=1))
    rep = core.report(rows)
    print(json.dumps(rep['counts']), rep['verdict'])
    return core.EXIT[rep['verdict']]


def runner_pids():
    out = subprocess.run(['pgrep', '-x', 'moss-runner'], capture_output=True, text=True).stdout.split()
    return sorted(int(p) for p in out)


def recover(args):
    """Chat again after the runner dies (`kill`) or after the whole machine restarts (`reboot`).
    Writes one row result to --out."""
    acct = json.loads((HOME / '.moss-parity-account').read_text())
    origin_file = FOLDER / 'running.json'
    row = core.Row('chat-runner-' + args.step, 'chat', 'The chat runner comes back and chat works again')
    end = time.monotonic() + 300
    if args.step == 'kill':
        # The runner may still be in its restart wait from an earlier stop, so give it time to appear.
        before = runner_pids()
        wait_until = time.monotonic() + 90
        while not before and time.monotonic() < wait_until:
            time.sleep(1)
            before = runner_pids()
        if not before:
            row.set(core.FAIL, 'no chat runner was running to stop')
        else:
            for p in before:
                os.kill(p, 9)
            # One reading per turn, so the stop landing between two readings cannot read as a restart.
            while True:
                now = runner_pids()
                if now and not set(now) & set(before):
                    break
                if time.monotonic() > end:
                    row.set(core.FAIL, 'the chat runner was not restarted after it was stopped')
                    break
                time.sleep(1)
    else:
        # The service starts at boot but cannot open the locked key store, as on a desktop before
        # anyone signs in. Signing in unlocks it, then the service is started again.
        units = [u.name for u in (HOME / '.config/systemd/user').glob('moss-server-*.service')]
        if not units:
            row.set(core.FAIL, 'no Moss service registration was found after the restart')
        else:
            time.sleep(10)
            keyring_start()
            subprocess.run(['systemctl', '--user', 'reset-failed', units[0]], env=ENV)
            subprocess.run(['systemctl', '--user', 'restart', units[0]], env=ENV)
        while row.status == core.INCOMPLETE and time.monotonic() < end and not (origin_file.is_file() and runner_pids()):
            time.sleep(2)
        if row.status == core.INCOMPLETE and not runner_pids():
            row.set(core.FAIL, 'the chat runner did not start after the restart')
    if row.status == core.INCOMPLETE:
        origin = json.loads(origin_file.read_text())['origin']
        client = core.Client(origin, FOLDER / 'tls/certificate.pem')
        end = time.monotonic() + 120
        while True:
            s, _ = client.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
            if s == 200 or time.monotonic() > end:
                break
            time.sleep(3)
        core.run_chat(client, row, chat_turn(args, acct))
    Path(args.out).write_text(json.dumps(row.as_json()))
    print(row.status, row.reason)
    return core.EXIT[row.status]


def restore(args):
    """Second machine. Its own fresh owner exists first, then the copied backup is restored."""
    def make():
        origin = json.loads((FOLDER / 'running.json').read_text())['origin']
        return core.Client(origin, FOLDER / 'tls/certificate.pem')
    own = {'name': 'Second', 'email': 'second@example.test', 'password': secrets.token_urlsafe(24)}
    make().call('POST', '/api/auth/sign-up/email', own)
    row = core.Row('restore-second-vm', 'backup', 'restore')
    words = Path(args.words).read_text().strip()
    acct = json.loads(Path(args.account).read_text())
    core.run_restore(make, row, args.id, words, acct, own)
    Path(args.out).write_text(json.dumps(row.as_json()))
    print(row.status, row.reason)
    return core.EXIT[row.status]


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    a = sub.add_parser('setup'); a.add_argument('--package', required=True); a.add_argument('--fixture', required=True)
    a.add_argument('--test-rule', action='store_true'); a.add_argument('--share-ip'); a.add_argument('--no-instance', action='store_true')
    b = sub.add_parser('run'); b.add_argument('--out', required=True); b.add_argument('--model-url'); b.add_argument('--negative')
    r = sub.add_parser('recover'); r.add_argument('--step', choices=('kill', 'reboot'), required=True); r.add_argument('--out', required=True); r.add_argument('--model-url', required=True); r.add_argument('--negative')
    c = sub.add_parser('restore'); c.add_argument('--id', required=True); c.add_argument('--words', required=True); c.add_argument('--account', required=True); c.add_argument('--out', required=True)
    args = ap.parse_args()
    sys.exit({'setup': lambda a: setup(a) or 0, 'run': run, 'restore': restore, 'recover': recover}[args.cmd](args))
