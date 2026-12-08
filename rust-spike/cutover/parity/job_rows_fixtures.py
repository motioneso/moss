"""Job rows that need a local stand-in for an outside service (part 6p).

recording-import   a speech server on the host. The row uploads a phone ring recording through the real
                   upload route, and the meeting transcript must hold the speech server's own answer.
news-refresh       an https feed on the host. The server reaches it through the proof-only `fixture-web`
news-revalidate    build seam. The overview must list the feed's stories, and a source marked unavailable
                   must read healthy again after the daily check.
capture-maintenance a capture grant past its end time, planted in the database. No product route starts a
                   capture on the packaged server, so the plant stands in for the Mac that would.

`ctx['fx']` is the host fixture description (None when the run has no fixtures). `ctx['negative']` names a
control that stops a stand-in or changes the plant, so the row it targets must fail.
"""
import hashlib
import json
import secrets
import subprocess
import time
import urllib.request
from pathlib import Path

import parity_core as core
from parity_core import FAIL, PASS, INCOMPLETE, job_runs, judge_run, wait_job
from job_rows import advance_schedule, _owner_id

HOME = Path.home()
# Modules the fixture rows need installed first (they ship in the package but are not installed by default).
FIXTURE_MODULES = {'meetings', 'news'}
FEED_URL = 'https://feeds.proof.test/rss.xml'


def _fx(ctx):
    fx = ctx.get('fx')
    return fx, (None if fx else 'no local fixtures were set up for this run (pass --fixtures)')


def _stop(ctx, name):
    """Stops one host stand-in through the control tunnel."""
    port = ctx['fx']['controlPort']
    urllib.request.urlopen(f'http://127.0.0.1:{port}/stop-{name}', timeout=10).read()


def _q(text):
    return "'" + str(text).replace("'", "''") + "'"


# ---- recording-import -------------------------------------------------------------------------------

def _wav(ms):
    body = ms * 32
    head = (b'RIFF' + (36 + body).to_bytes(4, 'little') + b'WAVEfmt ' + (16).to_bytes(4, 'little')
            + (1).to_bytes(2, 'little') + (1).to_bytes(2, 'little') + (16000).to_bytes(4, 'little')
            + (32000).to_bytes(4, 'little') + (2).to_bytes(2, 'little') + (16).to_bytes(2, 'little')
            + b'data' + body.to_bytes(4, 'little'))
    return head + bytes(body)


def _sidecar(start, ms):
    return (f'{{"record":["{start}","start"]}},{{"btn":["{start + 1}","1"]}},{{"record":["{start + ms // 1000}","end"]}},'
            f'{{"duration":["{start + ms // 1000}","{ms}"]}}').encode()


def _plant_speech_route(ctx, fx):
    """The packaged install has no route that sets an AI provider. The provider, its sealed key and one
    speech model are written by the database admin, with the key sealed the way the server seals it."""
    ai_key = (HOME / '.moss-proof-ai-key').read_text().strip()
    sealed = subprocess.run([str(HOME / 'p/seal-ai-credential')], input='proof-speech-key', text=True, capture_output=True,
                            env={'JARVIS_AI_SECRET_KEY': ai_key}, check=True).stdout.strip()
    owner, provider, model = _owner_id(ctx), core_uuid(), core_uuid()
    ctx['sql']("DELETE FROM app.ai_configured_models WHERE display_name = 'Proof speech' RETURNING 1")
    ctx['sql']("DELETE FROM app.ai_provider_configs WHERE display_name = 'Proof speech' RETURNING 1")
    ctx['sql'](f"INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential,purpose)"
               f" VALUES({_q(provider)},{_q(owner)},'openai-compatible','Proof speech',{_q('http://127.0.0.1:%d' % fx['speechPort'])},{_q(sealed)}::jsonb,'voice') RETURNING 1")
    ctx['sql'](f"INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities)"
               f" VALUES({_q(model)},{_q(provider)},{_q(owner)},'proof-speech','Proof speech',ARRAY['transcription']) RETURNING 1")


def core_uuid():
    import uuid
    return str(uuid.uuid4())


def _device(client):
    """Pairs an Android phone through the product's own pairing routes (create, approve as the owner, redeem)."""
    import base64
    verifier = core_uuid()
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b'=').decode()
    s, attempt = client.call('POST', '/api/companion/pair', {'deviceName': 'Proof ring phone', 'platform': 'android', 'appVersion': '1',
                                                             'osVersion': '14', 'verifierHash': challenge})
    assert s == 200, f'pairing attempt returned HTTP {s}: {json.dumps(attempt)[:160]}'
    code = attempt['approvalPath'].split('code=')[1]
    s, _ = client.call('POST', '/api/companion/pair/decide', {'code': code, 'decision': 'approve'})
    assert s == 200, f'approving the phone returned HTTP {s}'
    s, issued = client.call('POST', '/api/companion/pair/redeem', {'attemptId': attempt['attemptId'], 'verifier': verifier})
    assert s == 200 and issued.get('status') == 'issued', f'redeeming the phone returned HTTP {s}'
    return issued['device']['id']


def job_recording_import(client, ctx):
    """Runs once per run. The capture row calls it too, to get a queued Meetings job to copy the envelope from."""
    if 'import_result' not in ctx:
        ctx['import_result'] = _recording_import(client, ctx)
    return ctx['import_result']


def _recording_import(client, ctx):
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'meetings:meetings.recording-import'
    _plant_speech_route(ctx, fx)
    device = _device(client)
    if ctx.get('negative') == 'stop-speech':
        _stop(ctx, 'speech')
    # 25 s of audio is two transcription windows of at most 20 s.
    ms, files = 25_000, {}
    files['packets'], files['sidecar'], files['wav'] = bytes([0, 3, 1, 2, 3, 1, 2, 4, 5]), _sidecar(1_700_000_000, ms), _wav(ms)
    recording = f'{1_700_000_000:010d}_ring-' + secrets.token_hex(4)
    info = {k: {'byteLength': len(v), 'sha256': hashlib.sha256(v).hexdigest()} for k, v in files.items()}
    before = {r['id'] for r in job_runs(client, kind)}
    s, made = client.call('POST', '/api/m/meetings/recording-uploads',
                          {'version': 3, 'sourceDeviceId': device, 'recordingId': recording, 'destination': {'intent': 'meeting'}, **info})
    if s != 201:
        return FAIL, f'reserving the upload returned HTTP {s}: {json.dumps(made)[:160]}'
    upload, chunk = made['id'], int(made.get('chunkBytes') or 1_000_000)
    for name, data in files.items():
        for i in range(0, max(len(data), 1), chunk):
            s, out = client.call_raw('PUT', f'/api/m/meetings/recording-uploads/{upload}/{name}/{i // chunk}', data[i:i + chunk])
            if s != 200:
                return FAIL, f'sending {name} part {i // chunk} returned HTTP {s}: {json.dumps(out)[:160]}'
    s, done = client.call('POST', f'/api/m/meetings/recording-uploads/{upload}/finalize')
    if s != 200 or not (done or {}).get('ready'):
        return FAIL, f'finalize returned HTTP {s}: {json.dumps(done)[:160]}'
    run = wait_job(client, kind, before, deadline=240)
    end, state, meeting = time.monotonic() + 60, {}, None
    while time.monotonic() < end:
        s, state = client.call('GET', f'/api/m/meetings/recording-imports/{upload}')
        if s == 200 and state.get('state') in ('complete', 'failed'):
            break
        time.sleep(2)
    meeting = state.get('meetingId') if isinstance(state, dict) else None
    text = ''
    if meeting:
        s, text = client.call('GET', f'/api/m/meetings/records/{meeting}/transcript?maxSegments=50&maxCharacters=20000')
        text = json.dumps(text)
    return judge_run(run, fx['speechMarker'] in text, f'import state {state.get("state") if isinstance(state, dict) else state}, transcript lacks the speech server answer')


# ---- news -------------------------------------------------------------------------------------------

def _news_source(client, ctx):
    """Saves the local feed as a news source once per run. Returns (error, nothing)."""
    if ctx.get('news'):
        return ctx['news'], None
    owner = _owner_id(ctx)
    # No model is set up, so a new site gets its policy verdict from a remembered one.
    ctx['sql'](f"INSERT INTO app.news_policy_verdicts(owner_user_id,canonical_domain,fingerprint,verdict,expires_at)"
               f" VALUES({_q(owner)},'feeds.proof.test','host-ai-v1','approved',now()+interval '1 hour')"
               f" ON CONFLICT (owner_user_id, canonical_domain) DO UPDATE SET fingerprint = 'host-ai-v1', verdict = 'approved', expires_at = now()+interval '1 hour' RETURNING 1")
    # A rerun on the same instance starts from no saved copy of the feed.
    ctx['sql']("DELETE FROM app.news_custom_sources WHERE canonical_domain = 'feeds.proof.test' RETURNING 1")
    ctx['sql'](f"DELETE FROM app.news_compilation_snapshots WHERE owner_user_id = {_q(owner)} RETURNING 1")
    s, shown = client.call('POST', '/api/m/news/sources/preview', {'input': FEED_URL})
    if s != 200 or shown.get('status') != 'ok':
        return None, f'previewing the local feed returned HTTP {s} {json.dumps(shown)[:160]}'
    if ctx.get('negative') == 'stop-feed':
        _stop(ctx, 'feed')
    s, saved = client.call('POST', '/api/m/news/sources', {'confirmationId': shown['confirmationId']})
    if s != 201:
        return None, f'saving the local feed returned HTTP {s} {json.dumps(saved)[:160]}'
    ctx['news'] = saved['source']['id']
    return ctx['news'], None


def job_news_refresh(client, ctx):
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'news:news-refresh'
    before = {r['id'] for r in job_runs(client, kind)}
    source, err = _news_source(client, ctx)
    if err:
        return FAIL, err
    run = wait_job(client, kind, before, deadline=240)
    end, seen = time.monotonic() + (45 if ctx.get('negative') == 'stop-feed' else 120), False
    while time.monotonic() < end and not seen:
        s, page = client.call('GET', '/api/m/news/overview')
        seen = s == 200 and fx['feedMarker'] in json.dumps(page)
        if not seen:
            time.sleep(3)
    return judge_run(run, seen, 'the overview lists no story from the local feed')


def job_news_revalidate(client, ctx):
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'news:news-revalidate'
    source, err = _news_source(client, ctx)
    if err:
        return FAIL, err
    pick = f"id = {_q(source)}"
    ctx['sql'](f"UPDATE app.news_custom_sources SET health_status = 'temporarily_unavailable' WHERE {pick} RETURNING 1")
    before = {r['id'] for r in job_runs(client, kind)}
    advance_schedule(ctx, kind)
    run = wait_job(client, kind, before, deadline=240)
    got = ctx['sql'](f"SELECT health_status FROM app.news_custom_sources WHERE {pick}")
    return judge_run(run, got == ['healthy'], f'the source reads {got}, wanted healthy')


# ---- capture-maintenance ----------------------------------------------------------------------------

def job_capture_maintenance(client, ctx):
    """A grant whose end time has passed, with the job queued for it. The check must revoke it."""
    kind = 'meetings:meetings.capture-maintenance'
    s, made = client.call('POST', '/api/m/meetings/records', {'requestKey': core_uuid(), 'title': 'capture proof ' + secrets.token_hex(3)})
    if s not in (200, 201):
        return FAIL, f'making the meeting returned HTTP {s}: {json.dumps(made)[:160]}'
    meeting = (made.get('record') or made.get('meeting') or made)['id']
    owner, grant, device = _owner_id(ctx), core_uuid(), core_uuid()
    live = ctx.get('negative') == 'live-grant'
    ends = "now() + interval '1 hour'" if live else "now() - interval '1 minute'"
    state = json.dumps({'maintenanceSequence': 0, 'automaticRecoveryCount': 0, 'gaps': [], 'gapLimitReached': False,
                        'generation': 0, 'desired': 'idle', 'originAt': time.strftime('%Y-%m-%dT%H:%M:%S.000Z', time.gmtime(time.time() - 600)),
                        'epochs': [], 'stopCutoffMs': None})
    claim = "now() + interval '1 hour'" if live else 'NULL'
    ctx['sql'](f"INSERT INTO app.meeting_capture_grants(id,meeting_id,owner_user_id,device_id,device_name,verifier_hash,status,expires_at,claim_expires_at,state_json,capability_revision)"
               f" VALUES({_q(grant)},{_q(meeting)},{_q(owner)},{_q(device)},'Proof Mac',{_q(secrets.token_hex(32))},'approved',{ends},{claim},{_q(state)},1) RETURNING 1")
    before = {r['id'] for r in job_runs(client, kind)}
    ctx['sql'](_enqueue(client, ctx, 'meetings', 'meetings.capture-maintenance', {'grant-id': grant, 'sequence': 0}) + ' RETURNING 1')
    run = wait_job(client, kind, before, deadline=120)
    got = ctx['sql'](f"SELECT status || '/' || coalesce((state_json::jsonb)->>'revocationReason','') FROM app.meeting_capture_grants WHERE id = {_q(grant)}")
    return judge_run(run, got == ['revoked/expired'], f'the grant reads {got}, wanted revoked/expired')


def _enqueue(client, ctx, module, kind, params):
    """An INSERT for one module queue job. Its envelope (module hash, retry columns) is copied from a job the
    server queued itself, because the server refuses a job stamped with another version of the module."""
    import hashlib as h
    key = 'm-' + h.sha256(module.encode()).hexdigest()[:32]
    like = _q(key + '.%')
    if not ctx['sql'](f"SELECT 1 FROM moss_queue.jobs WHERE queue LIKE {like} LIMIT 1"):
        job_recording_import(client, ctx)
    queue = f'{key}.{kind}'
    payload = (f"jsonb_set(payload, '{{params}}', {_q(json.dumps(params))}::jsonb) || jsonb_build_object('jobKind', {_q(queue)}::text)")
    return (f"INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts, retry_limit,"
            f" retry_delay_seconds, retry_backoff, lease_seconds) SELECT gen_random_uuid(), actor_user_id, {_q(queue)}, gen_random_uuid(),"
            f" {payload}, 'pending', now(), 0, retry_limit, retry_delay_seconds, retry_backoff, lease_seconds"
            f" FROM moss_queue.jobs WHERE queue LIKE {like} ORDER BY run_at DESC LIMIT 1")


# ---- model jobs (part 6r-a) -------------------------------------------------------------------------

HOST_MANIFEST = 'sha256:' + hashlib.sha256(b'moss-host-jobs').hexdigest()


def _plant_model_route(ctx, fx):
    """The packaged install has no route that sets an assistant model, so the provider (key sealed the way the
    server seals it) and one model are written by the database admin. The server then picks it through the
    capability router, as it would for a real provider."""
    ai_key = (HOME / '.moss-proof-ai-key').read_text().strip()
    sealed = subprocess.run([str(HOME / 'p/seal-ai-credential')], input='proof-model-key', text=True, capture_output=True,
                            env={'JARVIS_AI_SECRET_KEY': ai_key}, check=True).stdout.strip()
    owner, provider, model = _owner_id(ctx), core_uuid(), core_uuid()
    ctx['sql']("DELETE FROM app.ai_configured_models WHERE display_name = 'Proof model' RETURNING 1")
    ctx['sql']("DELETE FROM app.ai_provider_configs WHERE display_name = 'Proof model' RETURNING 1")
    ctx['sql'](f"INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential,purpose)"
               f" VALUES({_q(provider)},{_q(owner)},'openai-compatible','Proof model',{_q('http://127.0.0.1:%d/' % fx['modelPort'])},{_q(sealed)}::jsonb,'assistant') RETURNING 1")
    ctx['sql'](f"INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities)"
               f" VALUES({_q(model)},{_q(provider)},{_q(owner)},'proof-model','Proof model',ARRAY['chat','summarization','json']) RETURNING 1")


def _set_embedding_endpoint(client, fx):
    """Points embeddings at the model fixture through the product's own settings route."""
    s, out = client.call('PUT', '/api/m/memory/embedding',
                         {'url': 'http://127.0.0.1:%d/v1/embeddings' % fx['modelPort'], 'model': 'proof-embedding',
                          'apiKey': 'proof-embedding-key', 'confirmOffDevice': True})
    return None if s == 200 else f'saving the embedding endpoint returned HTTP {s}: {json.dumps(out)[:160]}'


def _plant_chat(ctx, turns):
    """One conversation with stored turns. Nothing on the packaged server saves a chat turn yet, so the
    database admin writes them. Returns (thread id, [message ids])."""
    owner, thread = _owner_id(ctx), core_uuid()
    ctx['sql'](f"INSERT INTO app.chat_threads(id,owner_user_id,title) VALUES({_q(thread)},{_q(owner)},'job proof') RETURNING 1")
    ids = []
    for i, (role, body) in enumerate(turns):
        mid = core_uuid()
        ids.append(mid)
        ctx['sql'](f"INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,created_at)"
                   f" VALUES({_q(mid)},{_q(thread)},{_q(owner)},{_q(role)},'stored',{_q(body)},now() - interval '{60 - i} seconds') RETURNING 1")
    return thread, ids


def _start_host_job(ctx, queue, params):
    """Queues one host job directly. The envelope is the one the server's own queue writes for a host kind."""
    owner = _owner_id(ctx)
    payload = {'actorUserId': owner, 'moduleId': queue.split('.')[0], 'jobKind': queue, 'manifestHash': HOST_MANIFEST, 'params': params}
    ctx['sql'](f"INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts, retry_limit,"
               f" retry_delay_seconds, retry_backoff, lease_seconds) VALUES (gen_random_uuid(), {_q(owner)}, {_q(queue)}, gen_random_uuid(),"
               f" {_q(json.dumps(payload))}::jsonb, 'pending', now(), 0, 0, 30, true, 120) RETURNING 1")


def _finished(client, kind, before, deadline):
    """The run this row started once it ends, or None when none ends in time (a model that is gone keeps a job retrying)."""
    try:
        return wait_job(client, kind, before, deadline=deadline)
    except AssertionError:
        return None


def _stop_model_if_asked(ctx):
    if ctx.get('negative') == 'stop-model':
        _stop(ctx, 'model')


def job_chat_summarize(client, ctx):
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'chat.summarize-conversation'
    _plant_model_route(ctx, fx)
    thread, ids = _plant_chat(ctx, [('user', 'We should plan the garden. I prefer tomatoes.'), ('assistant', 'Noted, tomatoes first.'),
                                     ('user', 'Also remember the shed needs a new door.'), ('assistant', 'I will remember the shed door.')])
    _stop_model_if_asked(ctx)
    before = {r['id'] for r in job_runs(client, kind)}
    _start_host_job(ctx, 'chat.summarize-conversation', {'threadId': thread, 'expectedRevision': 0,
                                                          'expectedCoveredThroughMessageId': '00000000-0000-4000-8000-000000000000',
                                                          'throughMessageId': ids[-1]})
    run = _finished(client, kind, before, 150)
    got = ctx['sql'](f"SELECT coalesce(conversation_summary,'') || '/' || summary_revision || '/' || coalesce(summary_covered_through_message_id::text,'')"
                     f" FROM app.chat_threads WHERE id = {_q(thread)}")
    ok = got == [f'fixture summary/1/{ids[-1]}']
    if run is None:
        return FAIL, f'no run ended; the thread reads {got}'
    return judge_run(run, ok, f'the thread reads {got}, wanted the fixture summary at revision 1 covering the last turn')


def job_chat_embed_turn(client, ctx):
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'chat.embed-turn'
    err = _set_embedding_endpoint(client, fx)
    if err:
        return FAIL, err
    thread, _ = _plant_chat(ctx, [('user', 'Which tomatoes grow best in shade?'), ('assistant', 'Cherry tomatoes cope with part shade.')])
    _stop_model_if_asked(ctx)
    before = {r['id'] for r in job_runs(client, kind)}
    _start_host_job(ctx, 'chat.embed-turn', {'threadId': thread})
    run = _finished(client, kind, before, 150)
    rows = ctx['sql'](f"SELECT count(*) || '/' || max(embed_model_name) FROM app.memory_chunks WHERE source_kind = 'chat' AND source_path = {_q(thread)}")
    ok = rows == ['1/proof-embedding']
    if run is None:
        return FAIL, f'no run ended; chunks read {rows}'
    if run['state'] == 'completed' and ok:
        # A repeat on unchanged text must leave the one row alone.
        again = {r['id'] for r in job_runs(client, kind)}
        _start_host_job(ctx, 'chat.embed-turn', {'threadId': thread})
        _finished(client, kind, again, 90)
        rows = ctx['sql'](f"SELECT count(*) FROM app.memory_chunks WHERE source_kind = 'chat' AND source_path = {_q(thread)}")
        ok = rows == ['1']
    return judge_run(run, ok, f'chunks for the turn read {rows}, wanted one row from the proof embedding model')


def job_chat_extract_facts(client, ctx):
    """One saved turn that states a preference. The job must file the candidate and promote it to a fact for the
    account. The fact is read back through the app's row-level-secured role, once as the owner and once as a
    second account, which must see nothing."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'chat.extract-facts'
    _plant_model_route(ctx, fx)
    thread, ids = _plant_chat(ctx, [('user', 'Please remember that I prefer oat milk in my coffee.'), ('assistant', 'Noted, oat milk in your coffee.')])
    _stop_model_if_asked(ctx)
    before = {r['id'] for r in job_runs(client, kind)}
    _start_host_job(ctx, 'chat.extract-facts', {'threadId': thread, 'userMessageId': ids[0], 'assistantMessageId': ids[1]})
    run = _finished(client, kind, before, 150)
    owner = _owner_id(ctx)
    other = core_uuid()
    facts = ("SELECT f.predicate || '/' || f.object_text || '/' || f.status FROM app.memory_facts f"
             f" JOIN app.memory_fact_sources s ON s.fact_id = f.id JOIN app.memory_episodes e ON e.id = s.episode_id WHERE e.source_ref = {_q(thread)}")
    mine = ctx['sql'](facts, 'jarvis_app_runtime', owner)
    # The control reads the second account's view without the row guard, so the owner's fact shows through.
    theirs = ctx['sql'](facts) if ctx.get('negative') == 'facts-unguarded' else ctx['sql'](facts, 'jarvis_app_runtime', other)
    episodes = ctx['sql'](f"SELECT count(*) FROM app.memory_episodes WHERE source_ref = {_q(thread)}")
    ok = mine == ['prefers/oat milk in coffee/active'] and theirs == []
    if run is None:
        return FAIL, f'no run ended; the account holds {mine} (episodes {episodes})'
    return judge_run(run, ok, f'the account holds {mine}, a second account sees {theirs}; wanted one active preference only for the owner')


def job_integrations_classifier_prepare(client, ctx):
    """One connection with one tool. Switching its classifier on through the app queues a sort, and the finished sort
    queues the preparation. The model's setup notes must land on the connection, and a second account must not see them."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'integrations.classifier-prepare'
    _plant_model_route(ctx, fx)
    owner, other, conn = _owner_id(ctx), core_uuid(), core_uuid()
    tool = {'name': 'turn_on', 'description': 'Turn a light on', 'group': 'lights', 'readOnly': False,
            'inputSchema': {'type': 'object', 'properties': {'light': {'type': 'string'}}, 'required': ['light']}}
    ctx['sql'](f"INSERT INTO app.integration_connections(id,owner_user_id,name,kind,url,discovered_tools,enabled_tools)"
               f" VALUES({_q(conn)},{_q(owner)},'Proof lights','mcp','http://127.0.0.1:9/',{_q(json.dumps([tool]))}::jsonb,ARRAY['turn_on']) RETURNING 1")
    _stop_model_if_asked(ctx)
    before = {r['id'] for r in job_runs(client, kind)}
    s, out = client.call('PATCH', f'/api/integrations/{conn}', {'classifierEnabled': True})
    if s != 200:
        return FAIL, f'switching the classifier on returned HTTP {s}: {json.dumps(out)[:120]}'
    run = _finished(client, kind, before, 150)
    read = f"SELECT classifier_preparation->'entries'->'turn_on'->>'description' FROM app.integration_connections WHERE id = {_q(conn)}"
    mine = ctx['sql'](read, 'jarvis_app_runtime', owner)
    theirs = ctx['sql'](read, 'jarvis_app_runtime', other)
    ok = mine == ['Turn one light on.'] and theirs == []
    if run is None:
        return FAIL, f'no preparation run ended; the connection holds {mine}'
    return judge_run(run, ok, f'the connection holds {mine}, a second account sees {theirs}; wanted the setup notes only for the owner')


def job_notes_sync(client, ctx):
    """A linked notes folder holding one new file. The sync must index it, which needs the embedding model."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'notes:notes.sync'
    err = _set_embedding_endpoint(client, fx)
    if err:
        return FAIL, err
    s, listing = client.call('GET', '/api/m/notes/notes-source/directories')
    if s != 200 or not listing.get('directories'):
        return FAIL, f'no notes root offered: HTTP {s}'
    import os
    path = os.path.join(listing['directories'][0]['path'], 'job-notes')
    os.makedirs(path, exist_ok=True)
    marker = 'syncproof-' + secrets.token_hex(4)
    with open(os.path.join(path, f'{marker}.md'), 'w') as f:
        f.write(f'# Garden {marker}\n\nThe shed door needs paint before spring.\n')
    # Linking queues a first sync, so the stop has to come before it.
    _stop_model_if_asked(ctx)
    s, out = client.call('PUT', '/api/m/notes/notes-source', {'path': path})
    if s != 200:
        return FAIL, f'linking the notes folder returned HTTP {s}: {json.dumps(out)[:120]}'
    before = {r['id'] for r in job_runs(client, kind)}
    tick = 'notes:notes.sync-tick'
    advance_schedule(ctx, tick)
    run = _finished(client, kind, before, 150)
    got = ctx['sql'](f"SELECT count(*) FROM app.memory_chunks WHERE source_kind = 'notes' AND embed_model_name = 'proof-embedding' AND text LIKE {_q('%' + marker + '%')}")
    if run is None:
        return FAIL, f'no sync run ended; chunks for the file read {got}'
    return judge_run(run, got not in ([], ['0']), f'no chunk from the proof embedding model holds the file text (chunks read {got})')


core.JOB_ROWS.update({
    'job:host:chat.summarize-conversation': job_chat_summarize,
    'job:host:chat.embed-turn': job_chat_embed_turn,
    'job:host:chat.extract-facts': job_chat_extract_facts,
    'job:host:integrations.classifier-prepare': job_integrations_classifier_prepare,
    'job:notes:notes.sync': job_notes_sync,
    'job:meetings:meetings.recording-import': job_recording_import,
    'job:news:news-refresh': job_news_refresh,
    'job:news:news-revalidate': job_news_revalidate,
    'job:meetings:meetings.capture-maintenance': job_capture_maintenance,
})
