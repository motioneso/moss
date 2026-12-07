"""Job row for the proactive scan (part 6u28a).

One owner has the tasks source on and one task due within hours. Opening the app saves the 30-minute schedule.
The schedule is made due, one run follows, and Today's cards route must list one card for that task. The refresh
button is then pressed on a clean slate and must also produce a card.
Controls: `quiet-hours` plants a quiet window around the run, so the card is held back and both parts fail.
The old stand-in table control is run against the build from before this part (see the README).
"""
import json
import secrets
import time
from datetime import datetime, timedelta, timezone

import parity_core as core
from parity_core import FAIL, job_runs, judge_run, wait_job
from job_rows import advance_schedule

KIND = 'proactive.scan-source'
ROW = 'job:host:proactive-scan-source'
ROWS = {ROW}
CONTROLS = ('quiet-hours',)
CARDS = '/api/me/proactive-cards'
REFRESH = '/api/me/proactive-cards/refresh'


def _plant_preferences(sql, quiet_window):
    source = {'enabled': True, 'dailyCardCap': 3}
    pref = {'version': 1, 'enabled': True, 'sources': {s: source for s in ('tasks', 'calendar', 'email', 'notes')},
            'dailyCardCap': 8, 'updatedAt': '2026-01-01T00:00:00.000Z'}
    quiet = {'enabled': quiet_window, 'start': '00:00', 'end': '23:59', 'authority': 'canonical'}
    for key, value in (('proactive.monitoring.v1', pref), ('quiet-hours', quiet)):
        sql("INSERT INTO app.preferences(owner_user_id,key,value_json) SELECT id,'" + key + "','" + json.dumps(value) +
            "'::jsonb FROM app.users ORDER BY created_at LIMIT 1 ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json RETURNING 1")


def _clear(sql):
    for stmt in ('DELETE FROM app.proactive_cards', 'DELETE FROM app.proactive_monitor_state',
                 f"DELETE FROM moss_queue.jobs WHERE queue='{KIND}'", f"DELETE FROM moss_queue.schedules WHERE queue='{KIND}'"):
        sql(stmt + ' RETURNING 1')


def _cards_for(client, token):
    s, body = client.call('GET', CARDS)
    assert s == 200, f'the cards route returned HTTP {s}'
    return [c for c in body['cards'] if token in (c.get('title') or '') or token in (c.get('summary') or '')]


def _poll_cards(client, token, seconds):
    end = time.monotonic() + seconds
    found = _cards_for(client, token)
    while not found and time.monotonic() < end:
        time.sleep(3)
        found = _cards_for(client, token)
    return found


def _scenario(client, ctx):
    if 'proactive' in ctx:
        return ctx['proactive']
    sql, negative = ctx['sql'], ctx.get('negative')
    out = ctx['proactive'] = {}
    token = 'scanproof' + secrets.token_hex(3)
    quiet = negative == 'quiet-hours'
    _clear(sql)
    _plant_preferences(sql, quiet)
    due = (datetime.now(timezone.utc) + timedelta(hours=2)).strftime('%Y-%m-%dT%H:%M:%S.000Z')
    s, made = client.call('POST', '/api/m/tasks/tasks', {'title': 'File the ' + token + ' report', 'priority': 5, 'dueAt': due})
    assert s in (200, 201), f'planting the task returned HTTP {s}: {made}'
    s, _ = client.call('GET', '/api/shell')
    assert s == 200, f'opening the app (which saves the scan schedule) returned HTTP {s}'
    before = {r['id'] for r in job_runs(client, KIND)}
    try:
        advance_schedule(ctx, 'host:' + KIND)
        out['run'] = wait_job(client, KIND, before, deadline=120)
    except AssertionError as e:
        out['run'] = None
        out['schedule_error'] = str(e)
    out['runs'] = len({r['id'] for r in job_runs(client, KIND)} - before)
    out['schedules'] = int(sql(f"SELECT count(*) FROM moss_queue.schedules WHERE queue='{KIND}'")[0])
    out['scheduled_cards'] = len(_cards_for(client, token))
    # Refresh on a clean slate: no cards, no scan history, so the 15-minute wait and the hourly cap do not apply.
    for stmt in ('DELETE FROM app.proactive_cards', 'DELETE FROM app.proactive_monitor_state'):
        sql(stmt + ' RETURNING 1')
    s, _ = client.call('POST', REFRESH, {})
    out['refresh_status'] = s
    out['refresh_cards'] = len(_poll_cards(client, token, 60)) if s in (200, 202) else 0
    return out


def job_proactive_scan(client, ctx):
    o = _scenario(client, ctx)
    if o['run'] is None:
        return FAIL, (f"the scheduled scan never ran ({o.get('schedule_error')}); refresh HTTP {o['refresh_status']}, {o['refresh_cards']} card(s)")
    parts = f"scheduled run {o['runs']} run(s), {o['scheduled_cards']} card(s); refresh HTTP {o['refresh_status']}, {o['refresh_cards']} card(s)"
    ok = o['runs'] == 1 and o['schedules'] == 1 and o['scheduled_cards'] == 1 and o['refresh_cards'] >= 1
    return judge_run(o['run'], ok, parts + '; wanted 1 run, 1 schedule, 1 card, then a refresh card')


core.JOB_ROWS.update({ROW: job_proactive_scan})
