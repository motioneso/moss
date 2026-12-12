"""Job rows (part 6e): one check per job kind that already has a Rust handler and needs no outside service.

Each check plants data, starts the kind the way the product does, waits for the one run it started on the
status route, then reads the kind's own result. `ctx` carries `sql(statement)`, the guest's admin database
access, used only to move the clock (schedules and delayed jobs) and to plant rows no product route can make.
"""
import datetime
import json
import secrets
import time

import parity_core as core
from parity_core import FAIL, PASS, INCOMPLETE, job_runs, judge_run, wait_job


def queue_like(kind):
    """SQL pattern for a `module:kind` name. Queue names are `<module key>.<kind>`.
    A `host:<queue>` name is the whole queue name."""
    if kind.startswith('host:'):
        return "'" + kind[5:].replace("'", '') + "'"
    return "'%." + kind.split(':', 1)[1].replace("'", '') + "'"


def advance_schedule(ctx, kind, deadline=60):
    """Clock advance for scheduled kinds. Waits for the server to have saved the schedule, then makes it due."""
    end = time.monotonic() + deadline
    pat = queue_like(kind)
    while time.monotonic() < end:
        if int(ctx['sql'](f'SELECT count(*) FROM moss_queue.schedules WHERE queue LIKE {pat} AND disabled_reason IS NULL')[0]):
            ctx['sql'](f"UPDATE moss_queue.schedules SET next_at = now() - interval '1 second' WHERE queue LIKE {pat}")
            return
        time.sleep(2)
    raise AssertionError(f'the server never saved a schedule for {kind}')


def release_delayed(ctx, kind, deadline=30):
    """Clock advance for a job queued to start later (a person index waits 15 minutes)."""
    end = time.monotonic() + deadline
    pat = queue_like(kind)
    while time.monotonic() < end:
        if int(ctx['sql'](f'SELECT count(*) FROM moss_queue.jobs WHERE queue LIKE {pat} AND run_at > now()')[0]):
            ctx['sql'](f'UPDATE moss_queue.jobs SET run_at = now() WHERE queue LIKE {pat} AND run_at > now()')
            return
        time.sleep(1)
    raise AssertionError(f'no delayed {kind} job was queued')


def today(offset=0):
    return (datetime.datetime.now(datetime.timezone.utc).date() + datetime.timedelta(days=offset)).isoformat()


def job_tasks_recurrence(client, ctx):
    """A recurring task whose date has passed. The nightly job must move it to today.
    A first series makes the server save its nightly schedule. The second is checked in the database
    before and after the run, because reading tasks through the route also rolls them forward."""
    kind = 'tasks:tasks-recurrence'
    for n, back in (('first', 4), ('second', 3)):
        s, made = client.call('POST', '/api/m/tasks/tasks', {
            'title': f'recurrence {n} ' + secrets.token_hex(3),
            'recurrence': {'freq': 'daily', 'interval': 1, 'occurrence_date': today(-back)}})
        if s not in (200, 201):
            return FAIL, f'planting the {n} recurring task returned HTTP {s}: {json.dumps(made)[:120]}'
        tid = (made.get('task') or made)['id']
        if n == 'first':
            client.call('GET', '/api/m/tasks/tasks')
    read = f"SELECT recurrence->>'occurrence_date' FROM app.tasks WHERE id = '{tid}'"
    if ctx['sql'](read) != [today(-3)]:
        return FAIL, f'the second task was already moved before the job ran: {ctx["sql"](read)}'
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    after = ctx['sql'](read)
    # The server rolls to the owner's local today, which can sit a day either side of UTC.
    moved = len(after) == 1 and today(-1) <= after[0] <= today(1)
    return judge_run(run, moved, f'occurrence date is {after}, wanted a date within a day of {today()}')


def job_wellness_export(client, ctx):
    """A check-in with a marker, then an export that covers today. The built page must hold the marker."""
    kind = 'wellness:wellness-export'
    marker = 'export-' + secrets.token_hex(4)
    s, _ = client.call('POST', '/api/m/wellness/wellness/checkins', {'feelingCore': 'happy', 'note': marker})
    if s not in (200, 201):
        return FAIL, f'planting the check-in returned HTTP {s}'
    before = {r['id'] for r in job_runs(client, kind)}
    s, made = client.call('POST', '/api/m/wellness/wellness/export',
                          {'from': today(-1), 'to': today(1), 'categories': ['checkins']})
    if s != 202:
        return FAIL, f'trigger returned HTTP {s}: {json.dumps(made)[:120]}'
    run = wait_job(client, kind, before)
    s, page = client.call('GET', f"/api/m/wellness/wellness/export/{made['jobId']}/download")
    return judge_run(run, s == 200 and marker in json.dumps(page), f'download returned HTTP {s} without the marker')


def job_people_index(client, ctx):
    """An index request for a source nobody provides. The Rust handler (like the old one) then does nothing, so
    the row passes when the delayed run completes cleanly and no person appeared. It proves queuing, the 15 minute
    delay and a clean run, not any person data: no shipped module registers as a source provider."""
    kind = 'people:person-index'
    s, listed = client.call('GET', '/api/m/people/people')
    people_before = json.dumps(listed)
    before = {r['id'] for r in job_runs(client, kind)}
    s, out = client.call('POST', '/api/m/people/people/index/refresh', {'sourceRefs': [
        {'source': 'parity-source', 'sourceRefHash': secrets.token_hex(16), 'reason': 'parity'}]})
    if s != 202:
        return FAIL, f'trigger returned HTTP {s}: {json.dumps(out)[:120]}'
    release_delayed(ctx, kind)
    run = wait_job(client, kind, before)
    s, listed = client.call('GET', '/api/m/people/people')
    return judge_run(run, s == 200 and json.dumps(listed) == people_before, 'the run changed the people list')


def job_people_memory_incomplete(client, ctx):
    return INCOMPLETE, ('queued only after an index run that found a source provider, and none ships; '
                        'the Rust handler writes nothing, as the old one did (no result to read)')


GROUP_A = {
    'job:tasks:tasks-recurrence': job_tasks_recurrence,
    'job:wellness:wellness-export': job_wellness_export,
    'job:people:person-index': job_people_index,
    'job:people:sync-person-memory': job_people_memory_incomplete,
}

def _owner_id(ctx):
    return ctx['sql']("SELECT id FROM app.users ORDER BY created_at LIMIT 1")[0]


def job_backtrack_upkeep(client, ctx):
    """Two screen-text segments, one 40 days old and one fresh. The hourly sweep must remove only the old one.
    The segments are planted in the database because the only product route that makes them is the Mac app."""
    kind = 'backtrack:backtrack.upkeep'
    s, _ = client.call('PUT', '/api/m/backtrack/preferences', {'paused': False})
    if s != 200:
        return FAIL, f'saving preferences (which saves the sweep schedule) returned HTTP {s}'
    owner, device = _owner_id(ctx), secrets.token_hex(16)
    device = f'{device[:8]}-{device[8:12]}-{device[12:16]}-{device[16:20]}-{device[20:]}'
    ids = {}
    for name, age in (('old', 40), ('fresh', 0)):
        ids[name] = ctx['sql'](
            "INSERT INTO app.backtrack_segments (owner_user_id, device_id, started_at, ended_at, client_started_at, app_name,"
            " bundle_id, window_title, body, body_hash, created_at) VALUES "
            f"('{owner}', '{device}', now() - interval '{age} days', now() - interval '{age} days', now() - interval '{age} days',"
            f" 'parity', 'parity.app', '{name}', 'upkeep {name}', sha256(convert_to('{name}{device}', 'UTF8')), now() - interval '{age} days') RETURNING id")[0]
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    left = {n: int(ctx['sql'](f"SELECT count(*) FROM app.backtrack_segments WHERE id = '{i}'")[0]) for n, i in ids.items()}
    ctx['sql'](f"DELETE FROM app.backtrack_segments WHERE id = '{ids['fresh']}'")
    return judge_run(run, left == {'old': 0, 'fresh': 1}, f'segments left after the run (old, fresh): {left}')


def job_notes_sync_tick(client, ctx):
    """With a notes folder linked, the 15 minute tick must ask for a sync, and that sync must run."""
    kind = 'notes:notes.sync-tick'
    syncs = {r['id'] for r in job_runs(client, 'notes:notes.sync')}
    s, listing = client.call('GET', '/api/m/notes/notes-source/directories')
    if s != 200 or not listing.get('directories'):
        return FAIL, f'no notes root offered: HTTP {s}'
    s, saved = client.call('GET', '/api/m/notes/notes-source')
    path = saved.get('path') if s == 200 else None
    if not path:
        import os
        path = os.path.join(listing['directories'][0]['path'], 'job-notes')
        os.makedirs(path, exist_ok=True)
        s, out = client.call('PUT', '/api/m/notes/notes-source', {'path': path})
        if s != 200:
            return FAIL, f'linking the notes folder returned HTTP {s}: {json.dumps(out)[:120]}'
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    end = time.monotonic() + 30
    while time.monotonic() < end and not ({r['id'] for r in job_runs(client, 'notes:notes.sync')} - syncs):
        time.sleep(2)
    asked = bool({r['id'] for r in job_runs(client, 'notes:notes.sync')} - syncs)
    return judge_run(run, asked, 'the tick completed but no sync was requested')


def job_notes_sync_incomplete(client, ctx):
    return INCOMPLETE, ('needs the model fixture: the test box has no internet, so with no embedding model set up the sync '
                        'fails where the person can see it and the note is never indexed, as in the old app. Run with --fixture')


def job_memory_vault_tick(client, ctx):
    """The 15 minute tick must start a sweep of the notes vault, and the sweep must complete.
    The vault holds no note here, so this proves the schedule and the hand-off, not what gets indexed."""
    kind = 'memory:memory.vault-ingest-tick'
    sweeps = {r['id'] for r in job_runs(client, 'memory:memory.vault-ingest-sweep')}
    s, out = client.call('POST', '/api/m/memory/vault-index/start', {})
    if s not in (200, 202):
        return FAIL, f'starting the vault index (which saves the schedule) returned HTTP {s}: {json.dumps(out)[:120]}'
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    end = time.monotonic() + 30
    while time.monotonic() < end and not ({r['id'] for r in job_runs(client, 'memory:memory.vault-ingest-sweep')} - sweeps):
        time.sleep(2)
    new = [r for r in job_runs(client, 'memory:memory.vault-ingest-sweep') if r['id'] not in sweeps]
    return judge_run(run, bool(new), 'the tick completed but started no sweep')


GROUP_B = {
    'job:backtrack:backtrack.upkeep': job_backtrack_upkeep,
    'job:notes:notes.sync-tick': job_notes_sync_tick,
    'job:notes:notes.sync': job_notes_sync_incomplete,
    'job:memory:memory.vault-ingest-tick': job_memory_vault_tick,
}


def _mail_account(client, ctx):
    """Adds the GreenMail login if the owner has no mail account yet. Returns (account id, why not)."""
    if not ctx.get('mail'):
        return None, 'no mail test server was set up for this run'
    s, listed = client.call('GET', '/api/m/connectors/accounts')
    for a in (listed.get('accounts') or []) if s == 200 else []:
        if a.get('providerId') == core.MAIL_PROVIDER and a.get('status') == 'active':
            return a['id'], None
    s, out = client.call('POST', '/api/m/connectors/imap/connect',
                         {'providerId': core.MAIL_PROVIDER, **ctx['mail']})
    if s != 201:
        return None, f'adding the mail account returned HTTP {s}: {json.dumps(out)[:120]}'
    return out['account']['id'], None


def job_email_monitor(client, ctx):
    """The 15 minute mail check must run for the mail account and save its outcome (status and time)."""
    kind = 'connectors:email-monitor'
    account, why = _mail_account(client, ctx)
    if not account:
        return INCOMPLETE, why
    key = f'connector.{account}.monitor_status'
    ctx['sql'](f"DELETE FROM app.preferences WHERE key = '{key}'")
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    saved = ctx['sql'](f"SELECT value_json::text FROM app.preferences WHERE key = '{key}'")
    ok = bool(saved) and '"lastRunAt"' in saved[0] and any(f'"status": "{v}"' in saved[0] for v in ('ok', 'degraded', 'gap'))
    return judge_run(run, ok, f'no saved monitor outcome after the run: {saved}')


def job_email_refresh_sweep(client, ctx):
    """A refresh was asked for. The every-minute sweep must run cleanly and the refresh must finish
    succeeded. It proves the sweep schedule and a clean pass, not recovery of a stuck refresh."""
    kind = 'connectors:email-refresh-sweep'
    account, why = _mail_account(client, ctx)
    if not account:
        return INCOMPLETE, why
    import uuid
    s, made = client.call('POST', '/api/m/connectors/email-refresh', {'idempotencyKey': str(uuid.uuid4())})
    if s != 202:
        return FAIL, f'asking for a refresh returned HTTP {s}: {json.dumps(made)[:120]}'
    # The sweep stops and removes its own schedule once every refresh is done, so it runs first, while
    # the refresh is still pending. The refresh outcome is read after that, once it finishes. A debug
    # package can take minutes to run one, so it is awaited for up to ten minutes.
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before)
    end = time.monotonic() + 600
    while True:
        s, state = client.call('GET', '/api/m/connectors/email-refresh/' + made['refreshId'])
        if s == 200 and state.get('status') in ('succeeded', 'failed', 'partial'):
            break
        if time.monotonic() >= end:
            return FAIL, 'the refresh did not finish within 600s'
        time.sleep(3)
    return judge_run(run, state.get('status') == 'succeeded', f'refresh read back as HTTP {s} {state}'[:200])


def job_google_incomplete(client, ctx):
    return INCOMPLETE, ('runs only in the stand-in harness (phase8_standins_linux.py), which signs a Google account in to the Google '
                        'stand-in; a plain job run has none')


def _nothing_queued(ctx, kind):
    pat = queue_like(kind)
    jobs = int(ctx['sql'](f'SELECT count(*) FROM moss_queue.jobs WHERE queue LIKE {pat}')[0])
    scheds = int(ctx['sql'](f'SELECT count(*) FROM moss_queue.schedules WHERE queue LIKE {pat}')[0])
    return jobs, scheds


def job_wellness_medication_reminder(client, ctx):
    """Activate the approved seam: a due dose must save an owner notification, not merely finish."""
    if 'sql' not in ctx:
        return INCOMPLETE, 'medication reminders require a disposable SQL clock fixture for a real due slot'
    kind = 'wellness:wellness-medication-reminder'
    before = {r['id'] for r in job_runs(client, kind)}
    now = datetime.datetime.now(datetime.timezone.utc)
    s, made = client.call('POST', '/api/m/wellness/wellness/medications', {
        'name': 'Synthetic reminder dose', 'frequencyType': 'once_daily',
        'scheduleTimes': [now.strftime('%H:%M')], 'remindersEnabled': True})
    if s != 201:
        return FAIL, f'creating the opted-in medication returned HTTP {s}'
    mid = made['medication']['id']
    import uuid
    uuid.UUID(mid)
    # This minute already began, so creation arms tomorrow. Move only the synthetic pending
    # instant back to today's actual scheduled slot, and release its delayed job.
    due = now.replace(second=0, microsecond=0).isoformat(timespec='milliseconds').replace('+00:00', 'Z')
    ctx['sql'](f"UPDATE app.wellness_medication_reminders SET state=jsonb_set(state,'{{pending,scheduledFor}}',to_jsonb('{due}'::text)) WHERE id='{mid}' RETURNING id")
    released = ctx['sql'](f"UPDATE moss_queue.jobs SET run_at=now() WHERE queue LIKE {queue_like(kind)} AND payload->'params'->>'medication-id'='{mid}' AND run_at>now() RETURNING id")
    if not released:
        return FAIL, 'the opted-in medication did not queue its reminder'
    run = wait_job(client, kind, before, job_id=released[0])
    notice = ("SELECT count(*) FROM app.notifications n JOIN app.medications m ON m.id='" + mid + "' "
              "WHERE n.module_id='wellness' AND n.recipient_user_id=m.owner_user_id "
              "AND n.event_key LIKE 'medication:" + mid + ":%' AND n.title='Medication reminder' "
              "AND n.body='It''s time for your scheduled medication.' AND n.href='/wellness'")
    if ctx.get('negative') == 'wellness-reminder-result':
        ctx['sql'](f"DELETE FROM app.notifications WHERE module_id='wellness' AND event_key LIKE 'medication:{mid}:%' RETURNING id")
    count = ctx['sql'](notice)
    handled = ctx['sql'](f"SELECT state->>'lastSentFor' FROM app.wellness_medication_reminders WHERE id='{mid}'")
    ok = count == ['1'] and handled == [due]
    return judge_run(run, ok, 'due reminder must save exactly one generic owner notification and its handled-slot watermark')


def job_calendar_cache_evict(client, ctx):
    """Equivalent by direct call. The old app queued this job after a chat delete (packages/chat/src/calendar-write-impl.ts:619,
    gateway-services.ts:87); the Rust connectors delete evicts the cached event in the same call
    (modules/connectors/src/calendar_writes.rs:466) and reports cacheMirror evicted. The row passes while nothing queues the kind."""
    kind = 'calendar:calendar-cache-evict-event'
    jobs, scheds = _nothing_queued(ctx, kind)
    return judge_none(jobs == 0 and scheds == 0, f'{jobs} jobs and {scheds} schedules; the direct call should leave the queue unused')


def judge_none(ok, why):
    return (PASS, '') if ok else (FAIL, why)


GROUP_C = {
    'job:connectors:email-monitor': job_email_monitor,
    'job:connectors:email-refresh-sweep': job_email_refresh_sweep,
    'job:connectors:calendar-monitor': job_google_incomplete,
    'job:connectors:google-sync-sweep': job_google_incomplete,
    'job:calendar:calendar-cache-evict-event': job_calendar_cache_evict,
    'job:calendar:calendar-day-plan-apply': lambda client, ctx: (
        INCOMPLETE, 'runs only in the stand-in harness on a debug package (phase8_standins_linux.py --rows job:calendar:calendar-day-plan-apply --seal ...), which needs the Google stand-in; a plain job run has none'),
    'job:wellness:wellness-medication-reminder': job_wellness_medication_reminder,
    'job:meetings:meetings.recording-notice': lambda client, ctx: (
        INCOMPLETE, 'runs only in the stand-in harness on a debug package (phase8_standins_linux.py --rows job:meetings:meetings.recording-notice --seal ...), which starts the model fixture; a plain job run has none'),
}

def _purge_row(queue, plant, count):
    """Host purge kind: one row past retention and one inside it. The saved schedule fires, then only the old row is gone.
    `plant(ctx, owner, name, tag)` inserts the row and `count(ctx, tag)` counts the rows with that tag."""
    def row(client, ctx):
        kind = 'host:' + queue
        s, _ = client.call('GET', '/api/shell')
        if s != 200:
            return FAIL, f'opening the app (which saves the purge schedule) returned HTTP {s}'
        tag, owner = secrets.token_hex(4), _owner_id(ctx)
        for name in ('old', 'new'):
            plant(ctx, owner, name, tag)
        before = {r['id'] for r in job_runs(client, queue)}
        advance_schedule(ctx, kind)
        run = wait_job(client, queue, before)
        left = {n: int(count(ctx, n, tag)) for n in ('old', 'new')}
        return judge_run(run, left == {'old': 0, 'new': 1}, f'rows left after the run (old, new): {left}')
    return row


_AGE = {'old': 100, 'new': 1}


def _audit_plant(ctx, owner, name, tag):
    ctx['sql']("INSERT INTO app.moss_action_audit_log(id,owner_user_id,tool_module_id,tool_name,action_kind,approval_mode,outcome,occurred_at)"
        f" VALUES(gen_random_uuid(),'{owner}','m','{name}{tag}','write','auto','success',now()-make_interval(days=>{_AGE[name]})) RETURNING 1")


job_ai_purge_audit_log = _purge_row(
    'ai.purge-audit-log',
    _audit_plant,
    lambda ctx, name, tag: ctx['sql'](f"SELECT count(*) FROM app.moss_action_audit_log WHERE tool_name='{name}{tag}'")[0])

job_ai_purge_activity_detail = _purge_row(
    'ai.purge-activity-detail',
    lambda ctx, owner, name, tag: ctx['sql'](
        "WITH a AS (INSERT INTO app.moss_model_activity_log(id,kind,action,outcome,model_name,result,owner_user_id)"
        f" VALUES(gen_random_uuid(),'chat','chat','ok','m','completed','{owner}') RETURNING id)"
        f" INSERT INTO app.moss_activity_detail(activity_id,owner_user_id,quote,steps,expires_at)"
        f" SELECT id,'{owner}','{name}{tag}','[]'::jsonb,now()+make_interval(days=>{-1 if name == 'old' else 20}) FROM a RETURNING 1"),
    lambda ctx, name, tag: ctx['sql'](f"SELECT count(*) FROM app.moss_activity_detail WHERE quote='{name}{tag}'")[0])

job_diagnostics_log_purge = _purge_row(
    'diagnostics.log_purge',
    lambda ctx, owner, name, tag: ctx['sql'](
        "INSERT INTO app.diagnostic_log_records(occurred_at,process,level,component,message,owner_user_id)"
        f" VALUES(now()-make_interval(days=>{10 if name == 'old' else 0}),'api',40,'api','{name}{tag}','{owner}') RETURNING 1"),
    lambda ctx, name, tag: ctx['sql'](f"SELECT count(*) FROM app.diagnostic_log_records WHERE message='{name}{tag}'")[0])

job_focus_judgment_purge = _purge_row(
    'system.focus-judgment-purge',
    lambda ctx, owner, name, tag: ctx['sql'](
        "INSERT INTO app.focus_judgments(owner_user_id,block_ref,label,reason,created_at)"
        f" VALUES('{owner}','{name}{tag}','focused','r',now()-make_interval(days=>{40 if name == 'old' else 1})) RETURNING 1"),
    lambda ctx, name, tag: ctx['sql'](f"SELECT count(*) FROM app.focus_judgments WHERE block_ref='{name}{tag}'")[0])

GROUP_D = {
    'job:host:ai-purge-audit-log': job_ai_purge_audit_log,
    'job:host:ai-purge-activity-detail': job_ai_purge_activity_detail,
    'job:host:diagnostics.log_purge': job_diagnostics_log_purge,
    'job:host:system.focus-judgment-purge': job_focus_judgment_purge,
}


def _start_export(client):
    """Starts an export the way the screen does. Returns (job id, error text)."""
    s, made = client.call('POST', '/api/me/export')
    if s != 202 or not isinstance(made, dict) or 'jobId' not in made:
        return None, f'starting the export returned HTTP {s}'
    return made['jobId'], ''


def _wait_export(client, job_id, want='ready', deadline=120):
    end = time.monotonic() + deadline
    state = {}
    while time.monotonic() < end:
        s, state = client.call('GET', f'/api/me/export/status/{job_id}')
        if s == 200 and state.get('status') == want:
            return state
        if s == 200 and state.get('status') == 'failed':
            break
        time.sleep(2)
    raise AssertionError(f'export {job_id} never reached {want}: {state}')


def job_export_build(client, ctx):
    """Two rows in two modules (a task and a focus judgment). Export my data must list both in the file."""
    tag = secrets.token_hex(4)
    s, _ = client.call('POST', '/api/m/tasks/tasks', {'title': 'export task ' + tag})
    if s not in (200, 201):
        return FAIL, f'planting the task returned HTTP {s}'
    ctx['sql']("INSERT INTO app.focus_judgments(owner_user_id,block_ref,label,reason,created_at)"
               f" VALUES('{_owner_id(ctx)}','export-{tag}','focused','r',now()) RETURNING 1")
    before = {r['id'] for r in job_runs(client, 'export.build')}
    job_id, why = _start_export(client)
    if job_id is None:
        return FAIL, why
    run = wait_job(client, 'export.build', before)
    _wait_export(client, job_id)
    s, text = client.call('GET', f'/api/me/export/download/{job_id}')
    body = text if isinstance(text, str) else json.dumps(text)
    return judge_run(run, s == 200 and 'export task ' + tag in body and f'export-{tag}' in body,
                     f'download was HTTP {s}; the file lacked a planted row')


def job_export_cleanup(client, ctx):
    """A built export is moved past its 24 hours. The hourly sweep must delete its file.
    The job is then set back to ready, so the download route can only answer from the file."""
    s, _ = client.call('GET', '/api/shell')
    if s != 200:
        return FAIL, f'opening the app (which saves the cleanup schedule) returned HTTP {s}'
    job_id, why = _start_export(client)
    if job_id is None:
        return FAIL, why
    _wait_export(client, job_id)
    s, _ = client.call('GET', f'/api/me/export/download/{job_id}')
    if s != 200:
        return FAIL, f'the fresh export did not download (HTTP {s})'
    ctx['sql'](f"UPDATE app.data_export_jobs SET expires_at=now()-interval '1 hour' WHERE id='{job_id}' RETURNING 1")
    before = {r['id'] for r in job_runs(client, 'export.cleanup')}
    advance_schedule(ctx, 'host:export.cleanup')
    run = wait_job(client, 'export.cleanup', before)
    state = _wait_export(client, job_id, 'expired')
    ctx['sql'](f"UPDATE app.data_export_jobs SET status='ready', expires_at=now()+interval '1 hour' WHERE id='{job_id}' RETURNING 1")
    s, _ = client.call('GET', f'/api/me/export/download/{job_id}')
    return judge_run(run, state.get('status') == 'expired' and s == 404,
                     f'after the run the job read {state.get("status")} and the file download was HTTP {s}')


GROUP_E = {
    'job:host:export.build': job_export_build,
    'job:host:export.cleanup': job_export_cleanup,
}


def _goal_entry(ctx, goal_id):
    """The memory entry found by the goal's alias: (status, summary text) or None."""
    rows = ctx['sql']("SELECT e.status || '|' || encode(convert_to(e.summary,'UTF8'),'hex') FROM app.memory_entities e"
                      f" JOIN app.memory_aliases a ON a.entity_id = e.id WHERE a.alias = 'jarvis_goal:{goal_id}'")
    if not rows:
        return None
    status, hexed = rows[0].split('|', 1)
    return status, bytes.fromhex(hexed).decode()


def _goal_queue_block(ctx, on):
    """Makes the queue refuse new goals-memory-sync jobs, which is what a save that queued nothing leaves."""
    if on:
        ctx['sql']("CREATE FUNCTION public.js_drop_goal_sync() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NULL; END $$;"
                   " CREATE TRIGGER js_drop_goal_sync BEFORE INSERT ON moss_queue.jobs FOR EACH ROW"
                   " WHEN (NEW.queue LIKE '%.goals-memory-sync') EXECUTE FUNCTION public.js_drop_goal_sync()")
    else:
        ctx['sql']("DROP TRIGGER IF EXISTS js_drop_goal_sync ON moss_queue.jobs; DROP FUNCTION IF EXISTS public.js_drop_goal_sync()")


def _plant_goal(client, tag, outcome):
    s, made = client.call('POST', '/api/m/goals/goals', {'title': 'Parity goal ' + tag, 'desiredOutcome': outcome, 'priority': 4})
    if s not in (200, 201):
        return None, f'planting the goal returned HTTP {s}'
    return (made.get('goal') or made)['id'], ''


def job_goals_memory_sync(client, ctx):
    """One goal planted and then renamed through the route (creating queues nothing, as the old route did).
    A run must leave a memory entry found by the alias jarvis_goal:<id>, its summary the briefing, and the goal
    stamped with the version it wrote. Archiving the goal must forget the entry. A sync that fails must leave
    its error class on the goal even though the failed attempt is rolled back. Controls: 'skip-enqueue' makes
    the queue drop the job, 'changed-briefing' expects a different briefing text."""
    kind = 'goals:goals-memory-sync'
    skip = ctx.get('negative') == 'skip-enqueue'
    tag = secrets.token_hex(4)
    outcome = 'Run the parity mile ' + tag
    goal_id, why = _plant_goal(client, tag, outcome)
    if not goal_id:
        return FAIL, why
    before = {r['id'] for r in job_runs(client, kind)}
    if skip:
        _goal_queue_block(ctx, True)
    try:
        s, _ = client.call('PATCH', f'/api/m/goals/goals/{goal_id}', {'title': 'Parity goal renamed ' + tag})
        if s != 200:
            return FAIL, f'renaming the goal returned HTTP {s}'
        try:
            run = wait_job(client, kind, before, deadline=40 if skip else 180)
        except AssertionError as e:
            return FAIL, f'run completed but its result is missing: no sync ran ({e})'
    finally:
        if skip:
            _goal_queue_block(ctx, False)
    entry = _goal_entry(ctx, goal_id)
    want = f'Desired Outcome: {outcome}\nStatus: active\nPriority: 4'
    if ctx.get('negative') == 'changed-briefing':
        want += '\nStatus: changed'
    stamped = ctx['sql']("SELECT memory_synced_goal_updated_at = updated_at AND memory_sync_error_class IS NULL"
                         f" FROM app.moss_goals WHERE id = '{goal_id}'")
    verdict, why = judge_run(run, entry is not None and entry[0] == 'active' and entry[1] == want and stamped == ['t'],
                             f'entry {entry!r}, goal stamped {stamped}')
    if verdict != PASS:
        return verdict, why
    before = {r['id'] for r in job_runs(client, kind)}
    s, _ = client.call('PATCH', f'/api/m/goals/goals/{goal_id}', {'status': 'archived'})
    if s != 200:
        return FAIL, f'archiving the goal returned HTTP {s}'
    run = wait_job(client, kind, before)
    entry = _goal_entry(ctx, goal_id)
    verdict, why = judge_run(run, entry is not None and entry[0] == 'archived', f'after archiving, the entry read {entry!r}')
    if verdict != PASS:
        return verdict, why
    # A sync that cannot create its entry fails and rolls back. The goal must still show why.
    second, why = _plant_goal(client, tag + 'f', outcome)
    if not second:
        return FAIL, why
    ctx['sql']("ALTER TABLE app.memory_entities ADD CONSTRAINT js_block_goal_entries CHECK (kind <> 'goal') NOT VALID")
    try:
        s, _ = client.call('PATCH', f'/api/m/goals/goals/{second}', {'title': 'Parity goal failing ' + tag})
        if s != 200:
            return FAIL, f'renaming the second goal returned HTTP {s}'
        end = time.monotonic() + 100
        found = []
        while time.monotonic() < end and not found:
            time.sleep(2)
            found = ctx['sql'](f"SELECT memory_sync_error_class FROM app.moss_goals WHERE id = '{second}'")
    finally:
        ctx['sql']("ALTER TABLE app.memory_entities DROP CONSTRAINT IF EXISTS js_block_goal_entries")
    print(f'goals failure class recorded: {found}')
    return judge_run({'state': 'completed'}, bool(found) and found[0] in ('MemoryError', 'HostError'),
                     f'after a failed sync the goal recorded {found}')


GROUP_G = {'job:goals:goals-memory-sync': job_goals_memory_sync}


OPTIONAL_MODULES = {'wellness'}

core.JOB_ROWS.update(GROUP_A)
core.JOB_ROWS.update(GROUP_B)
core.JOB_ROWS.update(GROUP_C)
core.JOB_ROWS.update(GROUP_D)
core.JOB_ROWS.update(GROUP_E)
core.JOB_ROWS.update(GROUP_G)
