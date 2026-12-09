"""Job rows that need a stand-in outside service (part 6s): mail, Google and Outlook.

Each row plants a fresh random marker at the stand-in, starts the kind the way the product does, waits for the
run, then reads the marker back through the product's own Email or Calendar routes. A run that completes
without the marker fails. `ctx['si']` holds the per-run credentials and ports (see standins_host.py).
The Plaid rows save the stand-in keys through the admin Keys form route, then connect a bank and sync.
"""
import json
import re
import secrets
import smtplib
import time
import urllib.request
import uuid

import parity_core as core
from parity_core import FAIL, PASS, INCOMPLETE, job_runs, judge_run, wait_job
from job_rows import advance_schedule, release_delayed

CONTROL = 5395
MAIL_IMAP, MAIL_SMTP = 1143, 1025

def _control(path, line=''):
    req = urllib.request.Request(f'http://127.0.0.1:{CONTROL}{path}', data=line.encode(), method='POST')
    with urllib.request.urlopen(req, timeout=20) as r:
        assert r.status == 200


def _stand(ctx, name, line):
    _control(f'/cmd/{name}', line)


def marker(tag):
    return f'JS6S-{tag}-{secrets.token_hex(4)}'


def _poll(what, check, deadline=120):
    end = time.monotonic() + deadline
    while time.monotonic() < end:
        got = check()
        if got:
            return got
        time.sleep(2)
    return None


def _saved_subjects(client):
    s, body = client.call('GET', '/api/m/email/messages')
    return {m.get('subject', '') for m in (body.get('messages') or [])} if s == 200 else set()


def _saved_titles(client):
    s, body = client.call('GET', '/api/m/calendar/events')
    return {e.get('title', '') for e in (body.get('events') or [])} if s == 200 else set()


def _account(client, aid):
    s, body = client.call('GET', '/api/m/connectors/accounts')
    return next((a for a in (body.get('accounts') or []) if a.get('id') == aid), {}) if s == 200 else {}


# ---- mail ----

def _send_mail(ctx, subject):
    user = ctx['mail']['username']
    for attempt in range(12):
        try:
            with smtplib.SMTP('127.0.0.1', MAIL_SMTP, timeout=20) as s:
                s.sendmail('sender@greenmail.test', user, f'From: sender@greenmail.test\r\nTo: {user}\r\nSubject: {subject}\r\n\r\n{subject}\r\n')
            return
        except (smtplib.SMTPException, OSError):
            if attempt == 11:
                raise
            time.sleep(2)


def _stop_mail_if_asked(ctx):
    """The stop-greenmail control: the mail server goes away after the marker is planted."""
    if ctx.get('negative') == 'stop-greenmail':
        _control('/stop/mail')


def _mail_account(client, ctx):
    """One mail account per run, added with the run's login. A refused login fails the row."""
    if ctx.get('mail_acct'):
        return ctx['mail_acct']
    s, out = client.call('POST', '/api/m/connectors/imap/connect', {'providerId': core.MAIL_PROVIDER, **ctx['mail']})
    assert s == 201, f'adding the mail account returned HTTP {s}'
    aid = out['account']['id']
    done = _poll('first mail sync', lambda: _account(client, aid).get('lastSyncFinishedAt'), 90)
    assert done, 'the first mail sync never finished'
    ctx['mail_acct'] = aid
    return aid


def job_imap_sync(client, ctx):
    kind = 'connectors:imap-sync'
    aid = _mail_account(client, ctx)
    subject = marker('imap')
    _send_mail(ctx, subject)
    _stop_mail_if_asked(ctx)
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    ok = bool(_poll('message', lambda: subject in _saved_subjects(client), 30))
    return judge_run(run, ok, f'the planted message {subject} was not saved through Email')


def _refresh(client, ctx, kinds):
    """Asks for a refresh and returns (refresh state, runs by kind). Waits for every kind to finish."""
    before = {k: {r['id'] for r in job_runs(client, k)} for k in kinds}
    s, made = client.call('POST', '/api/m/connectors/email-refresh', {'idempotencyKey': str(uuid.uuid4())})
    assert s == 202, f'asking for a refresh returned HTTP {s}'
    runs = {k: wait_job(client, k, before[k]) for k in kinds}
    state = _poll('refresh', lambda: (lambda r: r if r.get('status') in ('succeeded', 'failed', 'partial') else None)(
        client.call('GET', '/api/m/connectors/email-refresh/' + made['refreshId'])[1]), 60) or {}
    return state, runs


def _refresh_upserts(state, account_id):
    for a in state.get('accounts') or []:
        if a.get('accountId', a.get('id')) == account_id:
            return (a.get('counts') or {}).get('emailUpserted', 0)
    return 0


def job_email_refresh_imap(client, ctx):
    kind = 'connectors:email-refresh-imap'
    aid = _mail_account(client, ctx)
    subject = marker('refresh-imap')
    _send_mail(ctx, subject)
    _stop_mail_if_asked(ctx)
    state, runs = _refresh(client, ctx, [kind])
    n = _refresh_upserts(state, aid)
    ok = n >= 1 and bool(_poll('message', lambda: subject in _saved_subjects(client), 30))
    return judge_run(runs[kind], ok, f'{n} messages counted for the refresh and {subject} not read back through Email')


# ---- Google ----

def _google_account(client, ctx):
    if ctx.get('google_acct'):
        return ctx['google_acct']
    si = ctx['si']
    s, out = client.call('POST', '/api/m/connectors/google/authorize', {'clientId': si['googleId'], 'clientSecret': si['googleSecret']})
    assert s == 200, f'starting Google sign-in returned HTTP {s}'
    state = dict(p.split('=', 1) for p in out['authUrl'].split('?', 1)[1].split('&'))['state']
    s, done = client.call('POST', '/api/m/connectors/google/complete', {'redirectUrl': f'http://localhost:1/?code=live-proof-code&state={state}'})
    assert s == 201, f'finishing Google sign-in returned HTTP {s}'
    aid = done['account']['id']
    assert _poll('first sync', lambda: _account(client, aid).get('lastSyncStatus') == 'success', 120), 'the first Google sync never succeeded'
    s, _ = client.call('PATCH', f'/api/m/connectors/accounts/{aid}', {'scopes': ['https://www.googleapis.com/auth/gmail.modify', 'https://www.googleapis.com/auth/calendar']})
    assert s == 200, f'setting scopes returned HTTP {s}'
    s, _ = client.call('PUT', f'/api/m/connectors/accounts/{aid}/feature-grants', {'calendar': True})
    assert s == 200, f'turning Calendar on returned HTTP {s}'
    ctx['google_acct'] = aid
    return aid


def _google_sync(client):
    s, _ = client.call('POST', '/api/m/connectors/google/sync', {}, timeout=120)
    assert s == 202, f'asking for a Google sync returned HTTP {s}'


def job_google_sync(client, ctx):
    kind = 'connectors:google-sync'
    _google_account(client, ctx)
    title, subject = marker('event'), marker('gmail')
    _stand(ctx, 'google', f'event {title} 2')
    _stand(ctx, 'google', f'message {subject}')
    before = {r['id'] for r in job_runs(client, kind)}
    _google_sync(client)
    run = wait_job(client, kind, before)
    ok = bool(_poll('both', lambda: title in _saved_titles(client) and subject in _saved_subjects(client), 120))
    return judge_run(run, ok, f'event {title} and message {subject} were not both saved')


def job_google_continuation(client, ctx):
    """More messages than one run reads (10 a run). The follow-up runs must read the rest."""
    kind = 'connectors:google-sync'
    _google_account(client, ctx)
    tag = marker('page')
    subjects = [f'{tag}-{i}' for i in range(25)]
    for s in subjects:
        _stand(ctx, 'google', f'message {s}')
    before = {r['id'] for r in job_runs(client, kind)}
    _google_sync(client)
    got = _poll('all', lambda: set(subjects) <= _saved_subjects(client), 240)
    runs = [r for r in job_runs(client, kind) if r['id'] not in before]
    done = [r for r in runs if r['state'] == 'completed']
    if not got:
        return FAIL, f'only part of the 25 planted messages were saved after {len(done)} runs'
    if len(done) < 3:
        return FAIL, f'all messages saved but only {len(done)} runs finished, so no follow-up run proved the page limit'
    return PASS, ''


def job_google_sweep(client, ctx):
    """A healthy account's sweep runs cleanly and starts no extra sync. The restart branch is not exercised."""
    kind = 'connectors:google-sync-sweep'
    aid = _google_account(client, ctx)
    syncs = {r['id'] for r in job_runs(client, 'connectors:google-sync')}
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    row = _account(client, aid)
    extra = [r for r in job_runs(client, 'connectors:google-sync') if r['id'] not in syncs]
    ok = row.get('status') == 'active' and row.get('lastSyncStatus') in ('success', 'partial') and not extra
    return judge_run(run, ok, f"account {row.get('status')}/{row.get('lastSyncStatus')}, {len(extra)} unexpected sync runs")


def job_calendar_monitor(client, ctx):
    kind = 'connectors:calendar-monitor'
    aid = _google_account(client, ctx)
    key = f'connector.{aid}.monitor_status'
    ctx['sql'](f"DELETE FROM app.preferences WHERE key = '{key}'")
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    saved = ctx['sql'](f"SELECT value_json::text FROM app.preferences WHERE key = '{key}'")
    ok = bool(saved) and '"lastRunAt"' in saved[0] and any(f'"status": "{v}"' in saved[0] for v in ('ok', 'degraded', 'gap'))
    return judge_run(run, ok, f'no saved monitor outcome after the run: {saved}')


def job_email_refresh_account(client, ctx):
    """One refresh across a mail and a Google account. Passes only when both halves ran and saved their marker."""
    if not ctx.get('si') or not ctx['si'].get('googleId'):
        return INCOMPLETE, 'mail half only: the Google half is proven on the debug build (E9)'
    kinds = ['connectors:email-refresh-imap', 'connectors:email-refresh-google']
    mail, google = _mail_account(client, ctx), _google_account(client, ctx)
    m_sub, g_sub = marker('both-imap'), marker('both-gmail')
    _send_mail(ctx, m_sub)
    _stand(ctx, 'google', f'message {g_sub}')
    _stop_mail_if_asked(ctx)
    state, runs = _refresh(client, ctx, kinds)
    bad = [k for k in kinds if runs[k]['state'] != 'completed']
    if bad:
        return FAIL, f'refresh run did not complete: {bad}'
    counts = (_refresh_upserts(state, mail), _refresh_upserts(state, google))
    ok = all(n >= 1 for n in counts) and bool(_poll('both', lambda: {m_sub, g_sub} <= _saved_subjects(client), 60))
    return judge_run(runs[kinds[0]], ok, f'counts mail/google {counts}; both markers must be saved')


# ---- Outlook ----

def job_outlook_calendar(client, ctx):
    kind = 'connectors:outlook-calendar'
    title = marker('outlook')
    if ctx.get('negative') == 'outlook-signed-out':
        _stand(ctx, 'outlook', 'sign-out')
    _stand(ctx, 'outlook', f'event {uuid.uuid4().hex[:8]} {title}')
    before = {r['id'] for r in job_runs(client, kind)}
    s, _ = client.call('POST', '/api/m/connectors/outlook-calendar/connect')
    assert s in (200, 202), f'connecting Outlook returned HTTP {s}'
    run = wait_job(client, kind, before)
    ok = bool(_poll('event', lambda: title in _saved_titles(client), 90))
    return judge_run(run, ok, f'event {title} was not saved to Calendar')


def job_email_refresh_google(client, ctx):
    kind = 'connectors:email-refresh-google'
    aid = _google_account(client, ctx)
    subject = marker('refresh-gmail')
    _stand(ctx, 'google', f'message {subject}')
    state, runs = _refresh(client, ctx, [kind])
    n = _refresh_upserts(state, aid)
    ok = n >= 1 and bool(_poll('message', lambda: subject in _saved_subjects(client), 60))
    return judge_run(runs[kind], ok, f'{n} messages counted and {subject} not read back through Email')


# ---- Plaid ----

def _save_plaid_keys(client, ctx):
    """Installs Finance the way the install screen does, then saves the stand-in keys through the Keys form route.
    Returns a failure text or None."""
    missing = core.install_optional(client, ['finance'])
    if missing:
        return f'Finance did not install: {missing}'
    for field, key in (('clientId', 'plaidId'), ('clientSecret', 'plaidSecret')):
        s, _ = client.call('PUT', f'/api/modules/finance/keys/plaid-keys/{field}', {'value': ctx['si'][key]})
        if s != 200:
            return f'saving {field} through the Keys form returned HTTP {s}'
    return None


def _finance_text(client, path):
    s, body = client.call('GET', path)
    return json.dumps(body) if s == 200 else ''


def job_finance_connect_poll(client, ctx):
    kind = 'finance:finance.connect-poll'
    bad = _save_plaid_keys(client, ctx)
    if bad:
        return FAIL, bad
    before = {r['id'] for r in job_runs(client, kind)}
    s, reply = client.call('POST', '/api/m/finance/finance/connect/start', {})
    if s not in (200, 201, 202):
        return FAIL, f'starting the bank connection returned HTTP {s} (a wrong key is refused here): {json.dumps(reply)[:200]}'
    _stand(ctx, 'plaid', 'finish')
    release_delayed(ctx, kind)
    run = wait_job(client, kind, before)
    private = ctx['si']['plaidPrivate']
    ok = bool(_poll('item', lambda: '"accounts": []' not in _finance_text(client, '/api/m/finance/finance/accounts')
                    and f'Merchant {private}' in _finance_text(client, '/api/m/finance/finance/transactions?month=2026-11'), 60))
    return judge_run(run, ok, 'no connected account and stored transaction after the poll')


def job_finance_sync_run(client, ctx):
    kind = 'finance:finance.sync-run'
    private = ctx['si']['plaidPrivate']
    if f'Merchant {private}' not in _finance_text(client, '/api/m/finance/finance/transactions?month=2026-11'):
        return FAIL, 'no bank is connected, so there is nothing to sync'
    _stand(ctx, 'plaid', 'new-tx')
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    ok = bool(_poll('tx', lambda: f'{private} 3' in _finance_text(client, '/api/m/finance/finance/transactions?month=2026-11'), 60))
    seen = _finance_text(client, '/api/m/finance/finance/transactions?month=2026-11').replace(private, '<P>')
    names = sorted({seen[max(0, m.start() - 12):m.end() + 8] for m in re.finditer(r'<P>', seen)})
    return judge_run(run, ok, f'the new bank transaction was not stored (stored: {names})')


STANDIN_ROWS = {
    'job:connectors:imap-sync': job_imap_sync,
    'job:connectors:email-refresh-imap': job_email_refresh_imap,
    'job:host:connectors.email-refresh-account': job_email_refresh_account,
    'job:connectors:google-sync': job_google_sync,
    'job:host:connectors.google-sync-continuation': job_google_continuation,
    'job:connectors:google-sync-sweep': job_google_sweep,
    'job:connectors:calendar-monitor': job_calendar_monitor,
    'job:connectors:email-refresh-google': job_email_refresh_google,
    'job:connectors:outlook-calendar': job_outlook_calendar,
    'job:finance:finance.connect-poll': job_finance_connect_poll,
    'job:finance:finance.sync-run': job_finance_sync_run,
}


# ---- Calendar day-plan apply (JS-511) ----

APPLY_KIND = 'calendar:calendar-day-plan-apply'


def _google_events(ctx):
    """Every event the Google stand-in holds, read back through the host control server."""
    req = urllib.request.Request(f'http://127.0.0.1:{CONTROL}/read/google', data=b'', method='POST')
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.loads(r.read())


def _set_writeback(client, mode):
    s, _ = client.call('PATCH', '/api/m/calendar/briefing-settings', {'prepTaskMode': mode, 'timeBlockMode': mode})
    assert s == 200, f'setting the briefing choices returned HTTP {s}'


def _set_planning(client, on):
    s, _ = client.call('PATCH', '/api/m/calendar/source-behaviors', {'planning': on})
    assert s == 200, f'setting the planning switch returned HTTP {s}'


def _written(ctx, marker_text):
    """Events the apply job wrote (id starts jap) that carry the marker. The planted source event has another id."""
    return [e for e in _google_events(ctx) if marker_text in json.dumps(e) and str(e.get('id', '')).startswith('jap')]


def _apply_runs(client):
    return {r['id'] for r in job_runs(client, APPLY_KIND)}


def _run_briefing(client, ctx, tag):
    """A real manual morning briefing for a fresh Google event whose title says it needs prep. Returns the run id and
    the marker. The briefing itself reserves the plan and queues the apply job."""
    mark = marker(tag)
    ctx['step'] = 'planting the event'
    _stand(ctx, 'google', f'event {mark} demo prep 1')
    ctx['step'] = 'asking for a Google sync'
    _google_sync(client)
    ctx['step'] = 'waiting for the event to save'
    assert _poll('event saved', lambda: any(mark in t for t in _saved_titles(client)), 120), 'the planted event was never saved'
    ctx['step'] = 'making the briefing'
    s, made = client.call('POST', '/api/m/briefings/definitions', {
        'title': f'Plan proof {mark}', 'briefingType': 'morning', 'cadence': 'manual',
        'selectedToolNames': ['tasks.list', 'calendar.listVisibleEvents', 'email.listVisibleMessages']}, timeout=240)
    assert s in (200, 201), f'making the briefing returned HTTP {s}: {json.dumps(made)[:200]}'
    did = made['definition']['id']
    ctx['step'] = 'starting the briefing run'
    s, queued = client.call('POST', f'/api/m/briefings/definitions/{did}/run', {}, timeout=240)
    assert s == 202, f'running the briefing returned HTTP {s}: {json.dumps(queued)[:200]}'
    ctx['last_queue'] = (did, queued.get('jobId'), queued['runId'])
    return queued['runId'], mark


def _finished(ctx, run_id):
    """Waits until the briefing run is stored, then a little longer so any queued apply job would have run."""
    assert _poll('briefing run stored', lambda: ctx['sql'](f"SELECT 1 FROM app.briefing_runs WHERE id = '{run_id}'"), 420), 'the briefing run was never stored'
    time.sleep(30)


def _plan_reserved(ctx, run_id):
    got = ctx['sql'](f"SELECT coalesce(source_metadata->'dayPlanAuto'->>'operationId','') FROM app.briefing_runs WHERE id = '{run_id}'")
    return got[0] if got else ''


def _calendar_tasks(ctx, mark):
    return int(ctx['sql'](f"SELECT count(*) FROM app.tasks WHERE source = 'calendar' AND title LIKE '%{mark}%'")[0])


def job_calendar_day_plan_apply(client, ctx):
    try:
        return _apply_row(client, ctx)
    except Exception as e:
        return FAIL, f"failed while {ctx.get('step', 'setting up')}: {type(e).__name__}: {e}"


def _apply_row(client, ctx):
    """A real manual briefing run reserves the automatic day plan and the apply job writes one Google event at the
    stand-in. Controls: planning off reserves nothing; a second real account with automatic choices changes nothing
    for the owner, whose own choices stay on suggest."""
    from job_rows_fixtures import _plant_model_route, _fx, _second_account
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = APPLY_KIND
    _google_account(client, ctx)
    _plant_model_route(ctx, fx)
    # Pass case.
    _set_planning(client, True)
    _set_writeback(client, 'auto')
    before = _apply_runs(client)
    run_id, mark = _run_briefing(client, ctx, 'apply-on')
    op = _poll('reserved plan', lambda: _plan_reserved(ctx, run_id), 420)
    if not op:
        row = ctx['sql'](f"SELECT status || ' / ' || left(coalesce(source_metadata::text,''), 700) FROM app.briefing_runs WHERE id = '{run_id}'")
        import subprocess
        logs = subprocess.run(['journalctl', '--user', '--no-pager', '-n', '4000'], capture_output=True, text=True).stdout.splitlines()
        hits = [l[-300:] for l in logs if any(w in l.lower() for w in ('reserve', 'day plan', 'day-plan', 'denied', 'not available', 'panic', 'error')) and 'JS6S' not in l][-8:]
        errs = ctx['sql']("SELECT left(to_jsonb(e)::text, 400) FROM app.moss_error_log e ORDER BY 1 DESC LIMIT 3")
        did, job, rid = ctx['last_queue']
        status = json.dumps(client.call('GET', f'/api/m/briefings/definitions/{did}/runs/{rid}?jobId={job}')[1])[:600]
        sig = f'job status {status}; log hits {hits[-3:]}; error rows {errs}'
        plans = ctx['sql']("SELECT 'plans=' || (SELECT count(*) FROM app.day_plans) || ' blocks=' || (SELECT count(*) FROM app.day_plan_blocks) || ' ops=' || (SELECT count(*) FROM app.day_plan_operations)")
        sw = client.call('GET', '/api/m/calendar/source-behaviors')[1]
        st = client.call('GET', '/api/m/calendar/briefing-settings')[1]
        return FAIL, f'the briefing run reserved no automatic day plan; run {row}; switches {sw}; settings {st}; calendar tasks {_calendar_tasks(ctx, mark)}; signals {sig}; plans {plans}'
    run = wait_job(client, kind, before)
    wrote = _poll('stand-in event', lambda: _written(ctx, mark), 60)
    if _calendar_tasks(ctx, mark) != 1:
        return FAIL, f'wanted one calendar task for the prep signal, found {_calendar_tasks(ctx, mark)}'
    verdict, why = judge_run(run, len(wrote or []) == 1, f'wanted one written event at the stand-in, found {wrote}')
    if verdict != PASS:
        return verdict, why
    # Control one: planning off. The briefing runs, reserves nothing and writes nothing.
    _set_planning(client, False)
    before = _apply_runs(client)
    run_id, mark_off = _run_briefing(client, ctx, 'apply-off')
    _finished(ctx, run_id)
    if _plan_reserved(ctx, run_id) or _written(ctx, mark_off) or _apply_runs(client) - before:
        return FAIL, 'planning off: a plan was reserved or an event written'
    # Control two: a real second account holds automatic choices. The owner's own choices stay on suggest.
    _set_planning(client, True)
    _set_writeback(client, 'suggest')
    other, _ = _second_account(ctx)
    ctx['sql'](f"INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES('{other}','calendar.briefing-settings',"
               "'{\"prepTaskMode\":\"auto\",\"timeBlockMode\":\"auto\"}'::jsonb) RETURNING 1")
    before = _apply_runs(client)
    run_id, mark_other = _run_briefing(client, ctx, 'apply-other')
    _finished(ctx, run_id)
    refused = ctx['sql'](f"SELECT count(*) FROM app.tasks WHERE source='calendar' AND owner_user_id='{other}'")[0]
    if _plan_reserved(ctx, run_id) or _written(ctx, mark_other) or _calendar_tasks(ctx, mark_other) or _apply_runs(client) - before or int(refused):
        return FAIL, 'other account: its automatic choices changed the owner\'s briefing'
    return PASS, 'the other account holds automatic choices, but the owner\'s briefing read its own suggest choices: no task, no plan, no event'

STANDIN_ROWS['job:calendar:calendar-day-plan-apply'] = job_calendar_day_plan_apply


GOOGLE_ROWS = {'job:connectors:google-sync', 'job:connectors:email-refresh-google', 'job:host:connectors.google-sync-continuation',
               'job:connectors:google-sync-sweep', 'job:connectors:calendar-monitor', 'job:host:connectors.email-refresh-account'}
MAIL_ROWS = {'job:connectors:imap-sync', 'job:connectors:email-refresh-imap'}
OUTLOOK_ROWS = {'job:connectors:outlook-calendar'}
PLAID_ROWS = {'job:finance:finance.connect-poll', 'job:finance:finance.sync-run'}
core.JOB_ROWS.update(STANDIN_ROWS)
