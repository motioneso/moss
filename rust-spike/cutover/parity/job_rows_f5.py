"""Job rows for kinds that had a Rust job but no row (JS-546, F5 of the phase 8 gap report).

chat.archive-day            plants one chat day and queues the job, then reads the archive file from the notes folder.
chat.notify-reminder        plants one delivered reminder and queues the job, then reads the notification it makes.
connectors.email-refresh-dispatch
                            the old dispatch step lives inside the Rust sweep. The row asks for a refresh, makes the
                            sweep due, and requires the dispatch it makes (an imap refresh run) to finish the refresh.

Both host rows queue the job directly, as the other host rows do (`_start_host_job`), because the real triggers
(a closed chat day, a delivered reminder) need a chat model that the packaged server does not ship.
Controls (`ctx['negative']`): `archive-off` leaves the archive setting off, `reminder-not-delivered` leaves the
reminder undelivered, `no-dispatch` disables the sweep schedule so nothing dispatches. Each must fail its own row.
"""
import json
import os
import secrets
import time
import uuid

import parity_core as core
from parity_core import FAIL, INCOMPLETE, PASS, job_runs, judge_run, wait_job
from job_rows import _owner_id, _mail_account, advance_schedule
from job_rows_fixtures import _q, _start_host_job, _finished

ARCHIVE_FOLDER = 'ParityChats'
MARKER = '<!-- moss-chat-archive:v1 -->'
DEFAULT_ZONE = 'America/Los_Angeles'
PERSON_TEXT = 'A note the person wrote. The archive must never touch it.\n'


def judge_archive(day, mine, person, person_before, user_text, reply_text):
    """Verdict from what the archive left behind. `mine` and `person` are file texts or None.
    Pure, so the controls are unit-testable."""
    if mine is None:
        return FAIL, f'no archive file was written for {day}'
    if not mine.startswith(MARKER):
        return FAIL, 'the archive file does not start with the chat-archive marker'
    for want in (f'**user:** {user_text}', f'**assistant:** {reply_text}'):
        if want not in mine:
            return FAIL, f'the archive file is missing the line {want!r}'
    if person != person_before:
        return FAIL, 'the person\'s own file for the same day was changed'
    return PASS, ''


def _notes_root(client):
    """The linked notes folder, linked first when none is."""
    s, saved = client.call('GET', '/api/m/notes/notes-source')
    path = saved.get('path') if s == 200 else None
    if path:
        return path, None
    s, listing = client.call('GET', '/api/m/notes/notes-source/directories')
    if s != 200 or not listing.get('directories'):
        return None, f'no notes root offered: HTTP {s}'
    path = os.path.join(listing['directories'][0]['path'], 'job-notes')
    os.makedirs(path, exist_ok=True)
    s, out = client.call('PUT', '/api/m/notes/notes-source', {'path': path})
    if s != 200:
        return None, f'linking the notes folder returned HTTP {s}: {json.dumps(out)[:120]}'
    return path, None


def _local_day(ctx, owner):
    """(zone, 'YYYY-MM-DD', days since 1970) for the owner's today, in the zone the job reads."""
    sql = ctx['sql']
    zone = (sql(f"SELECT coalesce((SELECT nullif(value_json->>'timezone','') FROM app.preferences "
                f"WHERE owner_user_id = {_q(owner)} AND key = 'locale'), '{DEFAULT_ZONE}')") or [DEFAULT_ZONE])[0]
    got = sql(f"SELECT to_char((now() AT TIME ZONE {_q(zone)})::date, 'YYYY-MM-DD') || '/' || "
              f"((now() AT TIME ZONE {_q(zone)})::date - date '1970-01-01')::text")[0]
    day, number = got.split('/')
    return zone, day, int(number)


def _read(path):
    try:
        with open(path, encoding='utf-8') as f:
            return f.read()
    except FileNotFoundError:
        return None


def job_chat_archive_day(client, ctx):
    """A chat day with one user turn and one reply, and a file of the person's already on the day's name.
    The job must write the day's archive beside it, with both turns, and leave the person's file as it was."""
    kind = 'chat.archive-day'
    sql = ctx['sql']
    root, why = _notes_root(client)
    if not root:
        return FAIL, why
    owner = _owner_id(ctx)
    zone, day, number = _local_day(ctx, owner)
    on = 'false' if ctx.get('negative') == 'archive-off' else 'true'
    sql(f"INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES({_q(owner)},'chat-archive.enabled','{on}'::jsonb),"
        f"({_q(owner)},'chat-archive.folder','\"{ARCHIVE_FOLDER}\"'::jsonb) "
        f"ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json = EXCLUDED.value_json RETURNING 1")
    tag = secrets.token_hex(3)
    user_text, reply_text = f'archive proof question {tag}', f'archive proof answer {tag}'
    thread = str(uuid.uuid4())
    sql(f"INSERT INTO app.chat_threads(id,owner_user_id,title) VALUES({_q(thread)},{_q(owner)},'archive proof {tag}') RETURNING 1")
    for n, (role, body) in enumerate((('user', user_text), ('assistant', reply_text))):
        sql(f"INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,created_at) VALUES({_q(str(uuid.uuid4()))},"
            f"{_q(thread)},{_q(owner)},{_q(role)},'stored',{_q(body)},"
            f"(date {_q(day)} + time '12:00' + interval '{n} minute') AT TIME ZONE {_q(zone)}) RETURNING 1")
    folder = os.path.join(root, ARCHIVE_FOLDER)
    os.makedirs(folder, exist_ok=True)
    person_path, mine_path = os.path.join(folder, f'{day}.md'), os.path.join(folder, f'{day} (moss).md')
    for p in (person_path, mine_path):
        if os.path.exists(p):
            os.remove(p)
    with open(person_path, 'w', encoding='utf-8') as f:
        f.write(PERSON_TEXT)
    before = {r['id'] for r in job_runs(client, kind)}
    _start_host_job(ctx, kind, {'localDate': number})
    run = _finished(client, kind, before, 150)
    if run is None:
        return FAIL, 'no run of the archive job ended'
    verdict, why = judge_run(run, True)
    if verdict != PASS:
        return verdict, why
    verdict, why = judge_archive(day, _read(mine_path), _read(person_path), PERSON_TEXT, user_text, reply_text)
    return (verdict, f'run completed but its result is missing: {why}') if verdict != PASS else (verdict, why)


def _plant_reminder(ctx, owner, delivered, delay=60):
    """One reminder with its reserved reply, as the reminder sweep leaves it once delivered. Returns (reminder, message, body)."""
    sql = ctx['sql']
    thread, source, reserved, reminder = (str(uuid.uuid4()) for _ in range(4))
    body = 'Reminder: stretch ' + secrets.token_hex(3)
    sql(f"INSERT INTO app.chat_threads(id,owner_user_id,title) VALUES({_q(thread)},{_q(owner)},'Main') RETURNING 1")
    for mid, role, text in ((source, 'user', 'remind me'), (reserved, 'assistant', body)):
        sql(f"INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,model_metadata) VALUES({_q(mid)},{_q(thread)},"
            f"{_q(owner)},{_q(role)},'stored',{_q(text)},'{{}}'::jsonb) RETURNING 1")
    sql(f"INSERT INTO app.chat_reminders(id,owner_user_id,thread_id,source_message_id,reserved_message_id,reminder_text,delay_seconds,due_at,"
        f"state,delivered_at,late) VALUES({_q(reminder)},{_q(owner)},{_q(thread)},{_q(source)},{_q(reserved)},'stretch',{delay},"
        f"now() - interval '1 minute','queued',NULL,NULL) RETURNING 1")
    if delivered:
        sql(f"UPDATE app.chat_reminders SET state='delivered', delivered_at=now(), late=false WHERE id = {_q(reminder)} RETURNING 1")
    return reminder, reserved, body


def judge_reminder_notice(found, message, body):
    """`found` is the notification row as a dict, or None. Pure, so the controls are unit-testable."""
    if not found:
        return FAIL, 'no notification was saved for the reminder'
    want = ('Reminder from Moss', body, f'/chat/messages/{message}')
    got = (found.get('title'), found.get('body'), found.get('href'))
    return (PASS, '') if got == want else (FAIL, f'the notification reads {got}, wanted {want}')


def job_chat_notify_reminder(client, ctx):
    """A delivered reminder. The job must save one chat notification for its reply, with the reminder text and a link to the reply."""
    kind = 'chat.notify-reminder'
    sql = ctx['sql']
    owner = _owner_id(ctx)
    reminder, message, body = _plant_reminder(ctx, owner, ctx.get('negative') != 'reminder-not-delivered')
    version = int(sql(f"SELECT version FROM app.chat_reminders WHERE id = {_q(reminder)}")[0])
    before = {r['id'] for r in job_runs(client, kind)}
    _start_host_job(ctx, kind, {'resourceId': reminder, 'version': version, 'idempotencyKey': message})
    run = _finished(client, kind, before, 150)
    if run is None:
        return FAIL, 'no run of the reminder notice job ended'
    rows = sql(f"SELECT row_to_json(t)::text FROM (SELECT title, body, href FROM app.notifications WHERE recipient_user_id = {_q(owner)} "
               f"AND module_id = 'chat' AND event_key = {_q(message)}) t")
    found = json.loads(rows[0]) if rows else None
    verdict, why = judge_reminder_notice(found, message, body)
    return judge_run(run, verdict == PASS, why)


def judge_dispatch(state, account, imap_runs_before, imap_runs_after):
    """The refresh must finish with the account's own row succeeded, and the dispatch must have queued an imap refresh run."""
    row = next((a for a in (state.get('accounts') or []) if a.get('accountId', a.get('id')) == account), None)
    if row is None:
        return FAIL, f'the finished refresh has no row for the mail account: {json.dumps(state)[:160]}'
    if row.get('status') != 'succeeded':
        return FAIL, f"the account's refresh row reads {row.get('status')!r}, wanted 'succeeded'"
    if not set(imap_runs_after) - set(imap_runs_before):
        return FAIL, 'no imap refresh run was queued for the account'
    return PASS, ''


def job_email_refresh_dispatch(client, ctx):
    """The old dispatch kind is folded into the sweep. The request and the sweep share one dispatch step, and the request
    already runs it once, so the row proves the pair end to end. The account's refresh run must be queued, the sweep
    schedule must run the sweep, and the refresh must finish succeeded for the account."""
    sweep, imap = 'connectors:email-refresh-sweep', 'connectors:email-refresh-imap'
    account, why = _mail_account(client, ctx)
    if not account:
        return INCOMPLETE, why
    imap_before = [r['id'] for r in job_runs(client, imap)]
    s, made = client.call('POST', '/api/m/connectors/email-refresh', {'idempotencyKey': str(uuid.uuid4())})
    if s != 202:
        return FAIL, f'asking for a refresh returned HTTP {s}: {json.dumps(made)[:120]}'
    before = {r['id'] for r in job_runs(client, sweep)}
    pause = "UPDATE moss_queue.schedules SET disabled_reason = {} WHERE queue LIKE '%.email-refresh-sweep' RETURNING 1"
    try:
        if ctx.get('negative') == 'no-dispatch':
            if not ctx['sql'](pause.format("'invalid-schedule'")):
                return INCOMPLETE, 'the control could not pause the sweep schedule: none was saved yet'
        try:
            advance_schedule(ctx, sweep, deadline=SCHEDULE_WAIT)
        except AssertionError as e:
            return FAIL, f'the sweep never ran: {e}'
        run = wait_job(client, sweep, before)
    finally:
        if ctx.get('negative') == 'no-dispatch':
            ctx['sql'](pause.format('NULL'))
    end, state = time.monotonic() + 600, {}
    while time.monotonic() < end:
        s, state = client.call('GET', '/api/m/connectors/email-refresh/' + made['refreshId'])
        if s == 200 and state.get('status') in ('succeeded', 'failed', 'partial'):
            break
        time.sleep(3)
    else:
        return FAIL, 'the refresh did not finish within 600s'
    verdict, why = judge_dispatch(state, account, imap_before, [r['id'] for r in job_runs(client, imap)])
    return judge_run(run, verdict == PASS, why)


# Seconds to wait for the server to save the sweep schedule.
SCHEDULE_WAIT = 30

# Each control must fail the one row named here and no other.
CONTROL_ROWS = {
    'archive-off': 'job:host:chat.archive-day',
    'reminder-not-delivered': 'job:host:chat.notify-reminder',
    'no-dispatch': 'job:host:connectors.email-refresh-dispatch',
}
CONTROLS = tuple(CONTROL_ROWS)

ROWS = {
    'job:host:chat.archive-day': job_chat_archive_day,
    'job:host:chat.notify-reminder': job_chat_notify_reminder,
    'job:host:connectors.email-refresh-dispatch': job_email_refresh_dispatch,
}
core.JOB_ROWS.update(ROWS)
