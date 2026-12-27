"""Debug-package push rows, using the existing phase 8 push peer.

Internal handoffs are planted as in host-jobs/tests/push.rs. Each row requires
its own endpoint receipt and the device's saved delivery key, not just a run.
The no-subscription control repeats the same judge without planting a device.
"""
import json
import time
import uuid

import parity_core as core
from job_rows import _owner_id
from job_rows_f5 import _plant_reminder
from job_rows_fixtures import _q, _start_host_job, _finished

KINDS = ('notifications.push.deliver', 'notifications.push.summary',
         'chat.heartbeat-notify', 'chat.deliver-reminder')
ROWS = {'job:host:' + kind for kind in KINDS}


def judge_delivery(run, receipts, saved_key, expected_key, path):
    if run is None:
        return core.FAIL, 'no run of the push source job finished'
    matching = [r for r in receipts if r.get('kind') == 'push' and r.get('path') == path]
    return core.judge_run(run, len(matching) == 1 and saved_key == expected_key,
                          f'{len(matching)} endpoint receipts; saved delivery key matches: {saved_key == expected_key}')


def notice(ctx, owner, deferred=None):
    nid = str(uuid.uuid4())
    at = _q(deferred) + '::timestamptz' if deferred else 'NULL'
    ctx['sql']('INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,module_id,urgency,deferred_until) '
               f"VALUES({_q(nid)},{_q(owner)},{_q(owner)},'Push proof','One synthetic notice','chat','normal',{at}) RETURNING 1")
    return nid


def plant_heartbeat(ctx, owner):
    sql = ctx['sql']
    thread, message, occurrence = (str(uuid.uuid4()) for _ in range(3))
    sql('INSERT INTO app.heartbeat_settings(owner_user_id,enabled,cadence_minutes,sources,origin) '
        f"VALUES({_q(owner)},true,30,'{{}}'::jsonb,'saved') ON CONFLICT(owner_user_id) DO UPDATE SET enabled=true RETURNING 1")
    sql(f"INSERT INTO app.chat_threads(id,owner_user_id,title) VALUES({_q(thread)},{_q(owner)},'Push proof') RETURNING 1")
    meta = {'origin': {'kind': 'heartbeat', 'occurrenceId': occurrence,
                       'items': [{'title': 'Synthetic appointment', 'findingId': str(uuid.uuid4()), 'source': 'calendar'}]}}
    sql('INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,model_metadata) '
        f"VALUES({_q(message)},{_q(thread)},{_q(owner)},'assistant','stored','Synthetic appointment',{_q(json.dumps(meta))}::jsonb) RETURNING 1")
    return occurrence, message


def wait_until_due(ctx, reminder, sleep=None, now=None, patience=30):
    """The database sets a new reminder's due time to its creation time plus its delay, and the handler refuses one
    that is not due. Waits until the saved due time has passed. Returns whether it has."""
    sleep, now = sleep or time.sleep, now or time.monotonic
    due = f'SELECT count(*) FROM app.chat_reminders WHERE id={_q(reminder)} AND due_at <= now()'
    end = now() + patience
    while ctx['sql'](due) != ['1']:
        if now() > end:
            return False
        sleep(1)
    return True


def run_push(client, ctx, kind):
    if not ctx.get('push'):
        return core.INCOMPLETE, 'needs the debug push peer harness (Ben ruling 2026-12-10)'
    sql, owner = ctx['sql'], _owner_id(ctx)
    tag = str(uuid.uuid4())
    path = '/push/' + tag
    # The guest seals public RFC test vectors using this disposable instance's key.
    ctx['push']['plant'](owner, tag, path)
    before = {r['id'] for r in core.job_runs(client, kind)}
    if kind == 'notifications.push.deliver':
        expected = notice(ctx, owner)
        params = {'notificationId': expected}
    elif kind == 'notifications.push.summary':
        stamp = sql("SELECT to_char(date_trunc('second',now()-interval '30 seconds') AT TIME ZONE 'UTC',"
                    "'YYYY-MM-DD\"T\"HH24:MI:SS.000\"Z\"')")[0]
        seconds = int(sql(f'SELECT extract(epoch FROM {_q(stamp)}::timestamptz)::bigint')[0])
        for _ in range(3):
            notice(ctx, owner, stamp)
        params = {'releaseDay': seconds // 86400, 'releaseSecond': seconds % 86400}
        expected = 'summary:' + stamp
    elif kind == 'chat.heartbeat-notify':
        occurrence, message = plant_heartbeat(ctx, owner)
        params = {'resourceId': occurrence, 'version': 0, 'idempotencyKey': message}
        expected = None
    else:
        reminder, message, _ = _plant_reminder(ctx, owner, False, delay=1)
        # A due reminder may only target the main drawer. The reserved reply must
        # be absent until the real delivery handler creates it.
        # The Main-chat trigger checks actor context even for the fixture admin.
        actor = f"SELECT set_config('app.actor_user_id',{_q(owner)},false); "
        sql(actor + f"UPDATE app.chat_threads SET is_main=false WHERE owner_user_id={_q(owner)} AND is_main RETURNING 1")
        sql(actor + f"UPDATE app.chat_threads SET is_main=true WHERE id=(SELECT thread_id FROM app.chat_reminders WHERE id={_q(reminder)}) RETURNING 1")
        sql(f'DELETE FROM app.chat_messages WHERE id={_q(message)} RETURNING 1')
        version = int(sql(f'SELECT version FROM app.chat_reminders WHERE id={_q(reminder)}')[0])
        params = {'resourceId': reminder, 'version': version}
        expected = None
        if not wait_until_due(ctx, reminder):
            return core.FAIL, 'the planted reminder never became due, so delivery could not be judged'
    _start_host_job(ctx, kind, params)
    run = _finished(client, kind, before, 180)
    if expected is None:
        event = 'heartbeat:' + occurrence if kind == 'chat.heartbeat-notify' else message
        found = sql(f'SELECT id::text FROM app.notifications WHERE recipient_user_id={_q(owner)} AND event_key={_q(event)}')
        expected = found[0] if len(found) == 1 else ''
    end = time.monotonic() + 60
    receipts, saved = [], []
    while time.monotonic() < end:
        receipts = ctx['push']['receipts']()
        saved = sql(f'SELECT last_delivered_key FROM app.push_subscriptions WHERE owner_user_id={_q(owner)} AND endpoint_hash={_q(tag)}')
        if any(r.get('path') == path for r in receipts):
            # The HTTP receipt precedes the transaction that stores the key.
            if saved == [expected]:
                break
        time.sleep(1)
    return judge_delivery(run, receipts, saved[0] if saved else None, expected, path)


for _kind in KINDS:
    core.JOB_ROWS['job:host:' + _kind] = lambda client, ctx, kind=_kind: run_push(client, ctx, kind)
