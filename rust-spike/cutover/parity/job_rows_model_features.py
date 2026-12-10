"""F3 Meals, Meetings and email judgement effects; disposable guest only."""
import json
from datetime import datetime
from zoneinfo import ZoneInfo

import parity_core as core
from job_rows_model import call, setup, uid, started, enqueue, effect
from job_rows import _owner_id
from job_rows_fixtures import _q, _finished


def meal_tool(client, name, params):
    out = call(client, 'POST', '/api/m/meals/meals/screen/tool', {'tool': name, 'parameters': params})
    data = out.get('data', out)
    assert not data.get('error'), f'{name}: {data}'
    return data


def new_plan(client):
    kitchen = meal_tool(client, 'meals.kitchen.get', {})
    member = next(m for m in kitchen['members'] if m['isSelf'])
    meal_tool(client, 'meals.household.save', {'memberId': member['memberId'], 'mealPattern': ['dinner'],
                                            'restrictions': [], 'preferences': []})
    return meal_tool(client, 'meals.plan.create', {
        'startDate': datetime.now(ZoneInfo('America/Los_Angeles')).strftime('%Y-%m-%d'),
        'days': 1, 'idempotencyKey': uid(), 'pantryMode': 'ignore', 'mealTypes': ['dinner'], 'allowRepeats': True})


def job_meals_log(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    kind = 'meals:meals-log-estimate'
    before = started(client, kind)
    entry = meal_tool(client, 'meals.log.add', {'description': 'one bowl of oatmeal', 'idempotencyKey': uid()})['entry']['entryId']
    run = _finished(client, kind, before, 120)
    where = f'entry_id={_q(entry)}'
    query = (f"SELECT count(*) FROM app.meals_log_entries e JOIN app.meals_log_estimate_items i USING(entry_id) "
             f"WHERE e.entry_id={_q(entry)} AND e.estimate_state='estimated' AND i.label='oatmeal' AND i.calories_kcal=310")
    return effect(ctx, run, query, ['1'], f'DELETE FROM app.meals_log_estimate_items WHERE {where}', 'estimated oatmeal item with calories')


def job_meals_plan(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    kind = 'meals:meals-plan-day'
    before = started(client, kind)
    plan = new_plan(client)
    pid = plan['planId']
    run = _finished(client, kind, before, 180)
    query = ("SELECT count(*) FROM app.meals_planned_meals m JOIN app.meals_plan_days d USING(day_id) "
             "JOIN app.meals_recipes r USING(recipe_id) "
             f"WHERE d.plan_id={_q(pid)} AND d.status='ready' AND m.status='ready' AND r.title='Fixture lentil soup'")
    remove = f"UPDATE app.meals_planned_meals SET recipe_id=NULL WHERE day_id IN (SELECT day_id FROM app.meals_plan_days WHERE plan_id={_q(pid)})"
    return effect(ctx, run, query, ['1'], remove, 'ready plan day with saved fixture recipe')


def job_meals_swap(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    before = started(client, 'meals:meals-plan-day')
    plan = new_plan(client)
    seed = _finished(client, 'meals:meals-plan-day', before, 180)
    assert seed and seed['state'] == 'completed', 'the seed plan never finished'
    mid = plan['days'][0]['meals'][0]['mealId']
    # Quick replaces the recipe; use a new title in the fixture for this prompt.
    kind = 'meals:meals-meal-job'
    before = started(client, kind)
    meal_tool(client, 'meals.meal.swap', {'mealId': mid, 'action': 'quick', 'maxMinutes': 30})
    run = _finished(client, kind, before, 180)
    query = ("SELECT count(*) FROM app.meals_planned_meals m JOIN app.meals_recipes r USING(recipe_id) "
             f"WHERE m.meal_id={_q(mid)} AND m.status='ready' AND r.title='Fixture quick soup' AND r.cook_minutes<=30")
    return effect(ctx, run, query, ['1'], f'UPDATE app.meals_planned_meals SET recipe_id=NULL WHERE meal_id={_q(mid)}', 'quick swap replacement recipe')


def job_meetings_stop(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    kind = 'meetings:meetings.stop-summary'
    before = started(client, kind)
    made = call(client, 'POST', '/api/m/meetings/manual-transcripts', {
        'requestKey': uid(), 'title': 'F3 automatic summary', 'transcript': 'We agreed to plant the garden next spring.'})
    mid = made['meetingId']
    run = _finished(client, kind, before, 180)
    query = f"SELECT count(*) FROM app.meeting_output_artifacts WHERE meeting_id={_q(mid)} AND artifact_json LIKE '%Fixture overview.%'"
    return effect(ctx, run, query, ['1'], f'DELETE FROM app.meeting_output_artifacts WHERE meeting_id={_q(mid)}', 'automatic summary artifact with fixture overview')


def job_meetings_memory(client, ctx):
    if not setup(client, ctx, True):
        return core.INCOMPLETE, 'needs the local model fixture'
    from job_rows_standins import _make_meeting, _read_recording
    kind = 'meetings:meetings.recording-memory'
    mid = _make_meeting(client, 'F3_IDEAS')
    before = started(client, kind)
    status, out = _read_recording(client, mid)
    assert status in (200, 201, 202), f'generating the recording reading: HTTP {status}: {str(out)[:150]}'
    run = _finished(client, kind, before, 180)
    query = ("SELECT count(*) FROM app.memory_recording_receipts r JOIN app.memory_facts f ON f.id=r.fact_id "
             f"WHERE r.source_id={_q(mid)} AND r.state='applied' AND f.status='active' AND f.object_text LIKE '%F3 garden idea%'")
    remove = f"DELETE FROM app.memory_recording_receipts WHERE source_id={_q(mid)}"
    return effect(ctx, run, query, ['1'], remove, 'applied recording memory fact and receipt')


def job_email_judgement(client, ctx):
    if not setup(client, ctx):
        return core.INCOMPLETE, 'needs the local model fixture'
    # A cached external thread; no mail transport or credential is used by this
    # handler. Google cache metadata supplies the actual thread identity.
    owner, account, message, thread = _owner_id(ctx), uid(), uid(), uid()
    ctx['sql']('INSERT INTO app.connector_accounts(id,owner_user_id,provider_id,encrypted_secret) '
               f"VALUES({_q(account)},{_q(owner)},'google-email','{{}}') RETURNING id")
    meta = json.dumps({'threadId': thread, 'from': 'sender@example.test', 'to': ['parity@example.test']})
    # Prior participation is required, and own-address inference needs the
    # owner's address to dominate the recipients rather than both addresses tie.
    for sender, recipient, age in [('sender@example.test', 'parity@example.test', 2),
                                   ('parity@example.test', 'sender@example.test', 1)]:
        ctx['sql']('INSERT INTO app.email_messages(id,connector_account_id,owner_user_id,sender,recipients,subject,body_excerpt,received_at,external_id,external_metadata) '
                   f"VALUES({_q(uid())},{_q(account)},{_q(owner)},{_q(sender)},ARRAY[{_q(recipient)}],"
                   f"'Garden plan','I will send the garden plan.',now()-interval '{age} hour',{_q(uid())},{_q(meta)}::jsonb) RETURNING id")
    ctx['sql']('INSERT INTO app.email_messages(id,connector_account_id,owner_user_id,sender,recipients,subject,body_excerpt,received_at,external_id,external_metadata) '
               f"VALUES({_q(message)},{_q(account)},{_q(owner)},'sender@example.test',ARRAY['parity@example.test'],"
               f"'Please send the garden plan','Please send the garden plan tomorrow.',now(),{_q(uid())},{_q(meta)}::jsonb) RETURNING id")
    kind = 'commitments:commitments-email-judgement'
    before = started(client, kind)
    enqueue(ctx, 'commitments', 'commitments-email-judgement', {'message-id': message})
    run = _finished(client, kind, before, 120)
    query = (f"SELECT count(*) FROM app.commitment_candidates c JOIN app.commitment_email_thread_judgements j "
             f"ON j.owner_user_id=c.owner_user_id AND j.thread_ref=c.thread_ref WHERE c.owner_user_id={_q(owner)} "
             f"AND c.title='Send the garden plan for Sender' AND j.outcome='item' AND c.thread_ref LIKE {_q('%'+thread+'%')}")
    return effect(ctx, run, query, ['1'], f"DELETE FROM app.commitment_candidates WHERE owner_user_id={_q(owner)} AND thread_ref LIKE {_q('%'+thread+'%')}", 'owed email candidate and item judgement')


ROWS = {
    'job:commitments:commitments-email-judgement': job_email_judgement,
    'job:meals:meals-log-estimate': job_meals_log,
    'job:meals:meals-meal-job': job_meals_swap,
    'job:meals:meals-plan-day': job_meals_plan,
    'job:meetings:meetings.recording-memory': job_meetings_memory,
    'job:meetings:meetings.stop-summary': job_meetings_stop,
}
core.JOB_ROWS.update(ROWS)
