"""F3 model-fixture rows. Run only against a disposable test guest.

Fourteen rows read their own saved effects; Notes extraction stays incomplete
because the old text providers are stubs. ``model-remove-effect`` removes an effect
*after* a completed run, then repeats the identical read and judge. It is a
checker control, not a claim that a modified handler was installed. Internal
queues without an HTTP trigger use the existing fixture envelope helpers.
"""
import json
import hashlib
import os
import time
import uuid
from datetime import datetime
from pathlib import Path
from la_time import la_now

import parity_core as core
from job_rows import _owner_id
from job_rows_fixtures import (
    _q, _plant_model_route, _set_embedding_endpoint, _start_host_job,
    installed_manifest_hash, _finished,
)

CONTROL = 'model-remove-effect'
# Windows swaps in an installer that writes a .cmd launcher; None keeps the Linux one.
AGENT_INSTALLER = None
MODULES = {'backtrack', 'briefings', 'commitments', 'connectors', 'email', 'meals', 'meetings', 'memory', 'notes', 'people', 'tasks'}


def uid():
    return str(uuid.uuid4())


def call(client, method, path, body=None):
    status, out = client.call(method, path, body)
    assert status in (200, 201, 202), f'{method} {path}: HTTP {status}: {str(out)[:180]}'
    return out


def setup(client, ctx, embedding=False):
    fx = ctx.get('fx')
    if not fx:
        return False
    _plant_model_route(ctx, fx)
    if embedding:
        why = _set_embedding_endpoint(client, fx)
        assert why is None, why
    return True


def enqueue(ctx, module, kind, params):
    # A fresh install may have no module jobs to copy. Use the host's envelope
    # shape with the installed manifest, and never inherit another actor/hash.
    owner = _owner_id(ctx)
    key = 'm-' + hashlib.sha256(module.encode()).hexdigest()[:32]
    queue = key + '.' + kind
    payload = {'actorUserId': owner, 'moduleId': key, 'jobKind': queue,
               'manifestHash': installed_manifest_hash(ctx, module), 'params': params}
    ctx['sql']('INSERT INTO moss_queue.jobs(id,actor_user_id,queue,idempotency_key,payload,state,run_at,attempts,'
               'retry_limit,retry_delay_seconds,retry_backoff,lease_seconds) VALUES '
               f"(gen_random_uuid(),{_q(owner)},{_q(queue)},gen_random_uuid(),{_q(json.dumps(payload))}::jsonb,"
               "'pending',now(),0,0,30,true,120) RETURNING id")


def effect(ctx, run, query, wanted, remove, label):
    """Judge the same saved result before and after its removal. A broken baseline
    cannot masquerade as a successful negative control."""
    if run is None:
        return core.FAIL, f'no run finished; {label}'
    got = ctx['sql'](query)
    baseline = core.judge_run(run, got == wanted, f'{label}: {got!r}, wanted {wanted!r}')
    if ctx.get('negative') != CONTROL or baseline[0] != core.PASS:
        return baseline
    ctx['sql'](remove)
    got = ctx['sql'](query)
    return core.judge_run(run, got == wanted, f'effect removed; {label}: {got!r}, wanted {wanted!r}')


def started(client, kind):
    return {r['id'] for r in core.job_runs(client, kind)}


def plant_segment(ctx):
    owner, segment, device = _owner_id(ctx), uid(), uid()
    ctx['sql']("INSERT INTO app.backtrack_segments(id,owner_user_id,device_id,started_at,ended_at,client_started_at,"
               "app_name,bundle_id,window_title,body,body_hash) VALUES "
               f"({_q(segment)},{_q(owner)},{_q(device)},now(),now(),now(),'parity','proof.app','F3 screen',"
               f"'F3 screen passage',sha256(convert_to({_q(segment)},'UTF8'))) RETURNING id")
    return segment


def job_backtrack_index(client, ctx):
    if not setup(client, ctx, True):
        return core.INCOMPLETE, 'needs the local model fixture'
    kind = 'backtrack:backtrack.index'
    segment = plant_segment(ctx)
    before = started(client, kind)
    enqueue(ctx, 'backtrack', 'backtrack.index', {})
    run = _finished(client, kind, before, 120)
    where = f"source_kind='screen' AND source_path={_q('backtrack/' + segment)}"
    query = f"SELECT count(*) FROM app.memory_chunks WHERE {where} AND embedding IS NOT NULL AND embed_model_name='proof-embedding' AND text LIKE '%F3 screen passage%'"
    return effect(ctx, run, query, ['1'], f'UPDATE app.memory_chunks SET embedding=NULL WHERE {where}', 'screen passage and vector')


def briefing(client, ctx, scheduled):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    kind = 'briefings:briefings-run' + ('' if scheduled else '-now')
    made = call(client, 'POST', '/api/m/briefings/definitions', {
        'title': 'F3 ' + uid(), 'briefingType': 'morning', 'cadence': 'daily' if scheduled else 'manual',
        'enabled': True, 'selectedToolNames': [],
        'scheduleMetadata': {'timezone': 'America/Los_Angeles',
                             'targetTime': la_now().strftime('%H:%M')}})
    definition = made['definition']['id']
    before = started(client, kind)
    if scheduled:
        # Only this new definition's schedule is advanced.
        ctx['sql']("UPDATE moss_queue.schedules SET next_at=now()-interval '1 minute' "
                   f"WHERE payload->'params'->>'definition-id'={_q(definition)} RETURNING id")
    else:
        call(client, 'POST', f'/api/m/briefings/definitions/{definition}/run', {'idempotencyKey': uid()})
    run = _finished(client, kind, before, 240)
    where = f'definition_id={_q(definition)}'
    query = f"SELECT count(*) FROM app.briefing_runs WHERE {where} AND status='succeeded' AND length(summary_text)>0"
    return effect(ctx, run, query, ['1'], f'DELETE FROM app.briefing_runs WHERE {where}', 'saved successful briefing')


def job_briefings_run(client, ctx):
    return briefing(client, ctx, True)


def job_briefings_run_now(client, ctx):
    return briefing(client, ctx, False)


def job_commitments_extraction(client, ctx):
    # JS-553: this is an unprovable legacy no-op, not a Rust parity regression.
    # Keep the row visible, including in control runs; never count no effect as a pass.
    return core.INCOMPLETE, (
        'old Notes and Chat providers are stubs returning [] '
        '(packages/notes/src/commitment-provider.ts; packages/chat/src/commitment-provider.ts); '
        'both apps produce no candidate from notes; no saved effect to remove; '
        'real text extraction needs a future feature spec')


def job_classifier_sort(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    conn, owner = uid(), _owner_id(ctx)
    tool = {'name': 'turn_on', 'description': 'Turn a light on', 'group': 'lights', 'readOnly': False,
            'inputSchema': {'type': 'object', 'properties': {'light': {'type': 'string'}}, 'required': ['light']}}
    ctx['sql']('INSERT INTO app.integration_connections(id,owner_user_id,name,kind,url,discovered_tools,enabled_tools) '
               f"VALUES({_q(conn)},{_q(owner)},{_q('F3 lights ' + conn)},'mcp','http://127.0.0.1:9/',{_q(json.dumps([tool]))}::jsonb,ARRAY['turn_on']) RETURNING id")
    kind = 'integrations.classifier-sort'
    before = started(client, kind)
    call(client, 'PATCH', '/api/integrations/' + conn, {'classifierEnabled': True})
    run = _finished(client, kind, before, 150)
    query = f"SELECT classifier_sort->'entries'->'turn_on'->>'risk' FROM app.integration_connections WHERE id={_q(conn)}"
    return effect(ctx, run, query, ['write'],
                  f"UPDATE app.integration_connections SET classifier_sort='{{\"version\":1,\"entries\":{{}}}}'::jsonb WHERE id={_q(conn)}", 'stored tool sort')


def install_voice_agent(ctx):
    # The real runner needs an ACP program even when its selected provider is
    # the local model fixture. Reuse the established chat parity stand-in.
    from chat_row import install_agent
    from guest_setup_writes import FOLDER
    (AGENT_INSTALLER or install_agent)(FOLDER / 'runner', _owner_id(ctx), Path(__file__).with_name('standin_agent.py'),
                  'http://127.0.0.1:%d' % ctx['fx']['modelPort'])
    # The ACP stand-in uses its own fixture address, just like chat_row.run;
    # it has no external subscription or API credential to configure.
    ctx['sql']("UPDATE app.ai_provider_configs SET auth_method='cli',acp_agent_id='opencode',encrypted_credential='{}'::jsonb "
               f"WHERE owner_user_id={_q(_owner_id(ctx))} AND display_name='Proof model'")


def show_main(ctx, owner, thread):
    """The drawer shows the owner's most recently active drawer chat, and a voice request is only answered in Main
    when that is what the drawer shows. Earlier rows leave newer chats behind, so make Main the newest.
    MOSS_PARITY_SKIP_SHOW_MAIN=1 turns this off, to show the row fails without it."""
    if os.environ.get('MOSS_PARITY_SKIP_SHOW_MAIN') == '1':
        print('show_main skipped (MOSS_PARITY_SKIP_SHOW_MAIN=1)')
        return
    ctx['sql'](f"UPDATE app.chat_threads SET last_active_at = greatest(clock_timestamp(), (SELECT max(last_active_at) + interval '1 microsecond' FROM app.chat_threads WHERE owner_user_id={_q(owner)} AND surface='drawer')) WHERE id={_q(thread)} RETURNING 1")


VOICE_DEFERRED = 'another drawer chat was selected; the voice job deferred the request without a reply'


def break_voice_path(ctx, owner):
    """Voice control. MOSS_PARITY_VOICE_BREAK=1 makes another drawer chat the newest after Main was shown,
    so the drawer no longer shows Main. The product then holds the request back, and the row must fail."""
    if os.environ.get('MOSS_PARITY_VOICE_BREAK') != '1':
        return False
    ctx['sql']('INSERT INTO app.chat_threads(id,owner_user_id,title,incognito,surface,is_main,last_active_at) '
               f"VALUES({_q(uid())},{_q(owner)},'Other chat',false,'drawer',false,"
               f"(SELECT max(last_active_at) + interval '1 second' FROM app.chat_threads WHERE owner_user_id={_q(owner)} AND surface='drawer')) RETURNING 1")
    print('voice path broken (MOSS_PARITY_VOICE_BREAK=1): the drawer shows another chat')
    return True


def voice_state(ctx, owner, request, thread):
    """What the request and the drawer look like, for a failure message that names the cause."""
    shown = ctx['sql'](f"SELECT id FROM app.chat_threads WHERE owner_user_id={_q(owner)} AND surface='drawer' AND NOT incognito "
                       "ORDER BY last_active_at DESC, id LIMIT 1")
    state = ctx['sql'](f"SELECT state FROM app.chat_voice_requests WHERE id={_q(request)}")
    return f'request state {state}; the drawer shows {shown}, the request was planted in {[thread]}'


def job_voice_request(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    install_voice_agent(ctx)
    # Saving the default through Settings also updates the runner's account
    # configuration; planting a provider in SQL alone cannot do that.
    call(client, 'PUT', '/api/ai/chat-default', {'modelId': None})
    # The source is a Mac recording, unavailable on Linux. Plant its exact stored
    # handoff shape, then let the real host job and chat runner create the reply.
    owner, request = _owner_id(ctx), uid()
    threads = ctx['sql'](f"SELECT id FROM app.chat_threads WHERE owner_user_id={_q(owner)} AND is_main AND NOT incognito AND surface='drawer'")
    thread = threads[0] if threads else uid()
    if not threads:
        ctx['sql']('INSERT INTO app.chat_threads(id,owner_user_id,title,incognito,surface,is_main,last_active_at) '
                   f"VALUES({_q(thread)},{_q(owner)},'Main',false,'drawer',true,now())")
    show_main(ctx, owner, thread)
    broken = break_voice_path(ctx, owner)
    user, assistant, turn = uid(), uid(), uid()
    ctx['sql']('INSERT INTO app.chat_voice_requests(id,owner_user_id,thread_id,source_device_id,recording_id,fingerprint,'
               'transcript_revision,transcript,captured_at,automatic,auto_send,turn_id,user_message_id,assistant_message_id,state) '
               f"VALUES({_q(request)},{_q(owner)},{_q(thread)},'f3-device',{_q(uid())},{_q('a'*64)},1,"
               f"'Tell me about the garden',now(),true,true,{_q(turn)},{_q(user)},{_q(assistant)},'queued') RETURNING id")
    before = started(client, 'chat.voice-request')
    _start_host_job(ctx, 'chat.voice-request', {'resourceId': request, 'waited': 0})
    run = _finished(client, 'chat.voice-request', before, 150)
    if broken:
        # A 15-second re-offer (one wait unit) is the runner's deferred result.
        # A dispatch error instead schedules a 60-second retry (four units).
        check = ("SELECT count(*) FROM app.chat_voice_requests v WHERE v.id=" + _q(request)
                 + " AND v.state='queued' AND NOT EXISTS (SELECT 1 FROM app.chat_messages m WHERE m.id=v.assistant_message_id)"
                   " AND EXISTS (SELECT 1 FROM moss_queue.jobs j WHERE j.queue='chat.voice-request'"
                   " AND j.payload->'params'->>'resourceId'=v.id::text AND j.payload->'params'->>'waited'='1')")
        if run and run['state'] == 'completed' and ctx['sql'](check) == ['1']:
            return core.FAIL, VOICE_DEFERRED
        return core.INCOMPLETE, 'the voice control did not observe a deferred request without a reply'
    # The job offers asynchronously. Wait for its reserved reply, not just queue completion.
    query = (f"SELECT count(*) FROM app.chat_voice_requests v JOIN app.chat_messages m ON m.id=v.assistant_message_id "
             f"WHERE v.id={_q(request)} AND v.state='replied' AND m.body LIKE '%fixture reply%'")
    end = time.monotonic() + 90
    while run and ctx['sql'](query) != ['1'] and time.monotonic() < end:
        if ctx['sql'](f"SELECT state FROM app.chat_voice_requests WHERE id={_q(request)}") == ['interrupted']:
            break
        time.sleep(2)
    verdict = effect(ctx, run, query, ['1'], f"UPDATE app.chat_messages SET body='F3 removed reply' WHERE id={_q(assistant)}", 'voice reply and replied state')
    if verdict[0] == core.FAIL and ctx.get('negative') != CONTROL:
        return verdict[0], f'{verdict[1]} ({voice_state(ctx, owner, request, thread)})'
    return verdict


def vault_note(ctx):
    owner, note = _owner_id(ctx), uid()
    # Same private root the host configures in modules.rs. This is a fixture file,
    # not product I/O; the job itself must read through VaultContext.
    from guest_setup_writes import FOLDER
    relative = f'notes/generated/{note}/v1.md'
    path = FOLDER / 'modules' / 'private-notes' / owner / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text('F3 private vault garden passage ' + note)
    return relative, path


def vault_row(client, ctx, nudge):
    if not setup(client, ctx, True):
        return core.INCOMPLETE, 'needs the local model fixture'
    relative, path = vault_note(ctx)
    suffix = 'nudge' if nudge else 'sweep'
    kind = 'memory:memory.vault-ingest-' + suffix
    before = started(client, kind)
    try:
        if nudge:
            nid = uid()
            ctx['sql']('INSERT INTO app.memory_ingest_nudges(id,owner_user_id,source_path,op) '
                       f"VALUES({_q(nid)},{_q(_owner_id(ctx))},{_q(relative)},'upsert') RETURNING id")
            enqueue(ctx, 'memory', 'memory.vault-ingest-nudge', {'nudge-id': nid})
        else:
            call(client, 'POST', '/api/m/memory/vault-index/start', {})
        run = _finished(client, kind, before, 150)
        where = f"source_path={_q(relative)} AND owner_user_id={_q(_owner_id(ctx))}"
        query = f"SELECT count(*) FROM app.memory_chunks WHERE {where} AND embedding IS NOT NULL AND embed_model_name='proof-embedding' AND text LIKE '%F3 private vault garden passage%'"
        return effect(ctx, run, query, ['1'], f'UPDATE app.memory_chunks SET embedding=NULL WHERE {where}', 'private vault passage and vector')
    finally:
        path.unlink(missing_ok=True)
        path.parent.rmdir()


def job_vault_nudge(client, ctx):
    return vault_row(client, ctx, True)


def job_vault_sweep(client, ctx):
    return vault_row(client, ctx, False)


def job_reembed(client, ctx):
    if not setup(client, ctx, True):
        return core.INCOMPLETE, 'needs the local model fixture'
    # First obtain a real stored vector through Backtrack's public Memory call.
    segment = plant_segment(ctx)
    before = started(client, 'backtrack:backtrack.index')
    enqueue(ctx, 'backtrack', 'backtrack.index', {})
    run = _finished(client, 'backtrack:backtrack.index', before, 120)
    assert run and run['state'] == 'completed', 'could not seed a passage through the index job'
    path = 'backtrack/' + segment
    where = f"source_kind='screen' AND source_path={_q(path)}"
    ctx['sql'](f"UPDATE app.memory_chunks SET embed_model_name='f3-old-model' WHERE {where} RETURNING id")
    before = started(client, 'memory:memory.reembed-step')
    made = call(client, 'POST', '/api/m/memory/reembed/start', {})
    run = _finished(client, 'memory:memory.reembed-step', before, 180)
    rid = made['id']
    # A step may finish before the continuation chain swaps all vectors.
    end = time.monotonic() + 180
    while ctx['sql'](f'SELECT status FROM app.memory_reembed_runs WHERE id={_q(rid)}') == ['running'] and time.monotonic() < end:
        time.sleep(2)
    query = (f"SELECT count(*) FROM app.memory_chunks WHERE {where} AND embedding IS NOT NULL AND embed_model_name='proof-embedding' "
             f"AND EXISTS(SELECT 1 FROM app.memory_reembed_runs WHERE id={_q(rid)} AND status='done' AND total>0)")
    return effect(ctx, run, query, ['1'], f"UPDATE app.memory_chunks SET embedding=NULL WHERE {where}", 'completed re-embed and replaced vector model')


# Keep the ownership map explicit and re-apply it after guest_jobs' stand-in
# import filter, so Python's import cache cannot silently discard these rows.
ROWS = {
    'job:backtrack:backtrack.index': job_backtrack_index,
    'job:briefings:briefings-run': job_briefings_run,
    'job:briefings:briefings-run-now': job_briefings_run_now,
    'job:commitments:commitments-extraction': job_commitments_extraction,
    'job:host:integrations.classifier-sort': job_classifier_sort,
    'job:host:chat.voice-request': job_voice_request,
    'job:memory:memory.reembed-step': job_reembed,
    'job:memory:memory.vault-ingest-nudge': job_vault_nudge,
    'job:memory:memory.vault-ingest-sweep': job_vault_sweep,
}
core.JOB_ROWS.update(ROWS)
