#!/usr/bin/env python3
"""phase8_codex_signin (JS-529): Codex sign-in, shared use and replace on one fresh VM, through the real screen.

  phase8_codex_signin_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --out DIR [--skip-setup]

The guest drives a browser against its own server (inside the guest, at the server's own address) and a
vendor stand-in that plays the device sign-in, the models check and the chat endpoint. The server is a
live-proof build; only such a build reads the stand-in's key and models address. Tokens are minted by the
stand-in, kept in a private guest file, and scanned for in every response, page, log and database row.
Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
from phase8_jobs_linux import Vm, SSH  # noqa: E402

GUEST = 'python3 ~/p/rust-spike/cutover/parity/'
VENDOR_PORT = 8765
RUN = 'python3 -I ~/p/rust-spike/cutover/parity/guest_codex_signin.py'


class Run:
    def __init__(self, out):
        self.out, self.steps, self.bodies, self.lost = out, [], [], 0

    def step(self, name, ok, detail=''):
        self.steps.append({'name': name, 'ok': bool(ok), 'detail': detail})
        print(('PASS ' if ok else 'FAIL ') + name + (f' ({detail})' if detail else ''), flush=True)
        return bool(ok)


class LocalVm:
    """Runs the same commands on this machine, for the part of the proof that runs inside the guest."""

    def ssh(self, cmd, check=True, timeout=3600):
        return subprocess.run(['bash', '-c', cmd], check=check, text=True, stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)


def vendor(path, body=None):
    req = urllib.request.Request(f'http://127.0.0.1:{VENDOR_PORT}{path}', data=None if body is None else json.dumps(body).encode(),
                                 method='GET' if body is None else 'POST')
    with urllib.request.urlopen(req, timeout=10) as r:
        return json.load(r)


def count(kind, account=None, status=None):
    return len([e for e in vendor('/admin/log') if e['kind'] == kind and (account is None or e['account'] == account)
                and (status is None or e['status'] == status)])


def judge(steps, leaks):
    if leaks:
        return core.FAIL, f'a minted token was found outside the owner-only login files: {leaks}'
    bad = [s['name'] for s in steps if not s['ok']]
    if bad:
        return core.FAIL, f'steps failed: {bad}'
    return (core.PASS, '') if steps else (core.INCOMPLETE, 'no steps ran')


def reply_text(ctx, origin, text, deadline=90):
    """One chat turn through the same routes the chat screen uses. Returns the answer text or an error string."""
    r = ctx.request.post(origin + '/api/chat/messages', data={'text': text, 'fresh_conversation': True}, headers={'Origin': origin})
    if r.status != 202:
        return f'HTTP {r.status}'
    end = time.monotonic() + deadline
    while time.monotonic() < end:
        t = ctx.request.get(origin + '/api/chat/thread')
        thread = t.json()
        if not thread.get('running'):
            msgs = [m.get('text') or '' for m in thread.get('messages', []) if m.get('role') == 'assistant']
            return msgs[-1] if msgs else json.dumps(thread)[:200]
        time.sleep(1)
    return 'timed out'


def scenario(run, vm, origin, acct, member_mail):
    from playwright.sync_api import sync_playwright
    out = run.out
    with sync_playwright() as p:
        browser = p.chromium.launch()
        make = lambda: browser.new_context(ignore_https_errors=True, viewport={'width': 1100, 'height': 900})

        def sign_in(ctx, mail):
            return ctx.request.post(origin + '/api/auth/sign-in/email', data={'email': mail, 'password': acct['password']},
                                    headers={'Origin': origin}).status
        owner, member = make(), make()
        run.step('owner signs in', sign_in(owner, acct['email']) == 200)
        run.step('member signs in', sign_in(member, member_mail) == 200)
        page = owner.new_page()

        def keep(r):
            # A body is gone once the page navigates away; the server-side scan covers those.
            try:
                if '/api/' in r.url and r.ok:
                    run.bodies.append((r.url, r.text()))
            except Exception:
                run.lost += 1
        page.on('response', keep)

        def open_ai():
            page.goto(origin + '/settings/ai')
            page.locator('.jds-rows > li', has_text='Codex').wait_for(timeout=30000)
            return page.locator('.jds-rows > li', has_text='Codex')

        def canon():
            return json.loads(vm.ssh(f'{RUN} canon').stdout)

        def dialog_shot(name):
            page.get_by_role('dialog').screenshot(path=str(out / name))

        row = open_ai()
        run.step('the Codex row offers Sign in and is not connected', row.get_by_role('button', name='Sign in').count() == 1
                 and row.get_by_text('Connected').count() == 0)
        run.step('no shared login exists yet', canon() == {})
        page.screenshot(path=str(out / 'codex-row-before.png'), clip={'x': 0, 'y': 0, 'width': 1100, 'height': 500})

        # First sign-in that is denied, then one that is cancelled. Neither leaves a login behind.
        vendor('/admin/mode', {'mode': 'wait'})
        row.get_by_role('button', name='Sign in').click()
        code = page.locator('[data-testid=device-code]')
        code.wait_for(timeout=30000)
        run.step('the dialog shows the device code and no paste field', code.inner_text() == 'WXYZ-12345'
                 and page.locator('#agent-code').count() == 0)
        run.step('the sign-in link points at the vendor sign-in page', (page.get_by_role('link', name='Open sign-in page').get_attribute('href') or '').startswith('https://auth.openai.com/codex/device'))
        dialog_shot('codex-dialog-code.png')
        vendor('/admin/mode', {'mode': 'deny'})
        page.get_by_role('dialog').get_by_role('alert').wait_for(timeout=60000)
        run.step('a denied first sign-in shows an error and leaves nothing shared', canon() == {}
                 and 'unchanged' in page.get_by_role('dialog').get_by_role('alert').inner_text())
        dialog_shot('codex-dialog-denied.png')
        page.get_by_role('dialog').get_by_role('button', name='Cancel').click()
        row = open_ai()
        row.get_by_role('button', name='Sign in').click()
        code.wait_for(timeout=30000)
        page.get_by_role('dialog').get_by_role('button', name='Cancel').click()
        time.sleep(3)
        run.step('a cancelled first sign-in leaves nothing shared and no sign-in folder', canon() == {}
                 and vm.ssh('ls ~/.local/share/moss/servers/default/runner/codex-login 2>/dev/null | wc -l').stdout.strip() == '0')

        # The real sign-in as account A.
        vendor('/admin/next', {'account': 'account-a'})
        vendor('/admin/mode', {'mode': 'wait'})
        row = open_ai()
        row.get_by_role('button', name='Sign in').click()
        code.wait_for(timeout=30000)
        starts = count('device-start')
        vendor('/admin/mode', {'mode': 'approve'})
        page.get_by_text('Connected. Choose a model').wait_for(timeout=60000)
        dialog_shot('codex-dialog-connected.png')
        page.get_by_role('dialog').get_by_role('button', name='Done').click()
        row = open_ai()
        run.step('device sign-in as account A connects', row.get_by_text('Connected').count() == 1 and len(canon()) == 1)
        hash_a = canon()
        page.screenshot(path=str(out / 'codex-row-connected.png'), clip={'x': 0, 'y': 0, 'width': 1100, 'height': 500})

        # Choose the vendor model for chat.
        page.goto(origin + '/settings/ai')
        select = page.locator('#ai-model')
        select.wait_for(timeout=30000)
        label = next((o for o in select.locator('option').all_inner_texts() if 'codex-fixture-model' in o), None)
        run.step('the model list offers the vendor model', label is not None, str(select.locator('option').all_inner_texts())[:150])
        if label:
            select.select_option(label=label)
            page.locator('.ai-settings__model').get_by_role('button', name='Save', exact=True).click()
            page.wait_for_timeout(2500)
        owner_text = reply_text(owner, origin, 'Say hello.')
        run.step('owner chat succeeds on account A', 'codex fixture reply for account-a' in owner_text, owner_text[:120])
        member_text = reply_text(member, origin, 'Say hello.')
        run.step('a member chat succeeds on the shared sign-in (account A)', 'codex fixture reply for account-a' in member_text, member_text[:120])
        run.step('the member got a private copy of the same login', len(vm.ssh('ls ~/.local/share/moss/servers/default/runner/accounts/*/home/.codex/auth.json').stdout.split()) >= 2)

        # The login still works, so signing in again is a short circuit.
        before = count('device-start')
        row = open_ai()
        row.get_by_role('button', name='Sign in again').click()
        page.get_by_text('Connected. Choose a model').wait_for(timeout=60000)
        run.step('Sign in again with a working login short-circuits: no new device sign-in, shared login unchanged',
                 count('device-start') == before and canon() == hash_a)
        page.get_by_role('dialog').get_by_role('button', name='Done').click()

        # The vendor check cannot be reached, so a flow opens. A denied one and a cancelled one leave the login alone.
        vendor('/admin/models', {'up': False})
        for how in ('denied', 'cancelled'):
            row = open_ai()
            row.get_by_role('button', name='Sign in again').click()
            code.wait_for(timeout=30000)
            if how == 'denied':
                vendor('/admin/next', {'account': 'account-x'})
                vendor('/admin/mode', {'mode': 'deny'})
                page.get_by_role('dialog').get_by_role('alert').wait_for(timeout=60000)
            page.get_by_role('dialog').get_by_role('button', name='Cancel').click()
            time.sleep(2)
            run.step(f'a {how} sign-in keeps the shared login byte for byte', canon() == hash_a)
        vendor('/admin/models', {'up': True})
        owner_text = reply_text(owner, origin, 'Say hello again.')
        run.step('after the failed attempts the owner chat still works on account A', 'codex fixture reply for account-a' in owner_text, owner_text[:120])

        # The vendor retires account A. The old login stops working. Signing in as account B replaces it.
        vendor('/admin/retire', {'account': 'account-a'})
        stale = reply_text(owner, origin, 'Say hello once more.')
        run.step('after the vendor retires account A the owner chat no longer succeeds', 'codex fixture reply' not in stale, stale[:160])
        vendor('/admin/next', {'account': 'account-b'})
        vendor('/admin/mode', {'mode': 'wait'})
        row = open_ai()
        row.get_by_role('button', name='Sign in again').click()
        code.wait_for(timeout=30000)
        vendor('/admin/mode', {'mode': 'approve'})
        page.get_by_text('Connected. Choose a model').wait_for(timeout=60000)
        dialog_shot('codex-dialog-replaced.png')
        page.get_by_role('dialog').get_by_role('button', name='Done').click()
        hash_b = canon()
        run.step('replacing the sign-in changes the shared login', hash_b != hash_a and len(hash_b) == 1)
        chat_401_before = count('chat', status=401)
        o2 = reply_text(owner, origin, 'Say hello after the replace.')
        run.step('the next owner turn uses account B', 'codex fixture reply for account-b' in o2, o2[:120])
        m2 = reply_text(member, origin, 'Say hello after the replace.')
        run.step('the next member turn uses account B', 'codex fixture reply for account-b' in m2, m2[:120])
        run.step('no turn after the replace was refused by the vendor', count('chat', status=401) == chat_401_before)

        # Nothing the pages or routes returned holds a token.
        page.goto(origin + '/settings/ai')
        page.wait_for_timeout(1500)
        text = page.content() + page.inner_text('body')
        everything = text + ''.join(b for _, b in run.bodies)
        fresh = vm.ssh('cat ~/codex-vendor/minted.txt').stdout.split()
        run.step('no minted token appears in any response or page the browser saw', fresh and not any(t in everything for t in fresh))
        browser.close()
    return len(fresh)


def guest_run(o):
    """Runs inside the guest: the browser reaches the server at its own address, so no tunnel is needed."""
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = LocalVm()
    home = Path.home()
    origin = json.loads((home / '.local/share/moss/servers/default/running.json').read_text())['origin']
    acct = json.loads((home / '.moss-parity-account').read_text())
    run = Run(out)
    scanned = None
    tokens = scenario(run, vm, origin, acct, 'member@example.test')
    scanned = json.loads(vm.ssh(f'{RUN} scan').stdout)
    leaks = [p for p, _ in scanned['elsewhere']]
    run.step('every minted token sits only in owner-only login files',
             tokens and not scanned['elsewhere'] and all(m == '0o600' for _, m in scanned['atRest']),
             f"files scanned {scanned['files']}, tokens {scanned['minted']}, at rest {len(scanned['atRest'])}")
    # Control: with a token planted in a log file, the same scan must report it. Then the file goes.
    bait = home / '.local/share/moss/servers/default/leak-control.log'
    bait.write_text('x ' + vm.ssh('head -1 ~/codex-vendor/minted.txt').stdout.strip() + '\n')
    try:
        control = json.loads(vm.ssh(f'{RUN} scan').stdout)
    finally:
        bait.unlink()
    run.step('control: the scan reports a token planted in a log file', any(p.endswith('leak-control.log') for p, _ in control['elsewhere']))
    run.step('response bodies read by the browser', len(run.bodies) > 0, f'{len(run.bodies)} read, {run.lost} gone after navigation')
    (out / 'vendor-log.json').write_text(json.dumps(vendor('/admin/log'), indent=1))
    status, why = judge(run.steps, leaks)
    (out / 'results.json').write_text(json.dumps({'status': status, 'reason': why, 'steps': run.steps}, indent=1))
    print(status, why)
    return core.EXIT[status]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--vm')
    ap.add_argument('--package')
    ap.add_argument('--fixture')
    ap.add_argument('--out', required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--skip-setup', action='store_true')
    ap.add_argument('--guest-run', action='store_true', help='run the scenario here, inside the guest')
    o = ap.parse_args()
    if o.guest_run:
        return guest_run(o)
    assert o.vm and o.package and o.fixture, '--vm, --package and --fixture are required'
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, o.port)
    pkg = Path(o.package)
    if not o.skip_setup:
        vm.ssh('mkdir -p ~/p/rust-spike/cutover/parity ~/p/rust-spike/backup/data')
        vm.scp(core.CLASSIFICATION, '~/p/rust-spike/backup/data/')
        for m in sorted((core.ROOT / 'modules').glob('*/moss.module.json')):
            vm.ssh(f'mkdir -p ~/p/modules/{m.parent.name}')
            vm.scp(m, f'~/p/modules/{m.parent.name}/')
        vm.scp(pkg, '~/p/')
        vm.scp(Path(o.fixture), '~/p/instance-fixture')
        vm.ssh('chmod +x ~/p/instance-fixture')
    for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
        vm.scp(f, '~/p/rust-spike/cutover/parity/')
    if not o.skip_setup:
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_setup_writes.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{RUN} prepare --vendor-port {VENDOR_PORT}', check=False)
        assert r.returncode == 0, f'prepare failed: {r.stdout[-300:]}{r.stderr[-300:]}'
    # The browser runs in the guest, so the page origin is the server's own.
    if vm.ssh('python3 -c "import playwright"', check=False).returncode != 0:
        for cmd in ('sudo apt-get update -qq', 'sudo apt-get install -y -qq python3-pip', 'pip install --user --break-system-packages playwright',
                    'sudo env PYTHONPATH=$(python3 -c "import site;print(site.getusersitepackages())") ~/.local/bin/playwright install-deps chromium', '~/.local/bin/playwright install chromium'):
            r = vm.ssh(cmd, check=False)
            assert r.returncode == 0, f'{cmd} failed: {r.stderr[-300:]}'
    r = vm.ssh(f'rm -rf ~/codex-run; python3 ~/p/rust-spike/cutover/parity/phase8_codex_signin_linux.py --guest-run --out ~/codex-run', check=False)
    print(r.stdout[-6000:])
    if r.stderr.strip():
        print(r.stderr[-1500:])
    subprocess.run(['scp', '-q', '-r', *SSH, '-P', o.port, f'{o.vm}:codex-run/.', str(out)], check=False)
    return r.returncode


if __name__ == '__main__':
    sys.exit(main())
