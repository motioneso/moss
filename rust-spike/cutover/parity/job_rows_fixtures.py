"""Job rows that need a local stand-in for an outside service (part 6p).

recording-import   a speech server on the host. The row uploads a phone ring recording through the real
                   upload route, and the meeting transcript must hold the speech server's own answer.
news-refresh       HTTPS RSS, either a local debug fixture or a public synthetic release fixture.
news-revalidate    The overview must list the feed's stories, and a source marked unavailable must
                   read healthy again after the daily check.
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
import uuid
import urllib.request
from pathlib import Path

import parity_core as core
from parity_core import FAIL, PASS, INCOMPLETE, job_runs, judge_run, wait_job
from job_rows import advance_schedule, _owner_id

HOME = Path.home()


def seal_program():
    """The seal-ai-credential helper: ~/p/seal-ai-credential, or the .exe beside it on Windows."""
    exe = HOME / 'p/seal-ai-credential.exe'
    return exe if exe.is_file() else HOME / 'p/seal-ai-credential'


# Modules the fixture rows need installed first (they ship in the package but are not installed by default).
FIXTURE_MODULES = {'meetings', 'news'}
FEED_URL = 'https://feeds.proof.test/rss.xml'


def _fx(ctx):
    fx = ctx.get('fx')
    return fx, (None if fx else 'no fixtures were set up for this run (pass --fixtures or --public-news for News)')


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
    sealed = subprocess.run([str(seal_program())], input='proof-speech-key', text=True, capture_output=True,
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
    """Saves the fixture feed once per run. Public fixtures use the normal release fetch path."""
    if ctx.get('news'):
        return ctx['news'], None
    owner = _owner_id(ctx)
    fx = ctx['fx']
    domain = fx.get('feedHost', 'feeds.proof.test')
    feed_url = fx.get('feedUrl', FEED_URL)
    # No model is set up, so a new site gets its policy verdict from a remembered one.
    ctx['sql'](f"INSERT INTO app.news_policy_verdicts(owner_user_id,canonical_domain,fingerprint,verdict,expires_at)"
               f" VALUES({_q(owner)},{_q(domain)},'host-ai-v1','approved',now()+interval '1 hour')"
               f" ON CONFLICT (owner_user_id, canonical_domain) DO UPDATE SET fingerprint = 'host-ai-v1', verdict = 'approved', expires_at = now()+interval '1 hour' RETURNING 1")
    # A rerun on the same instance starts from no saved copy of the feed.
    ctx['sql'](f"DELETE FROM app.news_custom_sources WHERE owner_user_id = {_q(owner)} AND canonical_domain = {_q(domain)} RETURNING 1")
    ctx['sql'](f"DELETE FROM app.news_compilation_snapshots WHERE owner_user_id = {_q(owner)} RETURNING 1")
    s, shown = client.call('POST', '/api/m/news/sources/preview', {'input': feed_url})
    if s != 200 or shown.get('status') != 'ok':
        return None, f'previewing the fixture feed returned HTTP {s} {json.dumps(shown)[:160]}'
    if ctx.get('negative') == 'stop-feed':
        _stop(ctx, 'feed')
    s, saved = client.call('POST', '/api/m/news/sources', {'confirmationId': shown['confirmationId']})
    if s != 201:
        return None, f'saving the fixture feed returned HTTP {s} {json.dumps(saved)[:160]}'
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
    return judge_run(run, seen, 'the overview lists no story from the fixture feed')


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
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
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


def installed_manifest_hash(ctx, module):
    """The module's manifest hash as the server computes it: sha256 of the installed manifest as compact,
    key-sorted JSON. The catalog keeps the manifest in plain jsonb for every module that is not local."""
    import hashlib as h
    rows = ctx['sql'](f"SELECT (state->'installed'->{_q(module)}->'manifest')::text FROM moss_modules.catalog WHERE id = true")
    assert rows and rows[0] != '', f'no installed manifest for {module}'
    text = json.dumps(json.loads(rows[0]), sort_keys=True, separators=(',', ':'), ensure_ascii=False)
    return 'sha256:' + h.sha256(text.encode()).hexdigest()


def _enqueue_any(module, kind, params, actor=None, manifest_hash=None):
    """Like _enqueue, for a module that has queued nothing yet. The envelope is copied from the newest job of any
    module and only the queue name and parameters change. `actor` queues the job as another account."""
    import hashlib as h
    queue = f"m-{h.sha256(module.encode()).hexdigest()[:32]}.{kind}"
    payload = (f"jsonb_set(payload, '{{params}}', {_q(json.dumps(params))}::jsonb) || jsonb_build_object('jobKind', {_q(queue)}::text, 'moduleId', {_q(queue.split('.')[0])}::text"
               + (f", 'manifestHash', {_q(manifest_hash)}::text" if manifest_hash else '') + ')')
    who = _q(actor) + '::uuid' if actor else 'actor_user_id'
    return (f"INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts, retry_limit,"
            f" retry_delay_seconds, retry_backoff, lease_seconds) SELECT gen_random_uuid(), {who}, {_q(queue)}, gen_random_uuid(),"
            f" {payload}, 'pending', now(), 0, retry_limit, retry_delay_seconds, retry_backoff, lease_seconds"
            f" FROM moss_queue.jobs WHERE queue LIKE 'm-%' ORDER BY run_at DESC LIMIT 1")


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
    sealed = subprocess.run([str(seal_program())], input='proof-model-key', text=True, capture_output=True,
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
    payload = {'actorUserId': owner, 'moduleId': queue.split('.')[0], 'jobKind': queue, 'manifestHash': HOST_MANIFEST}
    if params:
        payload['params'] = params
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
    # Candidate signatures dedupe per owner, across conversations. A new thread
    # alone cannot give a previously promoted candidate a new source link.
    preference = 'oat milk in coffee for proof ' + core_uuid()
    thread, ids = _plant_chat(ctx, [('user', f'Please remember that I prefer {preference}.'), ('assistant', f'Noted, {preference}.')])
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
    ok = mine == [f'prefers/{preference}/active'] and theirs == []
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
               f" VALUES({_q(conn)},{_q(owner)},{_q('Proof lights ' + conn)},'mcp','http://127.0.0.1:9/',{_q(json.dumps([tool]))}::jsonb,ARRAY['turn_on']) RETURNING 1")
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


# ---- heartbeat check-ins (part 6u08 and 6u10) --------------------------------------------------------

def _second_account(ctx):
    """A second account made by copying the first one's row with a new id and address, plus a due task of its own
    whose title the owner's check-in must never carry. It is not a bootstrap owner, so the server's owner lookup
    keeps returning the real owner. Returns (account id, task title)."""
    owner, other, tid = _owner_id(ctx), core_uuid(), core_uuid()
    title = 'OTHER-ACCOUNT-ONLY ' + secrets.token_hex(3)
    ctx['sql'](f"INSERT INTO app.users SELECT (jsonb_populate_record(NULL::app.users, to_jsonb(u) || jsonb_build_object('id', {_q(other)}::text,"
               f" 'is_bootstrap_owner', false, 'email', {_q('second-' + other[:8] + '@proof.test')}))).* FROM app.users u WHERE u.id = {_q(owner)} RETURNING 1")
    lid = core_uuid()
    ctx['sql'](f"INSERT INTO app.task_lists(id, owner_user_id, name) VALUES({_q(lid)}, {_q(other)}, 'Personal') RETURNING 1")
    ctx['sql'](f"INSERT INTO app.tasks(id, owner_user_id, list_id, title, due_at) VALUES({_q(tid)}, {_q(other)}, {_q(lid)}, {_q(title)}, now() + interval '2 hours') RETURNING 1")
    return other, title


def _beat(client, ctx, owner):
    """Makes the owner due, queues one beat for the revision the settings hold, and returns its finished run."""
    ctx['sql'](f"UPDATE app.heartbeat_settings SET next_due_at = now() - interval '1 minute' WHERE owner_user_id = {_q(owner)} RETURNING 1")
    rev = ctx['sql'](f"SELECT revision FROM app.heartbeat_settings WHERE owner_user_id = {_q(owner)}")
    before = {r['id'] for r in job_runs(client, 'chat.heartbeat-beat')}
    _start_host_job(ctx, 'chat.heartbeat-beat', {'resourceId': core_uuid(), 'version': int(rev[0]) if rev else 0})
    return _finished(client, 'chat.heartbeat-beat', before, 150)


def _check_ins(ctx, owner, actor=None, guarded=True):
    """How many check-in messages the account sees, and how many of those name `mark`."""
    q = (f"SELECT count(*) FROM app.chat_messages WHERE owner_user_id = {_q(owner)}"
         f" AND model_metadata->'origin'->>'kind' = 'heartbeat'")
    return int(ctx['sql'](q, 'jarvis_app_runtime', actor or owner)[0]) if guarded else int(ctx['sql'](q)[0])


def quiet_heartbeat(ctx, sleep=time.sleep, now=time.monotonic, patience=90):
    """A fresh owner has no settings row and counts as due, so the server's own sweep queues a check-in for them. That
    check-in would add to the counts this row measures. Drop the sweep schedule (later rows expect none armed) and wait
    until no sweep or beat is queued or running, then return the owner's counts to measure against.
    Returns (check-ins, notification jobs) the owner holds now."""
    owner = _owner_id(ctx)
    ctx['sql']("DELETE FROM moss_queue.schedules WHERE queue = 'chat.heartbeat-sweep' RETURNING 1")
    busy = ("SELECT count(*) FROM moss_queue.jobs WHERE queue IN ('chat.heartbeat-sweep', 'chat.heartbeat-beat')"
            " AND state IN ('pending', 'running')")
    end = now() + patience
    left = int(ctx['sql'](busy)[0])
    while left and now() < end:
        sleep(2)
        left = int(ctx['sql'](busy)[0])
    if left:
        raise RuntimeError('a heartbeat sweep or beat is still queued or running, so check-ins cannot be counted against a quiet baseline')
    notes = int(ctx['sql'](f"SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id = {_q(owner)} AND queue = 'chat.heartbeat-notify'")[0])
    return _check_ins(ctx, owner), notes


def heartbeat_counts_ok(mine, carries, leaked, notes, theirs, base):
    """`base` is (check-ins, notification jobs) held before the beat. The beat must add one of each."""
    return mine == base[0] + 1 and carries == '1' and leaked == '0' and notes == base[1] + 1 and theirs == 0


def job_chat_heartbeat_beat(client, ctx):
    """One due task. The beat must publish one check-in in the owner's chat and queue one notification. A second
    account's due task must not appear in it, and the second account must not see the check-in. Then a used-up
    allowance and a muted topic must each add nothing."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    _plant_model_route(ctx, fx)
    owner = _owner_id(ctx)
    base = quiet_heartbeat(ctx)
    other, other_title = _second_account(ctx)
    title = 'Proof dentist ' + secrets.token_hex(3)
    due = time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(time.time() + 3 * 3600))
    s, made = client.call('POST', '/api/m/tasks/tasks', {'title': title, 'dueAt': due})
    if s not in (200, 201):
        return FAIL, f'planting the due task returned HTTP {s}: {json.dumps(made)[:120]}'
    _stop_model_if_asked(ctx)
    run = _beat(client, ctx, owner)
    mine = _check_ins(ctx, owner)
    carries = ctx['sql'](f"SELECT count(*) FROM app.chat_messages WHERE owner_user_id = {_q(owner)} AND model_metadata->'origin'->>'kind' = 'heartbeat'"
                         f" AND body LIKE {_q('%' + title + '%')}")[0]
    leaked = ctx['sql'](f"SELECT count(*) FROM app.chat_messages WHERE owner_user_id = {_q(owner)} AND body LIKE {_q('%' + other_title + '%')}")[0]
    notes = int(ctx['sql'](f"SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id = {_q(owner)} AND queue = 'chat.heartbeat-notify'")[0])
    # The control reads the second account's view without the row guard, so the owner's check-in shows through.
    theirs = _check_ins(ctx, owner, other, guarded=ctx.get('negative') != 'heartbeat-unguarded')
    if run is None:
        return FAIL, f'no beat run ended; the owner holds {mine} check-ins'
    if not heartbeat_counts_ok(mine, carries, leaked, notes, theirs, base):
        occ = ctx['sql'](f"SELECT string_agg(outcome || ':' || item_count, ',') FROM app.heartbeat_occurrences WHERE owner_user_id = {_q(owner)}")
        return FAIL, (f'owner holds {mine} check-ins ({carries} naming the task), {notes} notification jobs, the other account\'s task '
                      f'appeared {leaked} times and the other account sees {theirs}; wanted {base[0] + 1}, 1, {base[1] + 1}, 0 and 0 (held {base[0]} check-ins and {base[1]} notification jobs before the beat). '
                      f'Beat run: {json.dumps(run)[:300]}. Occurrences: {occ}. '
                      f'Settings: {ctx["sql"](f"SELECT sources::text || enabled::text FROM app.heartbeat_settings WHERE owner_user_id = {_q(owner)}")}. '
                      f'Task: {ctx["sql"](f"SELECT status || due_at::text FROM app.tasks WHERE title = {_q(title)}")}. '
                      f'Checkpoints: {ctx["sql"](f"SELECT string_agg(source, chr(44)) FROM app.heartbeat_source_checkpoints WHERE owner_user_id = {_q(owner)}")}')
    # A muted topic: a new due task carrying the muted word must add nothing.
    ctx['sql'](f"INSERT INTO app.heartbeat_mutes(id, owner_user_id, scope, topic, label) VALUES({_q(core_uuid())}, {_q(owner)}, 'topic', 'quietword', 'quietword') RETURNING 1")
    s, _ = client.call('POST', '/api/m/tasks/tasks', {'title': 'quietword errand ' + secrets.token_hex(3), 'dueAt': due})
    run = _beat(client, ctx, owner)
    held = ctx['sql'](f"SELECT count(*) FROM app.chat_messages WHERE owner_user_id = {_q(owner)} AND body LIKE '%quietword%'")[0]
    if run is None or _check_ins(ctx, owner) != base[0] + 1 or held != '0':
        return FAIL, f'a muted topic still left {_check_ins(ctx, owner)} check-ins, {held} naming it (wanted {base[0] + 1} and 0)'
    # A used-up allowance: the owner has spent every send for the days around today.
    ctx['sql']("INSERT INTO app.heartbeat_allowance_charges(owner_user_id, local_date, occurrence_id, attempt)"
               f" SELECT {_q(owner)}, current_date + d, gen_random_uuid(), a FROM generate_series(-1, 1) d, generate_series(1, 12) a RETURNING 1")
    s, _ = client.call('POST', '/api/m/tasks/tasks', {'title': 'Allowance probe ' + secrets.token_hex(3), 'dueAt': due})
    run = _beat(client, ctx, owner)
    if run is None or _check_ins(ctx, owner) != base[0] + 1:
        return FAIL, f'a used-up allowance still left {_check_ins(ctx, owner)} check-ins (wanted {base[0] + 1})'
    ctx['sql'](f"DELETE FROM app.heartbeat_allowance_charges WHERE owner_user_id = {_q(owner)} RETURNING 1")
    return judge_run(run, True)


def job_chat_heartbeat_sweep(client, ctx):
    """Two owners, both due. Two sweeps must queue exactly one beat for each of them."""
    owner = _owner_id(ctx)
    other, _ = _second_account(ctx)
    ids = (owner, other)
    ctx['sql'](f"DELETE FROM app.heartbeat_settings WHERE owner_user_id IN ({_q(owner)}, {_q(other)}) RETURNING 1")
    seen = {r[0] for r in [[x] for x in ctx['sql']("SELECT id FROM moss_queue.jobs WHERE queue = 'chat.heartbeat-beat'")]}
    run = None
    for _ in range(2):
        before = {r['id'] for r in job_runs(client, 'chat.heartbeat-sweep')}
        _start_host_job(ctx, 'chat.heartbeat-sweep', {})
        run = _finished(client, 'chat.heartbeat-sweep', before, 150)
        if run is None:
            return FAIL, 'a sweep run never ended'
    counts = []
    for who in ids:
        rows = ctx['sql'](f"SELECT id FROM moss_queue.jobs WHERE queue = 'chat.heartbeat-beat' AND actor_user_id = {_q(who)}")
        counts.append(len([i for i in rows if i not in seen]))
    # The isolation probe after this row expects every queued job to belong to the owner.
    ctx['sql'](f"DELETE FROM moss_queue.jobs WHERE actor_user_id = {_q(other)} RETURNING 1")
    verdict = judge_run(run, counts == [1, 1], f'two sweeps queued {counts} beats for the two owners; wanted one each')
    if verdict[0] != PASS:
        return verdict
    return _sweep_after_restart(client, ctx, owner)


def _restart_server(client):
    """Restarts the Moss service on the guest, as a reboot would, and waits for it to answer."""
    import os
    from guest_setup_writes import FOLDER, client as make_client
    env = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{os.getuid()}/bus')
    units = [u for u in (HOME / '.config/systemd/user').glob('*.service') if str(FOLDER) in u.read_text()]
    assert len(units) == 1, f'expected one Moss service unit, found {units}'
    try:
        subprocess.run(['systemctl', '--user', 'restart', units[0].name], check=True, env=env)
    except subprocess.CalledProcessError:
        shown = subprocess.run(['systemctl', '--user', 'status', units[0].name, '--no-pager'], capture_output=True, text=True, env=env)
        raise AssertionError(f'the restart failed: {shown.stdout[-400:]}')
    # The server rewrites its address file as it starts, so each try reads it again.
    # A debug package takes about ten minutes to start its module host, and the catalog answers 503 until then.
    end = time.monotonic() + 1200
    while True:
        try:
            fresh = make_client()
            fresh.wait('/api/modules/catalog-view', ok=(200, 401, 403), deadline=5)
            break
        except Exception:
            assert time.monotonic() < end, 'the server did not answer within 1200s of the restart'
            time.sleep(3)
    # The restarted server may listen on a new port, and the rows after this one reuse this client.
    client.origin = fresh.origin


def _sweep_after_restart(client, ctx, owner):
    """The saved sweep schedule is removed, the server restarts, and nobody signs in. The server must save the
    schedule again itself, and when it is due the sweep must run."""
    sched = "FROM moss_queue.schedules WHERE queue = 'chat.heartbeat-sweep'"
    done = "SELECT count(*) FROM moss_queue.jobs WHERE queue = 'chat.heartbeat-sweep' AND state = 'completed'"
    ctx['sql'](f"DELETE {sched} RETURNING 1")
    try:
        _restart_server(client)
        if ctx.get('negative') == 'no-start-schedule':
            ctx['sql'](f"DELETE {sched} RETURNING 1")
        saved = 0
        for _ in range(100):
            saved = int(ctx['sql'](f"SELECT count(*) {sched} AND actor_user_id = {_q(owner)}")[0])
            if saved == 1 or ctx.get('negative') == 'no-start-schedule':
                break
            time.sleep(3)
        if saved != 1:
            return FAIL, f'after a restart with nobody signed in, {saved} sweep schedules were saved; wanted 1'
        before = int(ctx['sql'](done)[0])
        ctx['sql'](f"UPDATE moss_queue.schedules SET next_at = now() WHERE queue = 'chat.heartbeat-sweep' RETURNING 1")
        end = time.monotonic() + 120
        while int(ctx['sql'](done)[0]) <= before:
            if time.monotonic() > end:
                return FAIL, 'the saved sweep schedule came due after the restart but no sweep ran'
            time.sleep(3)
        return PASS, ''
    finally:
        # Later rows expect only their own queued jobs, so the schedule does not stay armed.
        ctx['sql'](f"DELETE {sched} RETURNING 1")


# ---- scheduled task reads (part 6u13 and 6u14) --------------------------------------------------------

READ_FAILED_TEXT = "I read the task, but couldn't produce a reliable report."
INTERRUPTED_TEXT = 'This task check was interrupted before its result was saved.'


def _plant_read(client, ctx, owner, title):
    """One task, one chat message to answer, and a one-time scheduled read of that task that is due in a second.
    Returns (reminder id, reserved message id, task id)."""
    s, made = client.call('POST', '/api/m/tasks/tasks', {'title': title})
    if s not in (200, 201):
        return None
    task = (made.get('task') or made)['id']
    reminder, reserved, source = core_uuid(), core_uuid(), core_uuid()
    thread = ctx['sql'](f"SELECT id FROM app.chat_threads WHERE owner_user_id = {_q(owner)} AND is_main")
    if not thread:
        thread = [core_uuid()]
        ctx['sql'](f"INSERT INTO app.chat_threads(id, owner_user_id, title, is_main) VALUES({_q(thread[0])}, {_q(owner)}, 'Chat', true) RETURNING 1")
    ctx['sql'](f"INSERT INTO app.chat_messages(id, thread_id, owner_user_id, role, status, body, model_metadata)"
               f" VALUES({_q(source)}, {_q(thread[0])}, {_q(owner)}, 'user', 'stored', 'read my task', '{{}}'::jsonb) RETURNING 1")
    ctx['sql'](f"INSERT INTO app.chat_reminders(id, owner_user_id, thread_id, source_message_id, reserved_message_id, reminder_text, delay_seconds, due_at, timing)"
               f" VALUES({_q(reminder)}, {_q(owner)}, {_q(thread[0])}, {_q(source)}, {_q(reserved)}, 'Check the task', 1, now(), 'relative') RETURNING 1")
    ctx['sql'](f"INSERT INTO app.chat_scheduled_reads(reminder_id, owner_user_id, operation, item_id) VALUES({_q(reminder)}, {_q(owner)}, 'tasks.get', {_q(task)}) RETURNING 1")
    time.sleep(1.5)
    return reminder, reserved, task


def _read_job(ctx, queue, reminder, reserved=None, token=None, step=None):
    params = {'resourceId': reminder, 'version': 1}
    if reserved:
        params['idempotencyKey'] = reserved
    if token:
        params['operationId'] = token
    if step:
        params['step'] = step
    _start_host_job(ctx, queue, params)


def _reports(ctx, reserved, guarded_as=None):
    """Messages stored under the occurrence's reserved id, as the owner or as the account named."""
    q = f"SELECT count(*) FROM app.chat_messages WHERE id = {_q(reserved)}"
    return int(ctx['sql'](q, 'jarvis_app_runtime', guarded_as)[0]) if guarded_as else int(ctx['sql'](q)[0])


def _posted(ctx, owner, since, title):
    """Every non-user message the owner got since `since` that is this occurrence's report or one of its failure texts."""
    return int(ctx['sql'](f"SELECT count(*) FROM app.chat_messages WHERE owner_user_id = {_q(owner)} AND role <> 'user' AND created_at >= {_q(since)}"
                          f" AND (body LIKE {_q('%' + title + '%')} OR body LIKE 'I read the task, but%' OR body LIKE 'This task check was interrupted%')")[0])


def job_chat_scheduled_read(client, ctx):
    """A one-time scheduled read. The read job must leave exactly one report in the owner's chat, still one after a
    second job for the same occurrence, and invisible to a second account. Then, with the model out of reach, a new
    occurrence must end with the failed-report message and not with silence."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    _plant_model_route(ctx, fx)
    owner = _owner_id(ctx)
    other, _ = _second_account(ctx)
    title = 'Proof scheduled read ' + secrets.token_hex(3)
    since = ctx['sql']("SELECT clock_timestamp()")[0]
    planted = _plant_read(client, ctx, owner, title)
    if not planted:
        return FAIL, 'planting the task returned an error'
    reminder, reserved, _task = planted
    _stop_model_if_asked(ctx)
    before = {r['id'] for r in job_runs(client, 'chat.scheduled-read')}
    _read_job(ctx, 'chat.scheduled-read', reminder)
    run = _finished(client, 'chat.scheduled-read', before, 150)
    body = ctx['sql'](f"SELECT body FROM app.chat_messages WHERE id = {_q(reserved)}")
    if run is None or _posted(ctx, owner, since, title) != 1 or not body or title not in body[0]:
        return FAIL, f'the owner holds {_posted(ctx, owner, since, title)} messages for the occurrence (wanted 1 naming the task); body: {body[:1]}'
    # A second job for the same occurrence must add nothing.
    before = {r['id'] for r in job_runs(client, 'chat.scheduled-read')}
    _read_job(ctx, 'chat.scheduled-read', reminder)
    _finished(client, 'chat.scheduled-read', before, 150)
    theirs = _reports(ctx, reserved, other) if ctx.get('negative') != 'read-unguarded' else _reports(ctx, reserved)
    if _posted(ctx, owner, since, title) != 1 or theirs != 0:
        return FAIL, f'after a second job the owner holds {_posted(ctx, owner, since, title)} messages and the other account sees {theirs}; wanted 1 and 0'
    # The model out of reach: the provider points at a closed port, as a stopped fixture does.
    ctx['sql']("UPDATE app.ai_provider_configs SET base_url = 'http://127.0.0.1:1/' WHERE display_name = 'Proof model' RETURNING 1")
    try:
        down = _plant_read(client, ctx, owner, 'Proof model down ' + secrets.token_hex(3))
        before = {r['id'] for r in job_runs(client, 'chat.scheduled-read')}
        _read_job(ctx, 'chat.scheduled-read', down[0])
        run = _finished(client, 'chat.scheduled-read', before, 150)
        text = ctx['sql'](f"SELECT body FROM app.chat_messages WHERE id = {_q(down[1])}")
    finally:
        ctx['sql'](f"UPDATE app.ai_provider_configs SET base_url = {_q('http://127.0.0.1:%d/' % fx['modelPort'])} WHERE display_name = 'Proof model' RETURNING 1")
    if run is None or not text or READ_FAILED_TEXT not in text[0]:
        return FAIL, f'with the model out of reach the occurrence ended with {text[:1] or "no message"}; wanted the failed-report message'
    return judge_run(run, True)


def job_chat_scheduled_read_bookkeeping(client, ctx):
    """A read left running with its lease run out. The watchdog wake must hand it to one recovery run, which must
    finish it with exactly one report. Waking the watchdog again must add nothing."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    _plant_model_route(ctx, fx)
    owner = _owner_id(ctx)
    title = 'Proof stuck read ' + secrets.token_hex(3)
    since = ctx['sql']("SELECT clock_timestamp()")[0]
    planted = _plant_read(client, ctx, owner, title)
    if not planted:
        return FAIL, 'planting the task returned an error'
    reminder, reserved, _task = planted
    token = core_uuid()
    key = str(uuid.uuid5(uuid.UUID(reserved), f'watchdog:{token}:1'))
    lease = "now() + interval '1 hour'" if ctx.get('negative') == 'live-read-lease' else "now() - interval '5 seconds'"
    ctx['sql'](f"UPDATE app.chat_scheduled_reads SET attempt_message_id = {_q(reserved)}, attempt_count = 1, attempt_state = 'running',"
               f" attempt_token = {_q(token)}, attempt_version = 1, attempt_lease_until = {lease},"
               f" watchdog_token = {_q(token)}, watchdog_generation = 1, watchdog_job_id = {_q(key)} WHERE reminder_id = {_q(reminder)} RETURNING 1")
    ran = None
    for _ in range(2):
        before = {r['id'] for r in job_runs(client, 'chat.scheduled-read-bookkeeping')}
        _read_job(ctx, 'chat.scheduled-read-bookkeeping', reminder, reserved, token, 1)
        ran = _finished(client, 'chat.scheduled-read-bookkeeping', before, 150)
        if ran is None:
            return FAIL, 'a watchdog wake never ended'
        time.sleep(4)
    count = _posted(ctx, owner, since, title)
    body = ctx['sql'](f"SELECT body FROM app.chat_messages WHERE id = {_q(reserved)}")
    state = ctx['sql'](f"SELECT attempt_state || ',' || attempt_count FROM app.chat_scheduled_reads WHERE reminder_id = {_q(reminder)}")
    return judge_run(ran, count == 1 and state == ['terminal,2'] and bool(body) and title in body[0],
                     f'the occurrence holds {count} messages (body {body[:1]}) and ends as {state}; wanted 1 naming the task and terminal,2')


def _clear_embedding_endpoint(client):
    """Turns embeddings off through the settings route (an empty save), so a row that needs no model starts from none.
    Earlier rows save the model fixture and the setting survives them."""
    s, out = client.call('PUT', '/api/m/memory/embedding', {})
    return None if s == 200 else f'turning embeddings off returned HTTP {s}: {json.dumps(out)[:160]}'


def _last_sync(client):
    s, out = client.call('GET', '/api/m/notes/notes-last-sync')
    return (out.get('lastSync') or {}) if s == 200 and isinstance(out, dict) else {'httpStatus': s}


def job_notes_sync(client, ctx):
    """A linked notes folder holding one new file, in two stages.
    First with no embedding model set up: the box has no internet, so the on-device search model cannot download. The
    sync must then fail where the person can see it (a last-sync error, no chunk written), never index the note silently.
    The old app behaved the same, because it embedded every chunk and had no path that stored a chunk without a vector.
    Then with the model fixture saved through the settings route: the sync must index the note, the last-sync status must
    report it, the owner's guarded read must find its text, and a second account's guarded read must find nothing."""
    fx, why = _fx(ctx)
    if not fx:
        return INCOMPLETE, why
    kind = 'notes:notes.sync'
    s, listing = client.call('GET', '/api/m/notes/notes-source/directories')
    if s != 200 or not listing.get('directories'):
        return FAIL, f'no notes root offered: HTTP {s}'
    import os
    path = os.path.join(listing['directories'][0]['path'], 'job-notes')
    os.makedirs(path, exist_ok=True)
    marker = 'syncproof-' + secrets.token_hex(4)
    with open(os.path.join(path, f'{marker}.md'), 'w') as f:
        f.write(f'# Garden {marker}\n\nThe shed door needs paint before spring.\n')
    owner, other = _owner_id(ctx), core_uuid()
    chunks = (f"SELECT count(*) FROM app.memory_chunks WHERE source_kind = 'notes' AND embed_model_name = 'proof-embedding'"
              f" AND text LIKE {_q('%' + marker + '%')}")
    # Stage one: nothing is set up, so the tick's sync has no model to use.
    err = _clear_embedding_endpoint(client)
    if err:
        return FAIL, err
    s, out = client.call('PUT', '/api/m/notes/notes-source', {'path': path})
    if s != 200:
        return FAIL, f'linking the notes folder returned HTTP {s}: {json.dumps(out)[:120]}'
    advance_schedule(ctx, 'notes:notes.sync-tick')
    end, early = time.monotonic() + 150, {}
    while time.monotonic() < end:
        early = _last_sync(client)
        if early.get('lastError'):
            break
        time.sleep(3)
    runs = [r for r in job_runs(client, kind)]
    raw = ctx['sql']("SELECT key || ' = ' || value_json::text FROM app.preferences WHERE key = 'notes-last-sync'")
    print(f'    notes.sync saved status rows: {raw}')
    print(f'    notes.sync before any model: last sync {json.dumps(early)[:240]}; runs {[(r["state"], r.get("attempts"), r.get("failureCode")) for r in runs][:4]}')
    if not early.get('lastError') or early.get('ingested'):
        return FAIL, f'with no model the last-sync status should report an error and nothing ingested, it reads {early}'
    if ctx['sql'](chunks) not in (['0'], []):
        return FAIL, 'a note chunk was stored before any model was set up'
    # Stage two: the model fixture answers, and the next sync indexes the note.
    err = _set_embedding_endpoint(client, fx)
    if err:
        return FAIL, err
    _stop_model_if_asked(ctx)
    advance_schedule(ctx, 'notes:notes.sync-tick')
    # The sync from stage one may still be retrying, and the tick may join it, so wait for the result and not for a new run.
    end = time.monotonic() + 150
    while time.monotonic() < end and ctx['sql'](chunks) in (['0'], []):
        time.sleep(3)
    # The worker saves the status after its last database step, so wait for the failure line to clear.
    end = time.monotonic() + 60
    while time.monotonic() < end and not (_last_sync(client).get('ingested') and not _last_sync(client).get('lastError')):
        time.sleep(2)
    done = [r for r in job_runs(client, kind) if r['state'] == 'completed']
    run = done[0] if done else None
    got = ctx['sql'](chunks, 'jarvis_app_runtime', owner)
    # The control reads the second account's view without the row guard, so the owner's note shows through.
    theirs = ctx['sql'](chunks) if ctx.get('negative') == 'notes-unguarded' else ctx['sql'](chunks, 'jarvis_app_runtime', other)
    last = _last_sync(client)
    if run is None:
        return FAIL, f'no sync run ended; the owner reads {got}, last sync {last}'
    ok = got not in ([], ['0']) and theirs in ([], ['0']) and bool(last.get('ingested')) and not last.get('errors') and not last.get('lastError')
    return judge_run(run, ok, f'the owner reads {got} chunks holding the note, a second account reads {theirs}, last sync {last}; wanted the note indexed for the owner only')


core.JOB_ROWS.update({
    'job:host:chat.summarize-conversation': job_chat_summarize,
    'job:host:chat.embed-turn': job_chat_embed_turn,
    'job:host:chat.extract-facts': job_chat_extract_facts,
    'job:host:integrations.classifier-prepare': job_integrations_classifier_prepare,
    'job:host:chat.heartbeat-beat': job_chat_heartbeat_beat,
    'job:host:chat.heartbeat-sweep': job_chat_heartbeat_sweep,
    'job:host:chat.scheduled-read': job_chat_scheduled_read,
    'job:host:chat.scheduled-read-bookkeeping': job_chat_scheduled_read_bookkeeping,
    'job:notes:notes.sync': job_notes_sync,
    'job:meetings:meetings.recording-import': job_recording_import,
    'job:news:news-refresh': job_news_refresh,
    'job:news:news-revalidate': job_news_revalidate,
    'job:meetings:meetings.capture-maintenance': job_capture_maintenance,
})
