"""Reuse parity rows on a moved synthetic guest with per-job receipt windows.

The caller supplies the signed-in client, moved database adapter and local peer.
No installed package, credential file or production source is changed here.
"""
from unittest.mock import patch
import time

from moved_job_controls import effect_pair
import parity_core as core
import job_rows_model as model
import job_rows_fixtures as fixtures
import job_rows_model_features as features


MODEL_ROWS = {kind[4:]: row for kind, row in model.ROWS.items()
              if kind in ('job:backtrack:backtrack.index', 'job:briefings:briefings-run',
                          'job:briefings:briefings-run-now')}
MODEL_ROWS['commitments:commitments-email-judgement'] = features.job_email_judgement


def model_pair(client, ctx, kind, receipts):
    """Use the existing source-specific expected value, query and mutation.

    Provider setup happens before the receipt window, so model discovery never
    satisfies outbound proof. The peer must be dedicated to this invocation.
    """
    if kind not in MODEL_ROWS:
        raise ValueError('unsupported moved model row')
    evidence = []
    setup = model.setup

    def prepared(c, context, embedding=False):
        result = setup(c, context, embedding)
        context['_receipt_start'] = len(receipts())
        return result

    def judge(context, run, query, wanted, remove, label):
        if run is None:
            return core.FAIL, 'no completed run to judge'
        observed = receipts()[context['_receipt_start']:]
        observed = [r for r in observed if r.get('path') in ('/v1/embeddings', '/v1/chat/completions')]
        result = effect_pair(context['sql'], run, query, wanted, remove, observed, outbound=True)
        evidence.append(result)
        return (core.PASS if result['proven'] else core.FAIL), label

    with patch.object(model, 'setup', prepared), patch.object(model, 'effect', judge), \
            patch.object(features, 'setup', prepared), patch.object(features, 'effect', judge):
        status, _ = MODEL_ROWS[kind](client, ctx)
    return {'kind': kind, 'status': status, 'evidence': evidence,
            'proven': status == core.PASS and len(evidence) == 1 and evidence[0]['proven']}


def chat_pair(client, ctx, kind, receipts):
    """Summarization and embedding: same result predicates as the parity rows."""
    if kind not in ('host:chat.embed-turn', 'host:chat.summarize-conversation'):
        raise ValueError('unsupported moved chat row')
    fx = ctx['fx']
    if kind.endswith('embed-turn'):
        error = fixtures._set_embedding_endpoint(client, fx)
        if error:
            raise RuntimeError('embedding setup refused')
    else:
        fixtures._plant_model_route(ctx, fx)
    thread, ids = fixtures._plant_chat(ctx, [('user', 'Plan the garden with tomatoes.'),
                                            ('assistant', 'Tomatoes first, then the shed door.')])
    queue = kind.removeprefix('host:')
    params = {'threadId': thread}
    if kind.endswith('summarize-conversation'):
        params.update(expectedRevision=0, expectedCoveredThroughMessageId='00000000-0000-4000-8000-000000000000',
                      throughMessageId=ids[-1])
    before = {r['id'] for r in core.job_runs(client, queue)}
    start = len(receipts())
    fixtures._start_host_job(ctx, queue, params)
    run = fixtures._finished(client, queue, before, 150)
    if run is None:
        return {'kind': kind, 'proven': False, 'reason': 'no run finished'}
    if kind.endswith('embed-turn'):
        where = "source_kind='chat' AND source_path=" + fixtures._q(thread)
        query = f"SELECT count(*) || '/' || max(embed_model_name) FROM app.memory_chunks WHERE {where}"
        wanted, remove, path = ['1/proof-embedding'], f'DELETE FROM app.memory_chunks WHERE {where}', '/v1/embeddings'
    else:
        where = 'id=' + fixtures._q(thread)
        query = ("SELECT coalesce(conversation_summary,'') || '/' || summary_revision || '/' || "
                 f"coalesce(summary_covered_through_message_id::text,'') FROM app.chat_threads WHERE {where}")
        wanted = [f'fixture summary/1/{ids[-1]}']
        remove = f'UPDATE app.chat_threads SET conversation_summary=NULL WHERE {where}'
        path = '/v1/chat/completions'
    observed = [r for r in receipts()[start:] if r.get('path') == path]
    result = effect_pair(ctx['sql'], run, query, wanted, remove, observed, outbound=True)
    return {'kind': kind, 'proven': result['proven'], 'evidence': [result]}


def facts_pair(client, ctx, receipts):
    fixtures._plant_model_route(ctx, ctx['fx'])
    thread, ids = fixtures._plant_chat(ctx, [('user', 'Please remember that I prefer oat milk in my coffee.'),
                                            ('assistant', 'Noted, oat milk in your coffee.')])
    queue = 'chat.extract-facts'
    before = {r['id'] for r in core.job_runs(client, queue)}
    start = len(receipts())
    fixtures._start_host_job(ctx, queue, {'threadId': thread, 'userMessageId': ids[0], 'assistantMessageId': ids[1]})
    run = fixtures._finished(client, queue, before, 150)
    if run is None:
        return {'kind': 'host:' + queue, 'proven': False, 'reason': 'no run finished'}
    source = ("SELECT f.id FROM app.memory_facts f JOIN app.memory_fact_sources s ON s.fact_id=f.id "
              f"JOIN app.memory_episodes e ON e.id=s.episode_id WHERE e.source_ref={fixtures._q(thread)}")
    query = (f"SELECT predicate || '/' || object_text || '/' || status FROM app.memory_facts WHERE id IN ({source})")
    remove = f"UPDATE app.memory_facts SET object_text='wrong synthetic result' WHERE id IN ({source})"
    observed = [r for r in receipts()[start:] if r.get('path') == '/v1/chat/completions']
    result = effect_pair(ctx['sql'], run, query, ['prefers/oat milk in coffee/active'], remove, observed, outbound=True)
    return {'kind': 'host:' + queue, 'proven': result['proven'], 'evidence': [result]}


def scheduled_pair(client, ctx, kind, receipts):
    if kind not in ('host:chat.scheduled-read', 'host:chat.scheduled-read-bookkeeping'):
        raise ValueError('unsupported scheduled job')
    fixtures._plant_model_route(ctx, ctx['fx'])
    owner = fixtures._owner_id(ctx)
    title = 'Moved scheduled task ' + fixtures.core_uuid()
    reminder, reserved, _ = fixtures._plant_read(client, ctx, owner, title)
    queue = kind.removeprefix('host:')
    token = fixtures.core_uuid()
    if kind.endswith('bookkeeping'):
        key = str(__import__('uuid').uuid5(__import__('uuid').UUID(reserved), f'watchdog:{token}:1'))
        ctx['sql'](f"UPDATE app.chat_scheduled_reads SET attempt_message_id={fixtures._q(reserved)}, attempt_count=1, "
                   f"attempt_state='running', attempt_token={fixtures._q(token)}, attempt_version=1, "
                   f"attempt_lease_until=now()-interval '5 seconds', watchdog_token={fixtures._q(token)}, "
                   f"watchdog_generation=1, watchdog_job_id={fixtures._q(key)} WHERE reminder_id={fixtures._q(reminder)}")
    before = {r['id'] for r in core.job_runs(client, queue)}
    start = len(receipts())
    if kind.endswith('bookkeeping'):
        fixtures._read_job(ctx, queue, reminder, reserved, token, 1)
    else:
        fixtures._read_job(ctx, queue, reminder)
    run = fixtures._finished(client, queue, before, 150)
    if run is None:
        return {'kind': kind, 'proven': False, 'reason': 'no run finished'}
    query = (f"SELECT count(*) FROM app.chat_messages m JOIN app.chat_scheduled_reads r ON r.attempt_message_id=m.id "
             f"WHERE r.reminder_id={fixtures._q(reminder)} AND m.id={fixtures._q(reserved)} "
             f"AND m.body LIKE {fixtures._q('%' + title + '%')} AND r.attempt_state='terminal'")
    end = time.monotonic() + 150
    while ctx['sql'](query) != ['1'] and time.monotonic() < end:
        time.sleep(1)
    observed = [r for r in receipts()[start:] if r.get('path') == '/v1/chat/completions']
    remove = f"UPDATE app.chat_messages SET body='wrong synthetic result' WHERE id={fixtures._q(reserved)}"
    result = effect_pair(ctx['sql'], run, query, ['1'], remove, observed, outbound=True)
    return {'kind': kind, 'proven': result['proven'], 'evidence': [result]}
