"""Live proof for part 6u28s: one source switched off stops its cards, and a lower-case time zone reads as the
canonical zone.

Rows
  switch-off   calendar is switched off through the settings route. A refresh then raises the tasks card and no
               calendar card, and queues only the tasks scan.
  switch-on    calendar is switched back on. A refresh brings the calendar card back.
  briefing-zone  a new briefing is scheduled in "Europe/Paris" when the saved zone is written "europe/paris".
  zone         an overdue task is dated in the owner's saved zone. "asia/tokyo" and "Asia/Tokyo" must give the same
               text, and it must carry the Tokyo date, not the default zone's date.

Controls (each must fail the row it names)
  switch-not-saved  the switch-off request is never sent, so the calendar card appears.
  zone-unknown      the saved zone is an unknown name, so the scan falls back to the default zone.
  briefing-zone-unknown  the saved zone for the briefing is an unknown name, so it is not scheduled in Paris.
"""
import json
import secrets
import time
from datetime import datetime, timedelta, timezone
from zoneinfo import ZoneInfo

from parity_core import FAIL, PASS
import job_rows_proactive as base

SETTINGS = '/api/me/proactive-monitoring-settings'
ROWS = ('switch-off', 'switch-on', 'zone', 'briefing-zone')
CONTROLS = ('switch-not-saved', 'zone-unknown', 'briefing-zone-unknown')
CONTROL_ROW = {'switch-not-saved': 'switch-off', 'zone-unknown': 'zone', 'briefing-zone-unknown': 'briefing-zone'}
ZONE = 'Asia/Tokyo'


def _plant(sql, calendar_on):
    on = {'enabled': True, 'dailyCardCap': 3}
    off = {'enabled': False, 'dailyCardCap': 3}
    pref = {'version': 1, 'enabled': True,
            'sources': {'tasks': on, 'calendar': on if calendar_on else off, 'email': off, 'notes': off},
            'dailyCardCap': 8, 'updatedAt': '2026-01-01T00:00:00.000Z'}
    quiet = {'enabled': False, 'start': '00:00', 'end': '23:59', 'authority': 'canonical'}
    for key, value in (('proactive.monitoring.v1', pref), ('quiet-hours', quiet)):
        sql("INSERT INTO app.preferences(owner_user_id,key,value_json) SELECT id,'" + key + "','" + json.dumps(value) +
            "'::jsonb FROM app.users ORDER BY created_at LIMIT 1 ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json RETURNING 1")


def _set_zone(sql, zone):
    value = json.dumps({'timezone': zone, 'region': 'en-US', 'dateFormat': '24'})
    sql("INSERT INTO app.preferences(owner_user_id,key,value_json) SELECT id,'locale','" + value +
        "'::jsonb FROM app.users ORDER BY created_at LIMIT 1 ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json RETURNING 1")


def _slate(sql):
    # The queue keeps finished jobs, and a repeat refresh names the same job, so the old ones go too.
    for stmt in ('DELETE FROM app.proactive_cards', 'DELETE FROM app.proactive_monitor_state',
                 f"DELETE FROM moss_queue.jobs WHERE queue='{base.KIND}'"):
        sql(stmt + ' RETURNING 1')


def _refresh(client):
    s, body = client.call('POST', base.REFRESH, {})
    assert s in (200, 202), f'refresh returned HTTP {s}: {body}'
    return body.get('enqueued')


def _cards(client, token):
    s, body = client.call('GET', base.CARDS)
    assert s == 200, f'the cards route returned HTTP {s}'
    return [c for c in body['cards'] if token in (c.get('title') or '')]


def _wait_for(client, token, word, seconds):
    """The cards whose title holds `word`, once at least one is there (or the time runs out)."""
    end = time.monotonic() + seconds
    while True:
        got = [c for c in _cards(client, token) if word in c['title']]
        if got or time.monotonic() > end:
            return got
        time.sleep(3)


def _patch(client, calendar_enabled):
    s, body = client.call('PATCH', SETTINGS, {'sources': {'calendar': {'enabled': calendar_enabled}}})
    assert s == 200, f'the settings route returned HTTP {s}: {body}'
    assert body['settings']['sources']['calendar']['enabled'] is calendar_enabled, 'the switch was not saved'


def _overdue_summary(client, ctx, token, zone):
    sql = ctx['sql']
    _set_zone(sql, zone)
    _slate(sql)
    _refresh(client)
    got = _wait_for(client, token, 'File the', 60)
    return got[0]['summary'] if got else None


def run(client, ctx):
    sql, negative = ctx['sql'], ctx.get('negative')
    token = 'switchproof' + secrets.token_hex(3)
    base._clear(sql)
    sql('DELETE FROM app.preferences WHERE key=\'locale\' RETURNING 1')
    sql("DELETE FROM app.tasks WHERE title LIKE 'File the switchproof%' OR title LIKE 'Overdue switchproof%' RETURNING 1")
    # A calendar event only scores high enough for a card when it matches a priority anchor.
    base._plant_preferences(sql, False, None, anchor=token)
    _plant(sql, calendar_on=True)
    rows = {}
    # Tasks stay on throughout, so a calendar-only silence cannot be a dead scan.
    base._plant_tasks(client, ctx, token)
    start = base._same_local_day(datetime.now(timezone.utc), timedelta(minutes=45))
    owner = "(SELECT id FROM app.users ORDER BY created_at LIMIT 1)"
    sql(f"INSERT INTO app.connector_accounts(id,provider_id,owner_user_id,scopes,status,encrypted_secret) VALUES('{base.IDS['calendar_account']}','google-calendar',{owner},ARRAY['https://www.googleapis.com/auth/calendar'],'active','{{}}'::jsonb) ON CONFLICT (id) DO NOTHING RETURNING 1")
    sql("INSERT INTO app.calendar_events(id,connector_account_id,owner_user_id,title,starts_at,ends_at,location,external_id) "
        f"VALUES(gen_random_uuid(),'{base.IDS['calendar_account']}',{owner},'Review {token} plan','{start.isoformat()}','{(start + timedelta(hours=1)).isoformat()}','Room 4','switchproof-{token}') RETURNING 1")
    client.call('GET', '/api/shell')

    # switch-off
    if negative != 'switch-not-saved':
        _patch(client, False)
    _slate(sql)
    queued = _refresh(client)
    tasks_card = _wait_for(client, token, 'File the', 60)
    time.sleep(25)
    calendar_cards = [c for c in _cards(client, token) if 'Review' in c['title']]
    ok = bool(tasks_card) and not calendar_cards and queued == 1
    rows['switch-off'] = (PASS if ok else FAIL,
                          f'refresh queued {queued} scan(s); tasks card(s) {len(tasks_card)}; calendar card(s) {len(calendar_cards)}; wanted 1, 1, 0')

    # switch-on
    _patch(client, True)
    _slate(sql)
    queued = _refresh(client)
    back = _wait_for(client, token, 'Review', 60)
    rows['switch-on'] = (PASS if back and queued == 2 else FAIL,
                         f'refresh queued {queued} scan(s); calendar card(s) {len(back)}; wanted 2, 1+')

    # zone: only the tasks source, with an overdue task dated 20:00 UTC yesterday (Tokyo is already the next day)
    _patch(client, False)
    base._clear(sql)
    sql("DELETE FROM app.tasks WHERE title LIKE 'File the switchproof%' RETURNING 1")
    due = (datetime.now(timezone.utc) - timedelta(days=1)).replace(hour=20, minute=0, second=0, microsecond=0)
    s, made = client.call('POST', '/api/m/tasks/tasks', {'title': 'File the ' + token + ' report', 'priority': 5,
                                                         'dueAt': due.strftime('%Y-%m-%dT%H:%M:%S.000Z')})
    assert s in (200, 201), f'planting the overdue task returned HTTP {s}: {made}'
    day = due.astimezone(ZoneInfo(ZONE))
    want = f"{day.strftime('%b')} {day.day}, {day.year}"
    lower = _overdue_summary(client, ctx, token, 'nowhere/land' if negative == 'zone-unknown' else ZONE.lower())
    canonical = _overdue_summary(client, ctx, token, ZONE)
    ok = lower is not None and lower == canonical and lower.endswith(want)
    rows['zone'] = (PASS if ok else FAIL, f'lower-case zone: {lower!r}; canonical zone: {canonical!r}; wanted the same text ending in {want!r}')

    # briefing-zone: a new briefing is scheduled in the saved zone's proper spelling
    saved = 'nowhere/land' if negative == 'briefing-zone-unknown' else 'europe/paris'
    _set_zone(sql, saved)
    s, made = client.call('POST', '/api/m/briefings/definitions',
                          {'title': 'Zone proof ' + token, 'briefingType': 'morning', 'cadence': 'daily'})
    got = ((made.get('definition') or made) if isinstance(made, dict) else {}).get('scheduleMetadata', {}).get('timezone')
    rows['briefing-zone'] = (PASS if s in (200, 201) and got == 'Europe/Paris' else FAIL,
                             f'saved zone {saved!r}; new briefing HTTP {s}, scheduled in {got!r}; wanted \'Europe/Paris\'')
    return rows


def judge(rows, negative):
    """Verdict from the rows. Pure, so the controls are unit-testable."""
    by = {k: v[0] if isinstance(v, (list, tuple)) else v for k, v in rows.items()}
    if set(by) != set(ROWS):
        return 'incomplete', 'the guest did not report every row'
    if negative:
        target = CONTROL_ROW[negative]
        if by[target] == FAIL and all(by[r] == PASS for r in ROWS if r != target):
            return 'fail', 'control failed its row, as it must'
        return 'incomplete', 'control did not fail exactly its row'
    return ('pass', '') if all(s == PASS for s in by.values()) else ('fail', 'a row failed')
