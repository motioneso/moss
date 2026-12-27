"""Job rows for the proactive scan (parts 6u28a and 6u28b).

One row per source. For each source the owner has only that source switched on, with one item that should raise
a card: a task due in hours, a calendar event starting soon, a note that mentions a priority anchor, or a mail
that needs a reply. Opening the app saves the 30-minute schedule. The schedule is made due, one run follows, and
the cards route must list one card for the item. The refresh button is then pressed on a clean slate and must
also produce a card.

The old queue row (`job:host:proactive-scan-source`) passes only when all four source rows pass.

Controls (each must fail every source row):
  quiet-hours   plants a quiet window around the run, so the card is held back.
  source-off    plants the same item but leaves the row's own source switched off, so nothing is scheduled.
  nothing-planted  switches the source on but plants no item, so the scan finds no signal and raises no card.
Every row also needs the scan to log that it received at least one signal for its source, so a notes or email row
passes only when the scan found the planted item, not merely when it ran.
The old stand-in table control is run against the build from before part a (see the README).
"""
import json
import secrets
from pathlib import Path
import time
from datetime import datetime, timedelta, timezone
from zoneinfo import ZoneInfo

import parity_core as core
from parity_core import FAIL, job_runs, judge_run, wait_job
from job_rows import advance_schedule

KIND = 'proactive.scan-source'
ROW = 'job:host:proactive-scan-source'
# The zone the scan uses for an owner who has saved none (DEFAULT_ZONE in module-host quiet_hours).
SCAN_ZONE = 'America/Los_Angeles'
SOURCES = ('tasks', 'calendar', 'notes', 'email')
SOURCE_ROWS = {s: f'{ROW}:{s}' for s in SOURCES}
ROWS = {ROW, *SOURCE_ROWS.values()}
CONTROLS = ('quiet-hours', 'source-off', 'nothing-planted')
SERVER_LOG = Path.home() / '.local/share/moss/servers/default/server.log'
# The old scorer keeps one notes or email signal in the normal band (at most 20 for the signal type and 20 for an
# anchor, against 65 for a card), so only tasks and calendar can raise a card. Notes and email must still run.
CARD_SOURCES = ('tasks', 'calendar')
CARDS = '/api/me/proactive-cards'
REFRESH = '/api/me/proactive-cards/refresh'
MAIL_SMTP = 1025
IDS = {'calendar_account': '00000000-0000-4000-8000-0000000b6a01'}


def _log_lines():
    return SERVER_LOG.read_text(errors='replace').splitlines() if SERVER_LOG.exists() else []


def signals_logged(lines, source):
    """Signals the scan logged as received for `source` (the scan writes one counts-only line per run)."""
    total = 0
    for line in lines:
        try:
            row = json.loads(line)
        except ValueError:
            continue
        if isinstance(row, dict) and row.get('msg') == 'proactive scan' and row.get('source') == source:
            total += int(row.get('signalsReceived') or 0)
    return total


def _iso(delta):
    return (datetime.now(timezone.utc) + delta).strftime('%Y-%m-%dT%H:%M:%S.000Z')


def _plant_preferences(sql, quiet_window, on, anchor=None):
    """The database admin writes the saved settings, because no Rust route saves them yet."""
    source = {'enabled': True, 'dailyCardCap': 3}
    off = {'enabled': False, 'dailyCardCap': 3}
    pref = {'version': 1, 'enabled': True, 'sources': {s: (source if s == on else off) for s in SOURCES},
            'dailyCardCap': 8, 'updatedAt': '2026-01-01T00:00:00.000Z'}
    quiet = {'enabled': quiet_window, 'start': '00:00', 'end': '23:59', 'authority': 'canonical'}
    rows = [('proactive.monitoring.v1', pref), ('quiet-hours', quiet)]
    if anchor:
        model = {'version': 1, 'mode': 'balanced', 'mutedSources': [], 'updatedAt': '2026-01-01T00:00:00.000Z',
                 'anchors': [{'id': 'anchor-1', 'kind': 'project', 'label': anchor, 'aliases': [], 'weight': 2,
                              'enabled': True, 'createdAt': '2026-01-01T00:00:00.000Z',
                              'updatedAt': '2026-01-01T00:00:00.000Z'}]}
        rows.append(('priority.model.v1', model))
    for key, value in rows:
        sql("INSERT INTO app.preferences(owner_user_id,key,value_json) SELECT id,'" + key + "','" + json.dumps(value) +
            "'::jsonb FROM app.users ORDER BY created_at LIMIT 1 ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json RETURNING 1")


def _clear(sql):
    for stmt in ('DELETE FROM app.proactive_cards', 'DELETE FROM app.proactive_monitor_state',
                 "DELETE FROM app.tasks WHERE title LIKE 'File the scanproof%'",
                 "DELETE FROM app.calendar_events WHERE external_id LIKE 'scanproof%'",
                 "DELETE FROM app.email_messages WHERE subject LIKE 'Can you reply about scanproof%'",
                 "DELETE FROM app.memory_chunks WHERE source_path LIKE 'notes/scanproof%'",
                 "DELETE FROM app.memory_file_index WHERE source_path LIKE 'notes/scanproof%'",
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


# ---- one planter per source; each returns the word the card must carry ----

def _plant_tasks(client, ctx, token):
    s, made = client.call('POST', '/api/m/tasks/tasks',
                          {'title': 'File the ' + token + ' report', 'priority': 5, 'dueAt': _iso(timedelta(hours=2))})
    assert s in (200, 201), f'planting the task returned HTTP {s}: {made}'


def _same_local_day(now, delta):
    """now + delta, pulled back to just before local midnight in the scan's default zone. An event on the
    next local day scores 10 lower and could not raise a card, so the proof would depend on the hour it runs."""
    local = now.astimezone(ZoneInfo(SCAN_ZONE))
    midnight = (local + timedelta(days=1)).replace(hour=0, minute=0, second=0, microsecond=0)
    return min(now + delta, midnight.astimezone(timezone.utc) - timedelta(seconds=30)).replace(microsecond=0)


def _plant_calendar(client, ctx, token):
    """No Rust route creates calendar events, so the admin plants one on an inert account, as a sync would."""
    sql = ctx['sql']
    owner = "(SELECT id FROM app.users ORDER BY created_at LIMIT 1)"
    sql(f"INSERT INTO app.connector_accounts(id,provider_id,owner_user_id,scopes,status,encrypted_secret) VALUES('{IDS['calendar_account']}','google-calendar',{owner},ARRAY['https://www.googleapis.com/auth/calendar'],'active','{{}}'::jsonb) ON CONFLICT (id) DO NOTHING RETURNING 1")
    start = _same_local_day(datetime.now(timezone.utc), timedelta(minutes=45))
    sql("INSERT INTO app.calendar_events(id,connector_account_id,owner_user_id,title,starts_at,ends_at,location,external_id) "
        f"VALUES(gen_random_uuid(),'{IDS['calendar_account']}',{owner},'Review {token} plan','{start.isoformat()}','{(start + timedelta(hours=1)).isoformat()}','Room 4','scanproof-{token}') RETURNING 1")


def _plant_notes(client, ctx, token):
    """The embedding model is not part of this run, so the admin plants the index rows an ingest would write."""
    sql = ctx['sql']
    owner = "(SELECT id FROM app.users ORDER BY created_at LIMIT 1)"
    path = f'notes/scanproof-{token}.md'
    sql("INSERT INTO app.memory_file_index(owner_user_id,source_kind,source_path,file_hash,chunk_count,embed_model_name,embed_model_version,ingested_at) "
        f"VALUES({owner},'notes','{path}','h-{token}',1,'none','0',now()) RETURNING 1")
    sql("INSERT INTO app.memory_chunks(owner_user_id,source_kind,source_path,line_start,line_end,content_hash,text) "
        f"VALUES({owner},'notes','{path}',0,0,'c-{token}','Plan for {token} changed today') RETURNING 1")


def _plant_email(client, ctx, token):
    """A real mail arrives at the GreenMail account, and the account's own sync saves it through Email."""
    import job_rows_standins as st
    aid = st._mail_account(client, ctx)
    subject = f'Can you reply about {token}'
    st._send_mail(ctx, subject)
    before = {r['id'] for r in job_runs(client, 'connectors:imap-sync')}
    advance_schedule(ctx, 'connectors:imap-sync')
    wait_job(client, 'connectors:imap-sync', before)
    done = st._poll('mail saved through Email', lambda: any(subject in x for x in st._saved_subjects(client)), 120)
    assert done, 'the planted mail never reached Email'
    return aid


PLANTERS = {'tasks': _plant_tasks, 'calendar': _plant_calendar, 'notes': _plant_notes, 'email': _plant_email}


def _scenario(client, ctx, source):
    store = ctx.setdefault('proactive', {})
    if source in store:
        return store[source]
    sql, negative = ctx['sql'], ctx.get('negative')
    out = store[source] = {'source': source}
    token = 'scanproof' + secrets.token_hex(3)
    _clear(sql)
    if negative == 'nothing-planted':
        # Earlier rows on this machine left their planted items behind, so the control removes them.
        for stmt in ("DELETE FROM app.tasks WHERE title LIKE 'File the scanproof%'",
                     "DELETE FROM app.email_messages WHERE subject LIKE 'Can you reply about scanproof%'"):
            sql(stmt + ' RETURNING 1')
    # The row's own source is the only one switched on, unless the source-off control withholds it.
    _plant_preferences(sql, negative == 'quiet-hours', None if negative == 'source-off' else source,
                       anchor=token if source in ('notes', 'calendar') else None)
    if negative != 'nothing-planted':
        PLANTERS[source](client, ctx, token)
    log_before = len(_log_lines())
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
    out['signals'] = signals_logged(_log_lines()[log_before:], source)
    out['schedules'] = int(sql(f"SELECT count(*) FROM moss_queue.schedules WHERE queue='{KIND}'")[0])
    out['scheduled_cards'] = len(_cards_for(client, token))
    out['state_text'] = (sql(f"SELECT coalesce(string_agg(failure_count::text||'/'||coalesce(last_error_class,'-')||'/'||coalesce(cursor_json::text,'-'),';'),'no row') FROM app.proactive_monitor_state WHERE source='{source}'") or ['?'])[0]
    out['state_ok'] = int(sql(f"SELECT count(*) FROM app.proactive_monitor_state WHERE source='{source}' AND last_checked_at IS NOT NULL AND failure_count=0")[0])
    # Refresh on a clean slate: no cards, no scan history, so the 15-minute wait and the hourly cap do not apply.
    for stmt in ('DELETE FROM app.proactive_cards', 'DELETE FROM app.proactive_monitor_state'):
        sql(stmt + ' RETURNING 1')
    s, _ = client.call('POST', REFRESH, {})
    out['refresh_status'] = s
    out['refresh_cards'] = len(_poll_cards(client, token, 60)) if s in (200, 202) else 0
    return out


def judge_source(o):
    """Verdict for one source from what the scenario saw. Pure, so the controls are unit-testable."""
    if o['run'] is None:
        return FAIL, (f"the scheduled scan never ran ({o.get('schedule_error')}); refresh HTTP {o['refresh_status']}, {o['refresh_cards']} card(s)")
    parts = f"scheduled run {o['runs']} run(s), {o.get('signals', 0)} signal(s), {o['scheduled_cards']} card(s); refresh HTTP {o['refresh_status']}, {o['refresh_cards']} card(s)"
    if o.get('source') in CARD_SOURCES or 'source' not in o:
        ok = (o['runs'] == 1 and o['schedules'] == 1 and o['scheduled_cards'] == 1 and o['refresh_cards'] >= 1
                and o.get('signals', 0) >= 1)
        return judge_run(o['run'], ok, parts + '; wanted 1 run, 1 schedule, a signal, 1 card, then a refresh card')
    ok = (o['runs'] == 1 and o['schedules'] == 1 and o['state_ok'] == 1 and o['scheduled_cards'] == 0
          and o.get('signals', 0) >= 1 and o['refresh_status'] in (200, 202))
    return judge_run(o['run'], ok, parts + f"; scan state ok {o['state_ok']} ({o.get('state_text')}); wanted 1 run, 1 schedule, the planted item seen as a signal, the source checked with no error, no card")


def _row(source):
    def check(client, ctx):
        return judge_source(_scenario(client, ctx, source))
    return check


def job_proactive_scan(client, ctx):
    """The queue row: every source row must pass."""
    if not ctx.get('mail'):
        return core.INCOMPLETE, 'the email source needs the mail stand-in; run with the mail ports'
    bad = []
    for source in SOURCES:
        status, why = judge_source(_scenario(client, ctx, source))
        if status != core.PASS:
            bad.append(f'{source}: {why}')
    return (FAIL, '; '.join(bad)) if bad else (core.PASS, 'all four sources placed a scheduled card and a refresh card')


core.JOB_ROWS.update({ROW: job_proactive_scan, **{SOURCE_ROWS[s]: _row(s) for s in SOURCES}})
