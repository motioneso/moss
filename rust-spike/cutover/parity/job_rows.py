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
    """SQL pattern for a `module:kind` name. Queue names are `<module key>.<kind>`."""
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
OPTIONAL_MODULES = {'wellness'}

core.JOB_ROWS.update(GROUP_A)
