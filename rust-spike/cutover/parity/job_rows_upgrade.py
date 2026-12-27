"""Job rows for the scheduled update check and its notice (part 6u31 and 6u32).

One scenario drives both rows. A signed release feed stands in for the release source. The saved schedule is
made due, the check runs, and the notice follows. The same release is then checked again. `ctx['up']` is the
feed (see guest_upgrade.py): `serve('new'|'old')` picks what it offers and `stop()` takes it away.
Controls: `stop-release-feed`, `older-release` and `feed-error` (the feed answers 503) must fail both rows.
"""
import time

import parity_core as core
from parity_core import FAIL, PASS, job_runs, judge_run, wait_job
from job_rows import advance_schedule

CHECK, NOTIFY = 'system.upgrade-check', 'system.upgrade-notify'
ROWS = {'job:host:' + CHECK, 'job:host:' + NOTIFY}
CONTROLS = ('stop-release-feed', 'older-release', 'feed-error')


def _record(ctx):
    got = ctx['sql']("SELECT value->>'version' || '|' || coalesce(value->>'notes','') FROM app.instance_settings WHERE key='latest_release'")
    return got[0].split('|', 1) if got else (None, None)


def _notices(ctx, version):
    return int(ctx['sql'](f"SELECT count(*) FROM app.notifications WHERE metadata->>'kind'='upgrade_available' AND metadata->>'version'='{version}'")[0])


_LAST = {}


def _finished(client, kind, before, deadline):
    try:
        return wait_job(client, kind, before, deadline=deadline)
    except AssertionError:
        _LAST[kind] = [(r['state'], r.get('failureCode')) for r in job_runs(client, kind) if r['id'] not in before]
        return None


def _scenario(client, ctx):
    if 'upgrade' in ctx:
        return ctx['upgrade']
    up, negative = ctx['up'], ctx.get('negative')
    out = ctx['upgrade'] = {'version': up.new_version}
    s, _ = client.call('GET', '/api/shell')
    assert s == 200, f'opening the app (which saves the update schedule) returned HTTP {s}'
    ctx['sql']("DELETE FROM app.instance_settings WHERE key='latest_release' RETURNING 1")
    ctx['sql']("DELETE FROM app.notifications WHERE metadata->>'kind'='upgrade_available' RETURNING 1")
    # A rerun on the same instance must start without an earlier notice job for this version.
    ctx['sql'](f"DELETE FROM moss_queue.jobs WHERE queue='{NOTIFY}' RETURNING 1")
    up.serve('old' if negative == 'older-release' else 'new')
    if negative == 'stop-release-feed':
        up.stop()
    if negative == 'feed-error':
        up.fail(503)
    before = {r['id'] for r in job_runs(client, CHECK)}
    before_notify = {r['id'] for r in job_runs(client, NOTIFY)}
    advance_schedule(ctx, 'host:' + CHECK)
    out['check'] = _finished(client, CHECK, before, 120)
    out['record'], out['notes'] = _record(ctx)
    out['notify'] = _finished(client, NOTIFY, before_notify, 45)
    out['notices_first'] = _notices(ctx, up.new_version)
    # The same release again must not add a second notice.
    before = {r['id'] for r in job_runs(client, CHECK)}
    before_notify = {r['id'] for r in job_runs(client, NOTIFY)}
    advance_schedule(ctx, 'host:' + CHECK)
    out['check_again'] = _finished(client, CHECK, before, 120)
    time.sleep(8)
    out['notify_again'] = len({r['id'] for r in job_runs(client, NOTIFY)} - before_notify)
    out['notices_second'] = _notices(ctx, up.new_version)
    return out


def job_upgrade_check(client, ctx):
    o = _scenario(client, ctx)
    if o['check'] is None:
        return FAIL, f'the scheduled check never finished; runs seen {_LAST.get(CHECK)}'
    ok = o['record'] == o['version'] and o.get('notes') == f"Notes for {o['version']}"
    return judge_run(o['check'], ok, f"stored version {o['record']!r} with notes {o.get('notes')!r}, the feed offered {o['version']!r}")


def job_upgrade_notify(client, ctx):
    o = _scenario(client, ctx)
    if o['notify'] is None:
        return FAIL, 'no notice run followed the check'
    ok = o['notices_first'] == 1 and o['notices_second'] == 1 and o['notify_again'] == 0
    return judge_run(o['notify'], ok, f"notices after the first check {o['notices_first']}, after the second {o['notices_second']}, "
                                      f"extra notice runs {o['notify_again']}; wanted 1, 1, 0")


core.JOB_ROWS.update({'job:host:' + CHECK: job_upgrade_check, 'job:host:' + NOTIFY: job_upgrade_notify})
