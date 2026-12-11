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
from job_rows import advance_schedule, release_delayed, _owner_id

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


def _mail_sync_idle(client):
    """True when no connectors:imap-sync run is waiting or running."""
    return all(r['state'] in ('completed', 'failed') for r in job_runs(client, 'connectors:imap-sync'))


def _settle_mail_sync(client, aid, prior, deadline=90, sleep=time.sleep, now=time.monotonic):
    """Waits until the sync that connecting kicked off has finished, so a row's own mail is the next thing a sync sees.
    One mail account exists per provider, so a second connect finds the account from an earlier run. Its saved finish
    time is old news, and the sync the connect queued would otherwise fetch the planted mail first (a refresh then counts
    0) or hold the queue slot a scheduled sync needs. Returns None when settled, else a plain reason."""
    end = now() + deadline
    while now() < end:
        finished = _account(client, aid).get('lastSyncFinishedAt')
        if finished and finished != prior and _mail_sync_idle(client):
            return None
        sleep(2)
    return 'the sync queued by connecting never finished'


def _mail_account(client, ctx):
    """One mail account per run, added with the run's login. A refused login fails the row."""
    if ctx.get('mail_acct'):
        return ctx['mail_acct']
    s, listed = client.call('GET', '/api/m/connectors/accounts')
    old = next((a for a in (listed.get('accounts') or []) if a.get('providerId') == core.MAIL_PROVIDER), {}) if s == 200 else {}
    prior = old.get('lastSyncFinishedAt')
    s, out = client.call('POST', '/api/m/connectors/imap/connect', {'providerId': core.MAIL_PROVIDER, **ctx['mail']})
    assert s == 201, f'adding the mail account returned HTTP {s}'
    aid = out['account']['id']
    why = _settle_mail_sync(client, aid, prior)
    assert why is None, why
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
    seen = bool(_poll('message', lambda: subject in _saved_subjects(client), 30))
    return judge_run(runs[kind], n >= 1 and seen, refresh_why(n, seen, state, aid, subject))


def refresh_why(n, seen, state, aid, subject):
    """Says which half failed: the count, the planted mail in Email, or the account missing from the refresh."""
    listed = [a.get('accountId', a.get('id')) for a in (state.get('accounts') or [])]
    return (f'{n} messages counted for the refresh (wanted at least 1); {subject} '
            f'{"was" if seen else "was not"} read back through Email; refresh status {state.get("status")}, '
            f'this account {"is" if aid in listed else "is not"} among its {len(listed)} accounts')


# ---- Google ----

def _google_signin(client, ctx, code='live-proof-code'):
    si = ctx['si']
    s, out = client.call('POST', '/api/m/connectors/google/authorize', {'clientId': si['googleId'], 'clientSecret': si['googleSecret']})
    assert s == 200, f'starting Google sign-in returned HTTP {s}'
    state = dict(p.split('=', 1) for p in out['authUrl'].split('?', 1)[1].split('&'))['state']
    s, done = client.call('POST', '/api/m/connectors/google/complete', {'redirectUrl': f'http://localhost:1/?code={code}&state={state}'})
    assert s == 201, f'finishing Google sign-in returned HTTP {s}'
    aid = done['account']['id']
    assert _poll('first sync', lambda: _account(client, aid).get('lastSyncStatus') == 'success', 120), 'the first Google sync never succeeded'
    s, _ = client.call('PATCH', f'/api/m/connectors/accounts/{aid}', {'scopes': ['https://www.googleapis.com/auth/gmail.modify', 'https://www.googleapis.com/auth/calendar']})
    assert s == 200, f'setting scopes returned HTTP {s}'
    s, _ = client.call('PUT', f'/api/m/connectors/accounts/{aid}/feature-grants', {'calendar': True})
    assert s == 200, f'turning Calendar on returned HTTP {s}'
    return aid


def _google_account(client, ctx):
    if not ctx.get('google_acct'):
        ctx['google_acct'] = _google_signin(client, ctx)
    return ctx['google_acct']


def _other_google(ctx, tag):
    """A second person with their own Google sign-in on the stand-in, made for one row. The sign-in used its own code,
    so the stand-in can revoke it without touching the owner's."""
    code = f'second-{tag}-{secrets.token_hex(3)}'
    _stand(ctx, 'google', f'issue-code {code}')
    _stand(ctx, 'google', f'event {marker("seed")} 3')
    second, uid = _second_account(ctx)
    aid = _google_signin(second, ctx, code)
    # Calendar is switched on after the first sync, so a second sync is what saves the events.
    _google_sync(second)
    _poll('second events', lambda: bool(_saved_titles(second)), 120)
    return second, uid, aid, code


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


def _plant_failed_sync(ctx, aid, error='sync-error'):
    """Plants an account whose last sync failed, as after a network drop. The row reads back through the accounts route."""
    ctx['sql'](f"UPDATE app.connector_accounts SET last_sync_status = 'failed', last_sync_error = '{error}' WHERE id = '{aid}'")


def job_google_sweep(client, ctx):
    """The half-hourly sweep leaves a healthy account alone, restarts the sync of an account whose last sync failed
    (the account reads back as synced, with the newly planted event saved), and does nothing harmful to a second person's
    account whose sign-in was revoked: that account reads back failed with auth-error, keeps its saved events, and gains none."""
    kind = 'connectors:google-sync-sweep'
    aid = _google_account(client, ctx)
    second, _, baid, bcode = _other_google(ctx, 'sweep')
    if not _saved_titles(second):
        return FAIL, 'the second account has no saved events to protect'
    syncs = lambda: {r['id'] for r in job_runs(client, 'connectors:google-sync')}
    # Healthy: no extra sync starts.
    seen, before = syncs(), {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    row = _account(client, aid)
    extra = syncs() - seen
    ok = row.get('status') == 'active' and row.get('lastSyncStatus') in ('success', 'partial') and not extra
    verdict, why = judge_run(run, ok, f"healthy account {row.get('status')}/{row.get('lastSyncStatus')}, {len(extra)} unexpected sync runs")
    if verdict != PASS:
        return verdict, why
    # A refused sign-in is not restarted: the sweep leaves an account whose last sync ended in auth-error alone.
    _plant_failed_sync(ctx, aid, 'auth-error')
    seen, before = syncs(), {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    time.sleep(10)
    row, extra = _account(client, aid), syncs() - seen
    verdict, why = judge_run(run, row.get('lastSyncError') == 'auth-error' and not extra,
                             f"account with a refused sign-in read {row.get('lastSyncStatus')}/{row.get('lastSyncError')}, {len(extra)} sync runs were started")
    if verdict != PASS:
        return verdict, why
    _google_sync(client)
    if not _poll('owner synced again', lambda: _account(client, aid).get('lastSyncStatus') == 'success', 120):
        return FAIL, 'the owner account did not sync again by hand after the auth-error control'
    # No recent sync for the owner, a revoked sign-in for the second person.
    title = marker('sweep-event')
    _stand(ctx, 'google', f'event {title} 2')
    owner_before, other_before = _saved_titles(client), _saved_titles(second)
    _stand(ctx, 'google', f'revoke-code {bcode}')
    _plant_failed_sync(ctx, aid)
    _plant_failed_sync(ctx, baid)
    if _account(client, aid).get('lastSyncStatus') != 'failed':
        return FAIL, 'the planted failed sync did not read back through the accounts route'
    seen, before = syncs(), {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    synced = _poll('restarted sync', lambda: _account(client, aid).get('lastSyncStatus') == 'success' and title in _saved_titles(client), 120)
    verdict, why = judge_run(run, bool(synced), f"owner account read {_account(client, aid).get('lastSyncStatus')}, new event saved: {title in _saved_titles(client)}")
    if verdict != PASS:
        return verdict, why
    if not (syncs() - seen):
        return FAIL, 'no sync run was queued for the account with a failed sync'
    # Revoked sign-in: reads back as the old app reported it, and nothing is lost or gained.
    broke = _poll('auth error', lambda: _account(second, baid).get('lastSyncError') == 'auth-error', 120)
    got = _account(second, baid)
    if not broke or got.get('lastSyncStatus') != 'failed':
        return FAIL, f"revoked account read {got.get('lastSyncStatus')}/{got.get('lastSyncError')}, wanted failed/auth-error"
    after = _saved_titles(second)
    if not other_before <= after or title in after:
        return FAIL, f'the revoked account lost saved events or gained the new one (lost {sorted(other_before - after)}, new event present {title in after})'
    if not owner_before <= _saved_titles(client):
        return FAIL, 'the owner lost saved events after the sweep'
    s1, mine = client.call('GET', '/api/m/connectors/accounts')
    s2, theirs = second.call('GET', '/api/m/connectors/accounts')
    mine_ids, their_ids = {a.get('id') for a in mine.get('accounts') or []}, {a.get('id') for a in theirs.get('accounts') or []}
    if s1 != 200 or s2 != 200 or baid in mine_ids or aid in their_ids:
        return FAIL, f'the accounts lists leak across people (owner sees second {baid in mine_ids}, second sees owner {aid in their_ids})'
    return PASS, ''


def _monitor_records(ctx, aids):
    out = {}
    for aid in aids:
        rows = ctx['sql'](f"SELECT owner_user_id::text || '|' || value_json::text FROM app.preferences WHERE key = 'connector.{aid}.monitor_status'")
        out[aid] = rows[0] if rows else None
    return out


def job_calendar_monitor(client, ctx):
    """The half-hourly check saves a health record under the owner for the owner's account (ok after a live read, nothing
    planned or created). A second person whose sign-in was revoked gets a gap record under their own name, and the
    saved events of both are unchanged by it."""
    kind = 'connectors:calendar-monitor'
    aid = _google_account(client, ctx)
    second, uid, baid, bcode = _other_google(ctx, 'monitor')
    title = marker('monitor-event')
    _stand(ctx, 'google', f'event {title} 0')
    _google_sync(client)
    if not _poll('event saved', lambda: title in _saved_titles(client), 120):
        return FAIL, 'the planted event was not saved before the check'
    owner_events = _saved_titles(client)
    owner_uid = (ctx['sql'](f"SELECT owner_user_id::text FROM app.connector_accounts WHERE id = '{aid}'") or [''])[0]
    _stand(ctx, 'google', f'revoke-code {bcode}')
    other_events = _saved_titles(second)
    ctx['sql'](f"DELETE FROM app.preferences WHERE key IN ('connector.{aid}.monitor_status', 'connector.{baid}.monitor_status')")
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    if not other_events:
        return FAIL, 'the second account has no saved events to protect'
    owner_ok = _poll('owner record', lambda: _monitor_records(ctx, [aid])[aid], 60)
    other_rec = _poll('other record', lambda: _monitor_records(ctx, [baid])[baid], 120)
    recs = _monitor_records(ctx, [aid, baid])
    owner = recs[aid] or ''
    other = recs[baid] or ''
    good = (bool(owner_ok) and '"status": "ok"' in owner and '"lastRunAt"' in owner and '"planned": 0' in owner and '"created": 0' in owner
            and owner.split('|', 1)[0] == owner_uid)
    verdict, why = judge_run(run, good, f'owner record {owner!r}')
    if verdict != PASS:
        return verdict, why
    if not other_rec or not other.startswith(uid + '|') or '"status": "ok"' in other or '"status": "gap"' not in other:
        return FAIL, f'the revoked account record was {other!r}, wanted one under its own owner with status gap'
    if title not in _saved_titles(client) or not owner_events <= _saved_titles(client) or not other_events <= _saved_titles(second):
        return FAIL, 'saved events changed during the check'
    return PASS, ''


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
        s, _ = client.call('PUT', f'/api/modules/finance/keys/plaid-keys/{field}', {'value': ctx['si'][key]}, timeout=300)
        if s != 200:
            return f'saving {field} through the Keys form returned HTTP {s}'
    return None


def _finance_text(client, path):
    # The first Finance call after an install can take minutes on a debug package.
    s, body = client.call('GET', path, timeout=300)
    return json.dumps(body) if s == 200 else ''


def job_finance_connect_poll(client, ctx):
    kind = 'finance:finance.connect-poll'
    bad = _save_plaid_keys(client, ctx)
    if bad:
        return FAIL, bad
    before = {r['id'] for r in job_runs(client, kind)}
    s, reply = client.call('POST', '/api/m/finance/finance/connect/start', {}, timeout=300)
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



def judge_digest(pref, planted_at):
    """The digest is mailed through the first active mail account. The watermark moves only after the mail
    server accepted the send, so a watermark at or after the planted notice proves the send."""
    sent = (pref or {}).get('lastDigestSentAt')
    if not sent:
        return FAIL, 'the digest watermark never moved, so no digest was sent'
    if sent < planted_at:
        return FAIL, f'the watermark {sent} is older than the planted notice {planted_at}'
    return PASS, ''


def job_digest_compose(client, ctx):
    """An unread notice is planted, the digest is turned on, and the compose schedule is made due. The digest mails the
    owner through the stand-in mail server, and the saved watermark moves past the notice."""
    kind = 'host:notifications.digest.compose'
    _mail_account(client, ctx)
    sql = ctx['sql']
    owner = _owner_id(ctx)
    title = marker('digest')
    planted_at = sql(f"INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,module_id) "
                     f"VALUES(gen_random_uuid(),NULL,'{owner}','{title}','digest body','chat') "
                     f"RETURNING to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')")[0]
    s, out = client.call('PUT', '/api/me/notification-digest-preference',
                         {'digest': {'enabled': True, 'cadence': 'daily', 'scheduleMetadata': {'targetTime': '07:00', 'timezone': 'UTC'}}})
    if s != 200:
        return FAIL, f'saving the digest setting returned HTTP {s}: {json.dumps(out)[:120]}'
    _stop_mail_if_asked(ctx)
    queue = "queue='notifications.digest.compose'"
    before = set(sql(f"SELECT id::text FROM moss_queue.jobs WHERE {queue}"))
    advance_schedule(ctx, kind)
    end, run = time.monotonic() + 180, None
    while time.monotonic() < end and run is None:
        rows = [r for r in sql(f"SELECT id::text||'|'||state||'|'||coalesce(failure_code,'') FROM moss_queue.jobs WHERE {queue}")
                if r.split('|')[0] not in before and r.split('|')[1] in ('completed', 'failed')]
        if rows:
            _, state, code = rows[0].split('|')
            run = {'state': state, 'failureCode': code or None}
        else:
            time.sleep(2)
    if run is None:
        return FAIL, 'the digest job never finished within 180s'
    raw = sql(f"SELECT value_json::text FROM app.preferences WHERE owner_user_id='{owner}' AND key='notifications:digest'")
    verdict, why = judge_digest(json.loads(raw[0]) if raw else {}, planted_at)
    return judge_run(run, verdict == PASS, why)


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
        did, job, rid = ctx['last_queue']
        status = json.dumps(client.call('GET', f'/api/m/briefings/definitions/{did}/runs/{rid}?jobId={job}')[1])[:600]
        plans = ctx['sql']("SELECT 'plans=' || (SELECT count(*) FROM app.day_plans) || ' blocks=' || (SELECT count(*) FROM app.day_plan_blocks) || ' ops=' || (SELECT count(*) FROM app.day_plan_operations)")
        sw = client.call('GET', '/api/m/calendar/source-behaviors')[1]
        st = client.call('GET', '/api/m/calendar/briefing-settings')[1]
        return FAIL, f'the briefing run reserved no automatic day plan; run {row}; switches {sw}; settings {st}; calendar tasks {_calendar_tasks(ctx, mark)}; job status {status}; plans {plans}'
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


# ---- Meetings recording notice (JS-515) ----

NOTICE_KIND = 'meetings:meetings.recording-notice'


def _make_meeting(client, word):
    """A meeting with one final transcript segment, made through the Meetings routes as the signed-in account."""
    s, made = client.call('POST', '/api/m/meetings/records', {'requestKey': str(uuid.uuid4()), 'title': 'notice proof ' + secrets.token_hex(3)})
    assert s in (200, 201), f'making the meeting returned HTTP {s}: {json.dumps(made)[:200]}'
    meeting = made['meeting']['id']
    batch = {'requestKey': str(uuid.uuid4()), 'expectedVersion': 0,
             'sources': [{'sourceId': 'mic', 'epoch': 1, 'kind': 'microphone', 'label': 'Microphone', 'startMs': 0, 'endMs': 1000}],
             'events': [{'cursor': 1, 'segment': {'meetingId': meeting, 'segmentId': 's1', 'sourceId': 'mic', 'epoch': 1, 'startMs': 10,
                                                  'endMs': 19, 'revision': 1, 'text': f'talk about the wind {word}', 'finality': 'final',
                                                  'provenance': 'transcription', 'speakerId': None}}],
             'stopCutoffMs': None}
    s, out = client.call('POST', f'/api/m/meetings/records/{meeting}/transcript', batch)
    assert s in (200, 201), f'saving the transcript returned HTTP {s}: {json.dumps(out)[:200]}'
    return meeting


def _read_recording(client, meeting):
    """Asks for the summary, which makes the model read the recording. Returns the HTTP status and body."""
    return client.call('POST', f'/api/m/meetings/records/{meeting}/outputs', {
        'requestKey': str(uuid.uuid4()), 'expectedOutputVersion': 0, 'expectedTranscriptRevision': 1,
        'expectedNotesRevision': 0, 'templateId': 'general', 'templateVersion': 1}, timeout=120)


def _notices_for(ctx, actor, meeting):
    """The messages this account can read in its chat store that point at the meeting. The packaged server has no chat
    runner, so the drawer route returns sample text. The stored messages are read as that account under the runtime
    role, so the row-level rules decide what it sees."""
    return ctx['sql'](f"SELECT body FROM app.chat_messages WHERE body LIKE '%/meetings?id={meeting}%'", 'jarvis_app_runtime', actor)


def _notice_diagnosis(ctx):
    """What the database holds when no notice shows, so a failed run explains itself."""
    rows = ctx['sql']("SELECT (SELECT count(*) FROM app.chat_module_notices) || ' notices, ' || (SELECT count(*) FROM app.chat_messages)"
                      " || ' messages, ' || (SELECT count(*) FROM app.meeting_recording_metadata) || ' recordings'")
    return f'; database holds {rows}'


def _notice_jobs(ctx):
    return int(ctx['sql']("SELECT count(*) FROM moss_queue.jobs WHERE queue LIKE '%.meetings.recording-notice'")[0])


def _second_account(ctx):
    """A second signed-in account. Sign-up closes once an owner exists, so the person is made in the database with the
    owner's password hash and signs in through the real route."""
    import guest_setup_writes as gsw
    owner = json.loads(gsw.ACCOUNT.read_text())
    other, email = str(uuid.uuid4()), f'notice-other-{secrets.token_hex(3)}@example.test'
    ctx['sql'](f"INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status)"
               f" VALUES ('{other}', 'Notice other', '{email}', false, now(), now(), false, 'active')")
    ctx['sql'](f"INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at)"
               f" SELECT gen_random_uuid(), '{other}', 'credential', '{other}', password, now(), now() FROM app.auth_accounts"
               f" WHERE user_id = (SELECT id FROM app.users WHERE email = '{owner['email']}') AND provider_id = 'credential'")
    second = gsw.client()
    s, _ = second.call('POST', '/api/auth/sign-in/email', {'email': email, 'password': owner['password']})
    assert s == 200, f'the second account sign-in returned HTTP {s}'
    return second, other


def job_meetings_recording_notice(client, ctx):
    """The model fixture reads a finished recording with a doubtful side. The product then queues the notice job, which
    posts one notice into the owner's Main chat, read back from the owner's stored chat messages. Controls: a transcript
    the model gives no reading for queues no notice, and a second account sees no notice and none of the owner's runs."""
    if not (ctx.get('fx') or {}).get('modelPort'):
        return INCOMPLETE, 'needs the model fixture (run with --seal)'
    missing = core.install_optional(client, ['meetings'])
    if missing:
        return FAIL, f'Meetings did not install: {missing}'
    from job_rows_fixtures import _plant_model_route
    _plant_model_route(ctx, ctx['fx'])
    owner = _owner_id(ctx)
    # Control one runs first: no reading, so no job and no notice.
    jobs0 = _notice_jobs(ctx)
    quiet = _make_meeting(client, 'NOREADING')
    s, body = _read_recording(client, quiet)
    time.sleep(10)
    # A recording summary needs the reading, so the product refuses this one. It must name the bad answer, which
    # shows the model was reached.
    code = body.get('code') if isinstance(body, dict) else None
    if s != 422 or code != 'meeting_output_rejected_schema_invalid':
        return FAIL, f'the no-reading summary should be refused as a bad answer (422 meeting_output_rejected_schema_invalid), got HTTP {s} {code}'
    if _notice_jobs(ctx) != jobs0 or _notices_for(ctx, owner, quiet):
        return FAIL, f'no model reading (summary HTTP {s} {code}) but a notice job was queued or a notice was posted'
    # The real path.
    meeting = _make_meeting(client, 'wind')
    before = {r['id'] for r in job_runs(client, NOTICE_KIND)}
    s, body = _read_recording(client, meeting)
    if s != 200:
        return FAIL, f'reading the recording returned HTTP {s}: {json.dumps(body)[:200]}'
    run = wait_job(client, NOTICE_KIND, before)
    posted = _poll('notice', lambda: _notices_for(ctx, owner, meeting), 30) or []
    verdict, why = judge_run(run, len(posted) == 1 and ' as work.' in posted[0] and 'The fixture is unsure of the side.' in posted[0],
                             f'wanted one notice with the fixture side and reason, found {len(posted)}: {posted}')
    if verdict != PASS:
        if not posted:
            why += _notice_diagnosis(ctx) + f'; job run {json.dumps(run)[:400]}'
        return verdict, why
    # Control two: another account sees no notice and none of the owner's runs.
    second, other = _second_account(ctx)
    seen = _notices_for(ctx, other, meeting)
    runs = [r for r in job_runs(second, NOTICE_KIND) if r['id'] == run['id']]
    if seen or runs:
        return FAIL, f'the second account saw {len(seen)} notices and {len(runs)} of the owner runs'
    return PASS, ''

STANDIN_ROWS['job:meetings:meetings.recording-notice'] = job_meetings_recording_notice
STANDIN_ROWS['job:host:notifications.digest.compose'] = job_digest_compose


GOOGLE_ROWS = {'job:connectors:google-sync', 'job:connectors:email-refresh-google', 'job:host:connectors.google-sync-continuation',
               'job:connectors:google-sync-sweep', 'job:connectors:calendar-monitor', 'job:host:connectors.email-refresh-account'}
MAIL_ROWS = {'job:connectors:imap-sync', 'job:connectors:email-refresh-imap', 'job:host:notifications.digest.compose'}
OUTLOOK_ROWS = {'job:connectors:outlook-calendar'}
PLAID_ROWS = {'job:finance:finance.connect-poll', 'job:finance:finance.sync-run'}
core.JOB_ROWS.update(STANDIN_ROWS)
