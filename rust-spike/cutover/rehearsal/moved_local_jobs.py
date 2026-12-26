"""Moved synthetic instance checks for local storage effects; never boots a VM."""
from unittest.mock import patch

from moved_job_controls import effect_pair
import parity_core as core
import job_rows as rows
import job_rows_f5 as archive
import job_rows_model as model
import job_rows_fixtures as fixtures


def goals_pair(client, ctx):
    tag = fixtures.core_uuid()
    outcome = 'Synthetic moved goal ' + tag
    goal, error = rows._plant_goal(client, tag, outcome)
    if error:
        raise RuntimeError('goal setup refused')
    kind = 'goals:goals-memory-sync'
    before = {r['id'] for r in core.job_runs(client, kind)}
    status, _ = client.call('PATCH', '/api/m/goals/goals/' + goal, {'title': 'Moved renamed ' + tag})
    if status != 200:
        raise RuntimeError('goal trigger refused')
    run = core.wait_job(client, kind, before)
    wanted = f'Desired Outcome: {outcome}\nStatus: active\nPriority: 4'
    query = ("SELECT encode(convert_to(e.summary,'UTF8'),'hex') FROM app.memory_entities e JOIN app.memory_aliases a ON a.entity_id=e.id "
             f"JOIN app.moss_goals g ON a.alias='jarvis_goal:' || g.id::text WHERE g.id={fixtures._q(goal)} "
             "AND e.status='active' AND g.memory_synced_goal_updated_at=g.updated_at AND g.memory_sync_error_class IS NULL")
    remove = ("UPDATE app.memory_entities SET summary='wrong synthetic result' WHERE id IN "
              f"(SELECT entity_id FROM app.memory_aliases WHERE alias={fixtures._q('jarvis_goal:' + goal)})")
    result = effect_pair(ctx['sql'], run, query, [wanted.encode().hex()], remove)
    return {'kind': kind, 'proven': result['proven'], 'evidence': [result]}


def email_monitor_pair(client, ctx):
    owner, account = fixtures._owner_id(ctx), fixtures.core_uuid()
    ctx['sql']('INSERT INTO app.connector_accounts(id,owner_user_id,provider_id,encrypted_secret) '
               f"VALUES({fixtures._q(account)},{fixtures._q(owner)},'google-email','{{}}')")
    kind = 'connectors:email-monitor'
    before = {r['id'] for r in core.job_runs(client, kind)}
    model.enqueue(ctx, 'connectors', 'email-monitor', {'account-id': account})
    run = core.wait_job(client, kind, before)
    where = f"owner_user_id={fixtures._q(owner)} AND key={fixtures._q('connector.' + account + '.monitor_status')}"
    query = (f"SELECT count(*) FROM app.preferences WHERE {where} AND value_json->>'lastRunAt' IS NOT NULL "
             "AND value_json->>'status' IN ('ok','degraded','gap')")
    result = effect_pair(ctx['sql'], run, query, ['1'], f'DELETE FROM app.preferences WHERE {where}')
    return {'kind': kind, 'proven': result['proven'], 'evidence': [result]}


def archive_pair(client, ctx):
    """Keep the completed job, but read the person's real file as its result."""
    evidence, paths, completed, runs = [], [], [], []
    judge, read, judge_run = archive.judge_archive, archive._read, archive.judge_run

    def observe_read(path):
        paths.append(path)
        return read(path)

    def observe_run(run, ok, why=''):
        completed.append(run.get('state') == 'completed')
        runs.append(run.get('id'))
        return judge_run(run, ok, why)

    def compare(day, mine, person, before, question, answer):
        positive = judge(day, mine, person, before, question, answer)
        result = {'positive': positive[0], 'completed': completed == [True], 'runId': runs[0] if runs else None,
                  'outbound': False, 'receiptCount': 0, 'wrongResult': 'not-run',
                  'controlDetected': False, 'proven': False}
        if positive[0] == core.PASS and result['completed']:
            # The row reads the generated archive first, then the person's file.
            wrong = read(paths[-1])
            negative = judge(day, wrong, person, before, question, answer)
            result.update(wrongResult=negative[0], controlDetected=negative[0] == core.FAIL,
                          proven=negative[0] == core.FAIL)
        evidence.append(result)
        return positive

    with patch.object(archive, '_read', observe_read), patch.object(archive, 'judge_run', observe_run), \
            patch.object(archive, 'judge_archive', compare):
        status, _ = archive.job_chat_archive_day(client, ctx)
    return {'kind': 'host:chat.archive-day', 'proven': status == core.PASS and len(evidence) == 1
            and evidence[0]['proven'], 'evidence': evidence}


def heartbeat_sweep_pair(client, ctx):
    """Check dispatch, not the beat's model result or notification delivery."""
    owner = fixtures._owner_id(ctx)
    sql, q = ctx['sql'], fixtures._q
    sql("DELETE FROM moss_queue.schedules WHERE queue='chat.heartbeat-sweep'")
    sql(f"INSERT INTO app.heartbeat_settings(owner_user_id,enabled,cadence_minutes,sources,origin,next_due_at) "
        f"VALUES({q(owner)},true,30,'{{}}'::jsonb,'saved',now()-interval '1 minute') "
        "ON CONFLICT(owner_user_id) DO UPDATE SET enabled=true,next_due_at=now()-interval '1 minute'")
    prior = sql(f"SELECT id FROM moss_queue.jobs WHERE queue='chat.heartbeat-beat' AND actor_user_id={q(owner)}")
    excluded = ','.join(q(value) for value in prior) or "'00000000-0000-0000-0000-000000000000'"
    kind = 'chat.heartbeat-sweep'
    before = {r['id'] for r in core.job_runs(client, kind)}
    fixtures._start_host_job(ctx, kind, {})
    run = core.wait_job(client, kind, before)
    where = f"queue='chat.heartbeat-beat' AND actor_user_id={q(owner)} AND id NOT IN ({excluded})"
    result = effect_pair(sql, run, f'SELECT count(*) FROM moss_queue.jobs WHERE {where}', ['1'],
                         f'DELETE FROM moss_queue.jobs WHERE {where}')
    return {'kind': 'host:' + kind, 'proven': result['proven'], 'evidence': [result]}
