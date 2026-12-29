#!/usr/bin/env python3
"""phase8_checkins (part 6v): check-in settings through the real Briefings settings page, on one fresh VM.

  phase8_checkins_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --commit SHA --out DIR
      [--negative off-not-saved|source-not-saved|mute-not-removed] [--skip-setup]

The host drives a browser against the guest's server through an ssh tunnel on the same port, so the page origin
matches. The guest answers the questions the page cannot (a sweep run, a planted check-in item).

Rows
  settings-saved   Moss check-ins is on, Every hour and Memory off are changed, Save is pressed, the page reloads,
                   and the page shows the same choices again. The stored row agrees.
  mute-roundtrip   the person mutes a published check-in item through the app's mute route, the page lists it, Unmute
                   removes it, and after a reload it is still gone.
  off-stops-beats  while check-ins are on the sweep queues one beat for the owner. After the page switches them off and
                   Save is pressed, a new sweep queues none.
Controls (each must fail exactly the row it names)
  source-not-saved  Save is never pressed after the changes, so settings-saved fails.
  mute-not-removed  Unmute is never pressed, so mute-roundtrip fails.
  off-not-saved     Save is never pressed after switching off, so off-stops-beats fails.
The page is reached through Settings > Modules > Briefings and its cog. The check-in item (one chat message, its
finding and its occurrence) is planted by the database admin, because a fresh VM has no AI model to run a real check-in;
the mute itself goes through the app. Exit 0 pass,
1 fail, 3 incomplete.
"""
import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
from phase8_jobs_linux import Vm  # noqa: E402

GUEST = 'python3 ~/p/rust-spike/cutover/parity/'
ROWS = ('settings-saved', 'mute-roundtrip', 'off-stops-beats')
CONTROLS = {'source-not-saved': 'settings-saved', 'mute-not-removed': 'mute-roundtrip', 'off-not-saved': 'off-stops-beats'}
OWNER = '(SELECT id FROM app.users ORDER BY created_at LIMIT 1)'


def judge(rows, negative):
    """Verdict from the rows. Pure, so the controls are unit-testable."""
    if set(rows) != set(ROWS):
        return core.INCOMPLETE, 'not every row reported'
    if negative:
        target = CONTROLS[negative]
        if rows[target] == core.FAIL and all(rows[r] == core.PASS for r in ROWS if r != target):
            return core.FAIL, 'control failed its row, as it must'
        return core.INCOMPLETE, 'control did not fail exactly its row'
    if all(v == core.PASS for v in rows.values()):
        return core.PASS, ''
    return core.FAIL, 'a row failed'


def start_proxy(local_port):
    """A CONNECT proxy that sends every browser connection to the tunnel's local end.

    The server only answers on its own address (127.0.0.1 and its own port), but that port may be taken on this
    host, so the tunnel listens elsewhere and the browser reaches it through this proxy.
    """
    import socket
    import socketserver
    import threading

    class Handler(socketserver.BaseRequestHandler):
        def handle(self):
            head = b''
            while b'\r\n\r\n' not in head:
                chunk = self.request.recv(4096)
                if not chunk:
                    return
                head += chunk
            upstream = socket.create_connection(('127.0.0.1', local_port))
            self.request.sendall(b'HTTP/1.1 200 Connection established\r\n\r\n')

            def pump(a, b):
                try:
                    while True:
                        data = a.recv(65536)
                        if not data:
                            break
                        b.sendall(data)
                except OSError:
                    pass
                finally:
                    for sock in (a, b):
                        try:
                            sock.shutdown(socket.SHUT_RDWR)
                        except OSError:
                            pass

            t = threading.Thread(target=pump, args=(upstream, self.request), daemon=True)
            t.start()
            pump(self.request, upstream)
            t.join(5)
            upstream.close()

    class Server(socketserver.ThreadingTCPServer):
        allow_reuse_address = True
        daemon_threads = True

    server = Server(('127.0.0.1', 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def free_port():
    import socket
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]


def run_browser(vm, out, negative):
    from playwright.sync_api import sync_playwright
    info = json.loads(vm.ssh(f'{GUEST}guest_checkins.py info').stdout.strip().splitlines()[-1])
    origin = info['origin']
    port = re.search(r':(\d+)', origin).group(1)
    local = free_port()
    tunnel = subprocess.Popen(['ssh', *core_ssh(), '-p', vm.port, '-N', '-L', f'{local}:127.0.0.1:{port}', vm.host],
                              stdin=subprocess.DEVNULL)
    proxy = start_proxy(local)
    rows, notes = {}, {}

    def sql(statement):
        return vm.ssh(f'{GUEST}guest_checkins.py sql "{statement}"').stdout.strip()

    def sweep():
        return json.loads(vm.ssh(f'{GUEST}guest_checkins.py sweep').stdout.strip().splitlines()[-1])

    try:
        import time
        time.sleep(2)
        with sync_playwright() as p:
            browser = p.chromium.launch(proxy={'server': f'http://127.0.0.1:{proxy.server_address[1]}', 'bypass': '<-loopback>'})
            ctx = browser.new_context(ignore_https_errors=True, viewport={'width': 1200, 'height': 1900})
            page = ctx.new_page()
            page.goto(origin + '/')
            status = page.evaluate("""async (body) => (await fetch('/api/auth/sign-in/email', {method: 'POST',
                headers: {'content-type': 'application/json'}, body: JSON.stringify(body)})).status""",
                                   {'email': info['email'], 'password': info['password']})
            assert status == 200, f'sign-in returned HTTP {status}'
            sql(f"DELETE FROM app.heartbeat_mutes WHERE owner_user_id = {OWNER} RETURNING 1")
            sql(f"DELETE FROM app.heartbeat_settings WHERE owner_user_id = {OWNER} RETURNING 1")
            # Reruns on a kept machine must not collide with the planted finding of an earlier run.
            sql(f"DELETE FROM app.heartbeat_findings WHERE owner_user_id = {OWNER} AND entity_key = 'dentist' RETURNING 1")

            def open_page():
                # A person reaches the page through Settings > Modules > Briefings and its cog.
                page.goto(origin + '/settings/modules?view=browse')
                page.get_by_role('link', name=re.compile('Briefings')).first.click()
                page.get_by_role('button', name='Briefings settings').click()
                frame = page.frame_locator('iframe.module-screen[src*="module=briefings"]').frame_locator('iframe#frame')
                # The heading also shows while loading, so wait for a control that needs the loaded data.
                frame.get_by_label('Check in automatically', exact=True).wait_for(state='attached', timeout=60000)
                return frame

            def flip(frame, label, want):
                box = frame.get_by_label(label, exact=True)
                if box.is_checked() != want:
                    frame.locator(f'label.jds-switch:has(input[aria-label="{label}"])').click()
                assert box.is_checked() == want, f'{label} did not switch'

            def checked(frame, label):
                return frame.get_by_label(label, exact=True).is_checked()

            f = open_page()
            page.screenshot(path=str(out / 'checkins-initial.png'))
            # settings-saved
            flip(f, 'Check in automatically', True)
            f.get_by_role('button', name='Every hour').click()
            flip(f, 'Check memory', False)
            if negative != 'source-not-saved':
                f.get_by_role('button', name='Save', exact=True).first.click()
                # Save leaves the page once nothing is unsaved.
                f.get_by_role('button', name='Save', exact=True).wait_for(state='detached', timeout=15000)
            f = open_page()
            same = (checked(f, 'Check in automatically') and not checked(f, 'Check memory')
                    and f.get_by_role('button', name='Every hour').get_attribute('aria-pressed') == 'true')
            stored = sql(f"SELECT enabled || ',' || cadence_minutes || ',' || (sources->>'memory') FROM app.heartbeat_settings WHERE owner_user_id = {OWNER}")
            rows['settings-saved'] = core.PASS if same and stored == 'true,60,false' else core.FAIL
            notes['settings-saved'] = f'page shows the saved choices: {same}; stored row: {stored!r}; wanted true,60,false'
            page.screenshot(path=str(out / 'checkins-saved.png'))

            # mute-roundtrip
            # A published check-in item is planted as the sweep would leave it; the mute itself is
            # made by the signed-in person through the app's own mute route, as the chat card does.
            import uuid
            tid, oid, fid, mid = (str(uuid.uuid4()) for _ in range(4))
            sql(f"WITH t AS (INSERT INTO app.chat_threads(id, owner_user_id, title) VALUES ('{tid}', {OWNER}, 'Check-in') RETURNING 1), "
                f"o AS (INSERT INTO app.heartbeat_occurrences(id, owner_user_id, settings_revision, started_at, finished_at, outcome, item_count) VALUES ('{oid}', {OWNER}, 1, now(), now(), 'message', 1) RETURNING 1), "
                f"f AS (INSERT INTO app.heartbeat_findings(id, owner_user_id, source, entity_key, episode_key, state, occurrence_id, updated_at) VALUES ('{fid}', {OWNER}, 'tasks', 'dentist', 'e1', 'published', '{oid}', now()) RETURNING 1) "
                f"INSERT INTO app.chat_messages(id, thread_id, owner_user_id, role, status, body, model_metadata) SELECT '{mid}', '{tid}', {OWNER}, 'assistant', 'stored', 'Dentist reminders', "
                f"jsonb_build_object('origin', jsonb_build_object('kind', 'heartbeat', 'version', 1, 'occurrenceId', '{oid}', 'intro', 'Hi', "
                f"'items', jsonb_build_array(jsonb_build_object('source', 'tasks', 'note', 'n', 'at', NULL, 'findingId', '{fid}', 'title', 'Dentist reminders')))) "
                f"FROM t, o, f RETURNING 1")
            made = page.evaluate("""async (id) => (await fetch('/api/me/heartbeat/mutes', {method: 'POST', headers: {'content-type': 'application/json'}, body: JSON.stringify({findingId: id})})).status""", fid)
            assert made == 200, f'mute route returned HTTP {made}'
            f = open_page()
            listed = f.get_by_text('Dentist reminders').count() == 1
            if negative != 'mute-not-removed':
                f.get_by_role('button', name='Unmute').click()
                f.get_by_text('Dentist reminders').wait_for(state='detached', timeout=15000)
            f = open_page()
            gone = f.get_by_text('Dentist reminders').count() == 0
            left = sql(f"SELECT count(*) FROM app.heartbeat_mutes WHERE owner_user_id = {OWNER}")
            rows['mute-roundtrip'] = core.PASS if listed and gone and left == '0' else core.FAIL
            notes['mute-roundtrip'] = f'listed: {listed}; gone after reload: {gone}; rows left: {left!r}'

            # off-stops-beats
            sql(f"UPDATE app.heartbeat_settings SET next_due_at = now() - interval '1 minute' WHERE owner_user_id = {OWNER} RETURNING 1")
            on = sweep()
            sql(f"UPDATE app.heartbeat_settings SET next_due_at = now() - interval '1 minute' WHERE owner_user_id = {OWNER} RETURNING 1")
            f = open_page()
            flip(f, 'Check in automatically', False)
            if negative != 'off-not-saved':
                f.get_by_role('button', name='Save', exact=True).first.click()
                f.get_by_role('button', name='Save', exact=True).wait_for(state='detached', timeout=15000)
            f = open_page()
            shows_off = not checked(f, 'Check in automatically')
            page.screenshot(path=str(out / 'checkins-off.png'))
            off = sweep()
            ok = on.get('queued') == 1 and off.get('queued') == 0 and (shows_off or negative == 'off-not-saved')
            rows['off-stops-beats'] = core.PASS if ok else core.FAIL
            notes['off-stops-beats'] = f'sweep queued {on.get("queued")} while on and {off.get("queued")} after switching off; wanted 1 and 0; page shows off: {shows_off}'
            # Phone width.
            page.set_viewport_size({'width': 390, 'height': 2100})
            open_page()
            page.screenshot(path=str(out / 'checkins-phone.png'), full_page=True)
            browser.close()
    finally:
        proxy.shutdown()
        tunnel.terminate()
        tunnel.wait(10)
    return rows, notes


def core_ssh():
    return ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']


def main():
    ap = argparse.ArgumentParser()
    for n in ('vm', 'package', 'fixture', 'commit', 'out'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--negative', choices=sorted(CONTROLS))
    ap.add_argument('--skip-setup', action='store_true')
    o = ap.parse_args()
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
        vm.scp(o.fixture, '~/p/instance-fixture')
        vm.ssh('chmod +x ~/p/instance-fixture')
    for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
        vm.scp(f, '~/p/rust-spike/cutover/parity/')
    if not o.skip_setup:
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_checkins.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
    rows, notes = run_browser(vm, out, o.negative)
    verdict, note = judge(rows, o.negative)
    (out / 'results.json').write_text(json.dumps({'commit': o.commit, 'negative': o.negative, 'verdict': verdict,
                                                  'note': note, 'rows': rows, 'detail': notes}, indent=1))
    for k in ROWS:
        print(k, rows.get(k), notes.get(k, ''))
    print(verdict, note)
    return core.EXIT[verdict]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
