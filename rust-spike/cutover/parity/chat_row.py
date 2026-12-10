"""The chat-tools row for a fresh install (part 6i).

The row passes only when all of these hold after one real chat turn through the packaged server and its
runner. The model fixture received the model the owner saved and offered the tool. The task the tool
created is readable through the product's own task route. The thread holds an answer. Nothing here
reads the words of the answer.
"""
import json
import time
import urllib.request
from pathlib import Path

TOOL = 'tasks_create'


def plant_provider(sql, owner, token):
    """Saves the owner's agent choice the way the settings screen will: a signed-in agent provider with one model.
    Returns the model id the fixture must see."""
    model = 'chat-model-' + token
    q = lambda v: "'" + v.replace("'", "''") + "'"
    sql("DELETE FROM app.ai_provider_configs WHERE display_name = 'Parity agent' RETURNING 1")
    sql("INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,auth_method,acp_agent_id,"
        "encrypted_credential,purpose) VALUES(gen_random_uuid(),%s::uuid,'openai-compatible','Parity agent','cli','opencode',"
        "'{}'::jsonb,'assistant') RETURNING 1" % q(owner))
    sql("INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities) "
        "SELECT gen_random_uuid(),id,owner_user_id,%s,'Parity model',ARRAY['chat'] FROM app.ai_provider_configs "
        "WHERE display_name = 'Parity agent' RETURNING 1" % q(model))
    return model


def install_agent(runner, owner, agent_source, fixture_url):
    """Puts the stand-in agent where the server looks for an agent program, and its fixture address in the account's sign-in home."""
    programs = Path(runner) / 'programs'
    programs.mkdir(parents=True, exist_ok=True)
    target = programs / 'opencode'
    target.write_bytes(Path(agent_source).read_bytes())
    target.chmod(0o755)
    home = Path(runner) / 'accounts' / owner / 'home'
    home.mkdir(parents=True, exist_ok=True, mode=0o700)
    for d in (home, home.parent):
        d.chmod(0o700)
    (home / 'standin.json').write_text(json.dumps({'url': fixture_url}))
    (home / 'standin.json').chmod(0o600)


def receipts(url, timeout=10):
    with urllib.request.urlopen(url.rstrip('/') + '/receipts', timeout=timeout) as r:
        return json.load(r)


def drive_turn(client, text, deadline=120):
    """Sends one message, approves every card it raises, and waits for the turn to end. Returns the final thread."""
    status, body = client.call('POST', '/api/chat/messages', {'text': text, 'fresh_conversation': True})
    if status != 202:
        return None, f'sending the message returned HTTP {status}: {json.dumps(body)[:160]}'
    end = time.monotonic() + deadline
    thread = body
    while time.monotonic() < end:
        status, thread = client.call('GET', '/api/chat/thread')
        if status != 200:
            return None, f'reading the thread returned HTTP {status}'
        pending = [a for a in thread.get('approvals', []) if a.get('state') == 'pending']
        for a in pending:
            client.call('POST', f"/api/chat/approvals/{a['id']}", {'decision': 'approve'})
        if not pending and not thread.get('running'):
            return thread, ''
        time.sleep(1)
    return None, 'the turn did not finish in time'


def judge(client, model_url, model, marker, thread, why, skip=0):
    """Returns (ok, reason) from the evidence of one finished turn. The first `skip` receipts belong to
    earlier turns and are ignored."""
    if thread is None:
        return False, why
    try:
        seen = receipts(model_url)[skip:]
    except OSError as e:
        return False, f'the model fixture receipts could not be read: {e}'
    hits = [r for r in seen if r.get('path') == '/v1/chat/completions']
    if not any(r.get('model') == model and TOOL in (r.get('tools') or []) for r in hits):
        return False, 'the model fixture never received the saved model with the tool offered; the server did not use the runner'
    if not any(r.get('tool_call') == TOOL for r in hits):
        return False, 'the model fixture never returned the tool call'
    status, tasks = client.call('GET', '/api/m/tasks/tasks')
    if status != 200 or marker not in json.dumps(tasks):
        return False, f'the task the tool should have created is not there (HTTP {status})'
    if not any(m.get('role') == 'assistant' and m.get('text') for m in thread.get('messages', [])):
        return False, 'the thread holds no answer'
    return True, ''


def run(client, sql, owner, runner, agent_source, model_url, token, negative=None, install=install_agent):
    """One full row. `negative` leaves out one piece so the row has to fail. `install` puts the
    stand-in agent where this OS looks for an agent program."""
    model = plant_provider(sql, owner, token)
    if negative != 'no-agent':
        install(runner, owner, agent_source, model_url)
    marker = 'chat-task-' + token
    try:
        skip = len(receipts(model_url))
    except OSError:
        skip = 0
    thread, why = drive_turn(client, 'CALL_TOOL %s %s' % (TOOL, json.dumps({'title': marker})))
    return judge(client, model_url, model, marker, thread, why, skip)
