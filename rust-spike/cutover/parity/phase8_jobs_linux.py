#!/usr/bin/env python3
"""phase8_jobs (part 6e): the job rows and the owner-only status route on one fresh VM.

  phase8_jobs_linux.py --vm USER@HOST [--port N] --package DEB --fixture BIN --out DIR \\
      [--negative wrong-task] [--skip-setup]

The guest signs up an owner, runs every registered job row against the live server, and checks that
a second account sees none of the owner's runs. --negative wrong-task makes the deferred-status row
read the wrong task, so it must fail. --skip-setup reuses the instance a first run made. Exit 0 pass, 1 fail, 3 incomplete.
"""
import argparse
import json
import tempfile
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402
import proof_fixtures  # noqa: E402
import job_rows_f5  # noqa: E402
import job_rows_proactive  # noqa: E402
import job_rows_model  # noqa: E402
import job_rows_model_features  # noqa: E402
import public_news_fixture  # noqa: E402

SSH = ['-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=/dev/null', '-o', 'LogLevel=ERROR']
GUEST = 'python3 ~/p/rust-spike/cutover/parity/'
WANTED = 'job:tasks:tasks-deferred-status'


class Vm:
    def __init__(self, host, port):
        self.host, self.port = host, str(port)

    def ssh(self, cmd, check=True, timeout=3600):
        return subprocess.run(['ssh', *SSH, '-p', self.port, self.host, cmd], check=check, text=True,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)

    def scp(self, src, dst):
        subprocess.run(['scp', '-q', *SSH, '-P', self.port, str(src), f'{self.host}:{dst}'], check=True)

    def tunnel(self, imap, smtp):
        """Puts the host's GreenMail on the guest's loopback, where the Proton preset looks."""
        return subprocess.Popen(['ssh', *SSH, '-p', self.port, '-N', '-o', 'ExitOnForwardFailure=yes',
                                 '-R', f'127.0.0.1:1143:127.0.0.1:{imap}', '-R', f'127.0.0.1:1025:127.0.0.1:{smtp}',
                                 self.host], stdin=subprocess.DEVNULL)


# Each stand-in control names the rows that must fail while the rest keep passing.
CONTROLS = {
    job_rows_model.CONTROL: set(job_rows_model.ROWS) | set(job_rows_model_features.ROWS),
    'stop-speech': {'job:meetings:meetings.recording-import'},
    'stop-feed': {'job:news:news-refresh', 'job:news:news-revalidate'},
    'live-grant': {'job:meetings:meetings.capture-maintenance'},
    'stop-model': {'job:host:chat.summarize-conversation', 'job:host:chat.embed-turn', 'job:host:chat.extract-facts', 'job:host:integrations.classifier-prepare', 'job:host:chat.heartbeat-beat', 'job:host:chat.scheduled-read', 'job:notes:notes.sync'},
}
# Controls for rows that need no stand-in. Each must fail its own row and no other.
ROW_CONTROLS = {'notes-unguarded': 'job:notes:notes.sync', 'facts-unguarded': 'job:host:chat.extract-facts', 'skip-enqueue': 'job:goals:goals-memory-sync', 'changed-briefing': 'job:goals:goals-memory-sync', 'heartbeat-unguarded': 'job:host:chat.heartbeat-beat', 'no-start-schedule': 'job:host:chat.heartbeat-sweep', 'read-unguarded': 'job:host:chat.scheduled-read',
                **job_rows_f5.CONTROL_ROWS, **{c: job_rows_proactive.ROW for c in job_rows_proactive.CONTROLS}}
FIXTURE_ROWS = ('job:meetings:meetings.recording-import', 'job:news:news-refresh', 'job:news:news-revalidate',
                'job:meetings:meetings.capture-maintenance', 'job:host:chat.summarize-conversation',
                'job:host:chat.embed-turn', 'job:host:chat.extract-facts', 'job:host:integrations.classifier-prepare', 'job:host:chat.heartbeat-beat', 'job:host:chat.heartbeat-sweep', 'job:host:chat.scheduled-read', 'job:host:chat.scheduled-read-bookkeeping', 'job:notes:notes.sync')


FIXTURE_ROWS += tuple(job_rows_model.ROWS) + tuple(job_rows_model_features.ROWS)


def start_fixtures(vm, out, seal):
    """Starts the host stand-ins, ships what the guest needs, tunnels them to the guest loopback and prepares the server."""
    speech, feed = proof_fixtures.Speech(), proof_fixtures.Feed(out)
    model = proof_fixtures.Model()
    control = proof_fixtures.Control(speech, feed, model)
    fx = {'speechPort': proof_fixtures.SPEECH_PORT, 'feedPort': proof_fixtures.FEED_PORT, 'controlPort': proof_fixtures.CONTROL_PORT,
          'feedHost': proof_fixtures.FEED_HOST, 'speechMarker': speech.marker, 'feedMarker': feed.marker,
          'modelPort': proof_fixtures.MODEL_PORT}
    note = Path(tempfile.mkdtemp(prefix='fx-', dir=out)) / 'fixtures.json'
    note.write_text(json.dumps(fx))
    vm.scp(note, '~/fixtures.json')
    vm.scp(feed.cert, '~/feed-cert.pem')
    vm.scp(seal, '~/p/seal-ai-credential')
    vm.ssh('chmod +x ~/p/seal-ai-credential')
    tunnel = subprocess.Popen(['ssh', *SSH, '-p', vm.port, '-N', '-o', 'ExitOnForwardFailure=yes',
                               '-R', f'127.0.0.1:{proof_fixtures.SPEECH_PORT}:127.0.0.1:{speech.port}',
                               '-R', f'127.0.0.1:{proof_fixtures.FEED_PORT}:127.0.0.1:{feed.port}',
                               '-R', f'127.0.0.1:{proof_fixtures.MODEL_PORT}:127.0.0.1:{model.port}',
                               '-R', f'127.0.0.1:{proof_fixtures.CONTROL_PORT}:127.0.0.1:{control.port}', vm.host],
                              stdin=subprocess.DEVNULL)
    try:
        end = time.monotonic() + 30
        while vm.ssh(f'timeout 2 bash -c "echo > /dev/tcp/127.0.0.1/{proof_fixtures.CONTROL_PORT}"', check=False).returncode != 0:
            assert tunnel.poll() is None and time.monotonic() < end, 'the fixture tunnel did not come up'
            time.sleep(1)
        r = vm.ssh(f'{GUEST}guest_jobs.py fixtures', check=False)
        assert r.returncode == 0, f'fixture setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
    except BaseException:
        tunnel.terminate()
        tunnel.wait(10)
        raise
    return tunnel


def main():
    ap = argparse.ArgumentParser()
    for n in ('vm', 'package', 'fixture', 'out'):
        ap.add_argument('--' + n, required=True)
    ap.add_argument('--port', default='22')
    ap.add_argument('--negative', choices=('wrong-task', 'guard-removed', *CONTROLS, *ROW_CONTROLS))
    ap.add_argument('--only', help='run only this row id, so other rows cannot mark the run incomplete')
    ap.add_argument('--seal', help='the seal-ai-credential binary; turns on the local stand-ins')
    ap.add_argument('--skip-setup', action='store_true')
    ap.add_argument('--public-news', action='store_true', help='synthetic public HTTPS RSS; release guard, no local web fixture')
    ap.add_argument('--mail-imap-port')
    ap.add_argument('--mail-smtp-port')
    o = ap.parse_args()
    if o.public_news:
        assert o.only in ('job:news:news-refresh', 'job:news:news-revalidate'), '--public-news needs one News row'
        assert not o.seal and not o.negative, '--public-news runs without local fixtures or their controls'
    out = Path(o.out)
    out.mkdir(parents=True, exist_ok=True)
    vm = Vm(o.vm, o.port)
    pkg, fixture = Path(o.package), Path(o.fixture)
    if not o.skip_setup:
        vm.ssh('mkdir -p ~/p/rust-spike/cutover/parity')
        for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
            vm.scp(f, '~/p/rust-spike/cutover/parity/')
        vm.ssh('mkdir -p ~/p/rust-spike/backup/data')
        vm.scp(core.CLASSIFICATION, '~/p/rust-spike/backup/data/')
        for m in sorted((core.ROOT / 'modules').glob('*/moss.module.json')):
            vm.ssh(f'mkdir -p ~/p/modules/{m.parent.name}')
            vm.scp(m, f'~/p/modules/{m.parent.name}/')
        vm.scp(pkg, '~/p/')
        vm.scp(fixture, '~/p/instance-fixture')
        vm.ssh('chmod +x ~/p/instance-fixture')
        r = vm.ssh(f'cd ~/p && {GUEST}guest_linux.py setup --package ~/p/{pkg.name} --fixture ~/p/instance-fixture --test-rule', check=False)
        assert r.returncode == 0, f'setup failed: {r.stdout[-300:]}{r.stderr[-300:]}'
        r = vm.ssh(f'{GUEST}guest_jobs.py owner', check=False)
        assert r.returncode == 0, f'owner failed: {r.stdout[-200:]}{r.stderr[-300:]}'
    else:
        for f in [*HERE.glob('*.py'), *HERE.glob('*.json')]:
            vm.scp(f, '~/p/rust-spike/cutover/parity/')
    vm.ssh('rm -f ~/jobs.json')
    flag = f' --negative {o.negative}' if o.negative else ''
    wanted = o.only or WANTED
    if o.only:
        flag += f' --only {o.only}'
    tunnel = None
    if o.mail_imap_port and o.mail_smtp_port:
        tunnel = vm.tunnel(o.mail_imap_port, o.mail_smtp_port)
        flag += ' --mail'
        end = time.monotonic() + 30
        while vm.ssh('timeout 2 bash -c "echo > /dev/tcp/127.0.0.1/1143"', check=False).returncode != 0:
            assert tunnel.poll() is None and time.monotonic() < end, 'the mail tunnel did not come up'
            time.sleep(1)
    fixtures = None
    public_feed = None
    try:
        if o.public_news:
            public_feed = public_news_fixture.make()
            config = out / 'public-news.json'
            config.write_text(json.dumps(public_feed))
            vm.scp(config, '~/public-news.json')
            flag += ' --public-news'
        if o.seal:
            fixtures = start_fixtures(vm, out, o.seal)
            flag += ' --fixtures'
        r = vm.ssh(f'{GUEST}guest_jobs.py rows --out ~/jobs.json{flag}', check=False)
    finally:
        for t in (tunnel, fixtures):
            if t:
                t.terminate()
                t.wait(10)
    (out / 'run.txt').write_text(r.stdout + r.stderr)
    got = vm.ssh('cat ~/jobs.json', check=False)
    res = json.loads(got.stdout) if got.returncode == 0 else {}
    (out / 'jobs.json').write_text(json.dumps(res, indent=1))
    by = {x['id']: x for x in res.get('rows', [])}
    iso = (res.get('isolation') or {}).get('status')
    if r.returncode not in (0, 1) or wanted not in by or iso is None or isinstance(res.get('kinds'), str) or not res.get('kinds'):
        verdict, note = core.INCOMPLETE, 'the guest did not finish or the server gave no kinds'
    elif not o.negative:
        any_fail = any(x['status'] == core.FAIL for x in by.values())
        verdict = core.PASS if by[wanted]['status'] == core.PASS and iso == core.PASS and not any_fail else core.FAIL
        note = ''
    elif o.negative in CONTROLS:
        ran = {i for i, x in by.items() if not str(x.get('reason', '')).startswith('not selected')}
        want = [i for i in CONTROLS[o.negative] if i in ran]
        right = (bool(want) and all(by.get(i, {}).get('status') == core.FAIL for i in want)
                 and all(by[i]['status'] == core.PASS for i in FIXTURE_ROWS if i not in want and i in ran) and iso == core.PASS)
        if o.negative == job_rows_model.CONTROL:
            right = right and all('effect removed;' in by[i].get('reason', '') for i in want)
        verdict = core.FAIL if right else core.INCOMPLETE
        note = 'control failed exactly the rows it targets' if right else 'control did not fail as expected'
    elif o.negative in ROW_CONTROLS:
        target = ROW_CONTROLS[o.negative]
        right = (by.get(target, {}).get('status') == core.FAIL and iso == core.PASS
                 and all(x['status'] != core.FAIL for i, x in by.items() if i != target))
        verdict = core.FAIL if right else core.INCOMPLETE
        note = 'control failed its own row and no other' if right else 'control did not fail as expected'
    elif o.negative == 'guard-removed':
        right = by[wanted]['status'] == core.PASS and iso == core.FAIL
        verdict = core.FAIL if right else core.INCOMPLETE
        note = 'control failed the isolation check' if right else 'control did not fail as expected'
    else:
        row = by[wanted]
        right = row['status'] == core.FAIL and 'result is missing' in row['reason'] and iso == core.PASS
        verdict = core.FAIL if right else core.INCOMPLETE
        note = 'control failed its own row for its own reason' if right else 'control did not fail as expected'
    (out / 'results.json').write_text(json.dumps({'negative': o.negative, 'verdict': verdict, 'note': note, 'rows': res.get('rows', []), 'isolation': res.get('isolation'),
                                               'publicFeed': {k: public_feed[k] for k in ('feedHost', 'feedSha256')} if public_feed else None}, indent=1))
    print(r.stdout.strip())
    print(verdict, note)
    return core.EXIT[verdict]


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as e:  # a broken VM is incomplete, never a verdict
        print(f'incomplete: {type(e).__name__}: {e}')
        sys.exit(core.EXIT[core.INCOMPLETE])
