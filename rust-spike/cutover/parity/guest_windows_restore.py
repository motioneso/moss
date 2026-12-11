"""Windows guest driver for the restore and phone-sharing rows (phase 8 F11). Standard library only.

address       print this machine's link-local IPv4 (the private link between the two test machines).
a-prepare     machine A, after guest_windows setup: owner account, then a backup.
              With --lock-probe a watcher (guest_windows_lock_probe.py) runs from before owner setup and logs
              which files give Windows lock error 33 and who holds them. Every backup attempt is recorded.
a-lock-log    machine A: print the watcher's log and the recorded backup attempts.
a-archive     machine A: print the newest backup's name and size, or one base64 chunk of it.
a-secrets     machine A: print the recovery words and the owner account as one JSON line.
a-sharing     machine A: start the sharing change detached and return at once. The system permission
              prompt is answered from outside while the request waits.
a-sharing-result  machine A: print the detached change's result, or "pending".
b-store       machine B: store the words and account, from a base64 JSON argument, in private files.
b-prepare     machine B: put the restore screen's browser script and the restore helper in place.
b-restore     machine B: run the restore screen against the real restore flow and the copied backup.
b-probe       machine B: reach machine A as a second machine would.
a-mac         machine A: the hardware address of the adapter that holds the private-link address.
b-link        machine B: whether the private link to machine A is alive, judged from the neighbour
              table (an answer to a link-layer request, which no firewall rule can block).
"""
import argparse
import base64
import ctypes
import json
import os
import re
import secrets
import socket
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_windows as gw  # noqa: E402
import parity_core as core  # noqa: E402

HOME = gw.HOME
FOLDER = gw.FOLDER
RUN = HOME / 'run'
WORK = RUN / 'restore-run'
LINK_LOCAL = re.compile(r'\b169\.254\.\d{1,3}\.\d{1,3}\b')
STORED = ('.moss-parity-words-a', '.moss-parity-account-a')


def link_local_address(text):
    """The first link-local IPv4 in `ipconfig` text, or None."""
    found = LINK_LOCAL.search(text)
    return found.group(0) if found else None


def retarget_import(source):
    """The restore script imports the full test package. The guest has only the browser library."""
    assert 'from "@playwright/test"' in source, 'restore script no longer imports @playwright/test'
    return source.replace('from "@playwright/test"', 'from "playwright-core"')


BACKUP_ATTEMPTS, BACKUP_PAUSE = 6, 30

CONTROL_REFUSED = 'control: wrong words refused on screen'
FINAL_STEP = ('  await restore(config.archive, config.words);\n'
              '  await page.getByRole("heading", { name: "Your Moss is ready", exact: true }).waitFor();\n')


def wrong_words_control(source):
    """The control run's copy of the restore script. Its final restore uses the swapped words, and the
    run passes only when the screen refuses them with the wrong-key alert (the same check the script
    makes for the first wrong-words step). It then stops, so no later step can hide a failure."""
    assert FINAL_STEP in source, 'restore script final step changed'
    refused = (
        '  await restore(config.archive, config.controlWords);\n'
        '  await page.locator(\'[role="alert"][data-code="app_backup_wrong_key"]\').waitFor();\n'
        '  await empty("control wrong words");\n'
        '  await page.getByRole("alert").screenshot({path: path.join(config.proof, "control-refusal.png")});\n'
        f'  console.log("{CONTROL_REFUSED}");\n'
        '  await browser.close();\n'
        '  process.exit(0);\n')
    return source.replace(FINAL_STEP, refused, 1)


MAC = re.compile(r'\b[0-9A-Fa-f]{2}(?:[-:][0-9A-Fa-f]{2}){5}\b')


def mac_for_address(ipconfig_all, ip):
    """The hardware address in the `ipconfig /all` block (one adapter) that lists `ip`, lower case with
    dashes, or None."""
    for block in re.split(r'\r?\n(?=\S)', ipconfig_all):
        if re.search(rf'(?<![\d.]){re.escape(ip)}(?![\d.])', block):
            found = MAC.search(block)
            if found:
                return found.group(0).lower().replace(':', '-')
    return None


class _Neighbor(ctypes.Structure):
    """MIB_IPNET_ROW2 from the Windows IP Helper API."""
    _fields_ = [('family', ctypes.c_uint16), ('port', ctypes.c_uint16),
                ('ipv4', ctypes.c_ubyte * 4), ('address_tail', ctypes.c_ubyte * 20),
                ('index', ctypes.c_uint32), ('luid', ctypes.c_uint64),
                ('mac', ctypes.c_ubyte * 32), ('length', ctypes.c_uint32),
                ('state', ctypes.c_uint32), ('flags', ctypes.c_uint8), ('reachable', ctypes.c_uint32)]


def resolve_neighbor(ip, api):
    """Actively resolve the neighbour. ResolveIpNetEntry2 flushes the cached entry first."""
    row = _Neighbor()
    row.family = socket.AF_INET
    row.ipv4[:] = socket.inet_aton(ip)
    address = ctypes.c_uint32.from_buffer_copy(bytes(row.ipv4))
    index = ctypes.c_uint32()
    if api.GetBestInterface(address, ctypes.byref(index)):
        return None
    row.index = index.value
    if api.ResolveIpNetEntry2(ctypes.byref(row), None) or row.length != 6:
        return None
    return bytes(row.mac[:row.length]).hex('-')


def with_channel(source):
    """Lets the guest drive the Edge already on Windows through MOSS_BROWSER_CHANNEL."""
    old = 'chromium.launch({ args:'
    assert old in source, 'restore script launch line changed'
    slow = 'page.setDefaultTimeout(120_000)'
    assert slow in source, 'restore script timeout line changed'
    # a Windows guest without hardware acceleration needs longer for the final restore steps
    source = source.replace(slow, 'page.setDefaultTimeout(600_000)')
    return source.replace(old, 'chromium.launch({ channel: process.env.MOSS_BROWSER_CHANNEL || undefined, args:')


def client(origin=None):
    origin = origin or json.loads((FOLDER / 'running.json').read_text())['origin']
    return core.Client(origin, FOLDER / 'tls/certificate.pem')


def account():
    saved = HOME / '.moss-parity-account'
    if saved.is_file():
        return json.loads(saved.read_text())
    acct = {'name': 'Parity', 'email': 'parity@example.test', 'password': secrets.token_urlsafe(24)}
    saved.write_text(json.dumps(acct))
    return acct


def address(args):
    out = gw.sh('ipconfig', check=False).stdout
    ip = link_local_address(out)
    print(ip or 'none')
    return 0 if ip else 1


LOCK_LOG, ATTEMPTS = HOME / 'lock-probe.log', HOME / 'backup-attempts.json'


def start_lock_probe(seconds=900):
    """The watcher, detached. It reads the instance folder as a backup would."""
    LOCK_LOG.unlink(missing_ok=True)
    flags = 0x00000008 | 0x00000200 | 0x08000000
    probe = Path(__file__).resolve().with_name('guest_windows_lock_probe.py')
    subprocess.Popen([sys.executable, '-I', str(probe), 'watch', '--folder', str(FOLDER), '--log', str(LOCK_LOG),
                      '--seconds', str(seconds)], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                     stderr=subprocess.DEVNULL, creationflags=flags, close_fds=True)


def a_lock_log(args):
    print(json.dumps({'watch': LOCK_LOG.read_text().splitlines() if LOCK_LOG.is_file() else [],
                      'attempts': json.loads(ATTEMPTS.read_text()) if ATTEMPTS.is_file() else []}))
    return 0


def a_prepare(args):
    if args.lock_probe:
        start_lock_probe()
    ATTEMPTS.unlink(missing_ok=True)
    attempts = []
    acct, c = account(), client()
    status, _ = c.call('POST', '/api/auth/sign-up/email', acct)
    if status != 200:
        # the owner already exists from an earlier pass on this instance
        status, _ = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    assert status == 200, f'owner sign-up or sign-in returned HTTP {status}'
    # Right after owner setup the backup fails with Windows lock error 33 until the module host is
    # up. The holder is not identified, so the backup is retried.
    for attempt in range(BACKUP_ATTEMPTS):
        rows = [core.Row('backup-create', 'backup', ''), core.Row('backup-verify', 'backup', '')]
        started = time.strftime('%H:%M:%S')
        bid = core.run_backup(c, rows)
        attempts.append({'at': started, 'rows': [r.as_json() for r in rows]})
        ATTEMPTS.write_text(json.dumps(attempts))
        if bid and all(r.status == core.PASS for r in rows):
            break
        if attempt < BACKUP_ATTEMPTS - 1:
            time.sleep(BACKUP_PAUSE)
    assert bid and all(r.status == core.PASS for r in rows), [r.as_json() for r in rows]
    (HOME / 'backup-id').write_text(bid)
    print('backup', bid)


def newest_archive(folder=None):
    found = sorted((folder or FOLDER / 'backups').glob('*.mossbak'), key=lambda p: p.stat().st_mtime)
    assert found, 'no backup archive found'
    return found[-1]


def a_archive(args):
    archive = newest_archive()
    if args.offset is None:
        print(json.dumps({'name': archive.name, 'size': archive.stat().st_size}))
        return 0
    with archive.open('rb') as f:
        f.seek(args.offset)
        print(base64.b64encode(f.read(args.length)).decode())
    return 0


def a_secrets(args):
    words = (HOME / '.moss-parity-words').read_text().split()
    print(json.dumps({'words': words, 'account': account()}))
    return 0


def sharing_result_file(state):
    return HOME / f'sharing-{state}.json'


def a_sharing(args):
    sharing_result_file(args.state).unlink(missing_ok=True)
    flags = 0x00000008 | 0x00000200 | 0x08000000  # detached, own group, no console window
    subprocess.Popen([sys.executable, '-I', str(Path(__file__).resolve()), 'a-sharing-run', args.state],
                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                     creationflags=flags, close_fds=True)
    print('started', args.state)
    return 0


def a_sharing_run(args):
    """The request itself. It waits on the permission prompt, so it runs detached."""
    want = args.state == 'on'
    result = {'http': None, 'body': None, 'ok': False}
    try:
        acct, c = account(), client()
        status, _ = c.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
        assert status == 200, f'owner sign-in returned HTTP {status}'
        status, body = c.call('PUT', '/api/network', {'sharing': want}, timeout=170)
        result = {'http': status, 'body': body,
                  'ok': status == 200 and isinstance(body, dict) and body.get('sharing') is want}
    except Exception as e:  # the host reads the failure from the file
        result['error'] = f'{type(e).__name__}: {e}'
    sharing_result_file(args.state).write_text(json.dumps(result))
    return 0


def a_sharing_result(args):
    path = sharing_result_file(args.state)
    print(path.read_text() if path.is_file() else 'pending')
    return 0


def b_store(args):
    data = json.loads(base64.b64decode(args.data))
    (HOME / STORED[0]).write_text(' '.join(data['words']))
    (HOME / STORED[1]).write_text(json.dumps(data['account']))
    print('stored')
    return 0


def b_prepare(args):
    WORK.mkdir(parents=True, exist_ok=True)
    source = (Path(__file__).resolve().parent.parent.parent / 'backup/tools/restore-browser.mjs').read_text()
    prepared = with_channel(retarget_import(source))
    (WORK / 'restore-browser.mjs').write_text(prepared)
    (WORK / 'restore-browser-control.mjs').write_text(wrong_words_control(prepared))
    assert gw.use_staged_node(), 'no staged node on this machine'
    assert (RUN / 'node_modules/playwright-core').is_dir(), 'playwright-core is not staged'
    assert (HOME / 'p/restore-dev.exe').is_file(), 'restore helper is not staged'
    print('browser ready')


def b_restore(args):
    """Runs the restore helper (the real restore flow behind its screen) and the same browser test the
    desktop restore gate uses. Archive variants are made here from the copied backup."""
    gw.use_staged_node()
    Path(args.out).unlink(missing_ok=True)
    install = gw.program_dir()
    data, proof = HOME / 'restore-data', HOME / 'restore-proof'
    gw.sh('cmd', '/c', 'rmdir', '/S', '/Q', str(data), check=False)
    gw.sh('cmd', '/c', 'rmdir', '/S', '/Q', str(proof), check=False)
    data.mkdir()
    archive = next((HOME / 'restore-archive').glob('*.mossbak'))
    damaged = HOME / 'damaged.mossbak'
    raw = bytearray(archive.read_bytes())
    raw[-1] ^= 1
    damaged.write_bytes(raw)
    words = (HOME / STORED[0]).read_text().split()
    script = WORK / ('restore-browser-control.mjs' if args.wrong_words else 'restore-browser.mjs')
    acct = json.loads((HOME / STORED[1]).read_text())
    app_port, server_port = 5301, 5302
    trace = HOME / 'restore.trace'
    trace.unlink(missing_ok=True)
    env = dict(os.environ, MOSS_RESTORE_SERVER_PORT=str(server_port))
    log = (HOME / 'restore-dev.log').open('w')
    app = subprocess.Popen([str(HOME / 'p/restore-dev.exe'), str(data), str(install), str(app_port), str(trace)],
                           env=env, stdout=log, stderr=log, stdin=subprocess.DEVNULL)
    try:
        end = time.monotonic() + 60
        while True:
            with socket.socket() as sock:
                if sock.connect_ex(('127.0.0.1', app_port)) == 0:
                    break
            assert time.monotonic() < end, 'restore screen server never started'
            time.sleep(1)
        config = {'origin': f'https://127.0.0.1:{app_port}', 'data': str(data), 'trace': str(trace),
                  'archive': str(archive), 'words': words,
                  'sourceName': f'Moss on {args.source_name}', 'name': acct['name'],
                  'email': acct['email'], 'password': acct['password'], 'proof': str(proof),
                  'damaged': str(damaged)}
        if args.wrong_words:
            swapped = words.copy()
            other = next(i for i, word in enumerate(words) if word != words[0])
            swapped[0], swapped[other] = swapped[other], swapped[0]
            config['controlWords'] = swapped
        result = subprocess.run(['node', str(script)], input=json.dumps(config),
                                text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=1500,
                                env=os.environ)
    finally:
        app.terminate()
        try:
            app.wait(timeout=60)
        except subprocess.TimeoutExpired:
            app.kill()
        gw.sh('taskkill', '/F', '/IM', 'moss-server.exe', '/IM', 'moss-runner.exe',
              '/IM', 'moss-tool-gateway.exe', '/IM', 'postgres.exe', check=False)
    Path(args.out).write_text(json.dumps({'returncode': result.returncode,
                                           'stdout': result.stdout[-4000:],
                                           'stderr': result.stderr[-1500:]}))
    print(result.stdout[-600:])
    return result.returncode


def b_probe(args):
    acct = json.loads((HOME / STORED[1]).read_text())
    state, detail = core.probe(args.origin, args.cert, acct)
    print(json.dumps({'state': state, 'detail': detail}))
    return 0


def a_mac(args):
    ip = link_local_address(gw.sh('ipconfig', check=False).stdout)
    mac = mac_for_address(gw.sh('ipconfig', '/all', check=False).stdout, ip) if ip else None
    print(mac or 'none')
    return 0 if mac else 1


def b_link(args):
    found = resolve_neighbor(args.ip, ctypes.WinDLL('iphlpapi'))
    print(json.dumps({'mac': found, 'alive': bool(found) and found == args.mac.lower()}))
    return 0


def parser():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    for name in ('address', 'a-secrets', 'b-prepare', 'a-lock-log'):
        sub.add_parser(name)
    sub.add_parser('a-prepare').add_argument('--lock-probe', action='store_true')
    p = sub.add_parser('a-archive')
    p.add_argument('--offset', type=int)
    p.add_argument('--length', type=int, default=1_000_000)
    for name in ('a-sharing', 'a-sharing-run', 'a-sharing-result'):
        p = sub.add_parser(name)
        p.add_argument('state', choices=['on', 'off'])
    p = sub.add_parser('b-store')
    p.add_argument('data', help='base64 of a JSON object with words and account')
    p = sub.add_parser('b-restore')
    p.add_argument('--out', required=True)
    p.add_argument('--source-name', required=True)
    p.add_argument('--wrong-words', action='store_true')
    sub.add_parser('a-mac')
    p = sub.add_parser('b-link')
    p.add_argument('--ip', required=True)
    p.add_argument('--mac', required=True)
    p = sub.add_parser('b-probe')
    p.add_argument('--origin', required=True)
    p.add_argument('--cert', required=True)
    return ap


COMMANDS = {'address': address, 'a-prepare': a_prepare, 'a-archive': a_archive, 'a-secrets': a_secrets,
            'a-sharing': a_sharing, 'a-sharing-run': a_sharing_run, 'a-sharing-result': a_sharing_result,
            'b-store': b_store, 'b-prepare': b_prepare, 'b-restore': b_restore, 'b-probe': b_probe,
            'a-lock-log': a_lock_log, 'a-mac': a_mac, 'b-link': b_link}

if __name__ == '__main__':
    a = parser().parse_args()
    sys.exit(COMMANDS[a.cmd](a) or 0)
