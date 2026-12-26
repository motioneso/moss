"""Deterministic model answers for the F3 job proofs, selected by real prompts."""
import json


def answer(prompt):
    if prompt.startswith('Sort each tool of a connected service'):
        tools = json.loads(prompt.rsplit('UNTRUSTED DATA:\n', 1)[1])
        return json.dumps({'tools': [{'id': t['id'], 'group': 'changes_things', 'name': 'Turn a light on'} for t in tools]})
    if prompt.startswith('Estimate the nutrition in one meal'):
        return json.dumps({'outcome': 'estimated', 'items': [
            {'label': 'oatmeal', 'portionNote': 'one bowl', 'caloriesKcal': 310, 'proteinG': 8,
             'carbohydratesG': 55, 'fatG': 5, 'fiberG': 8, 'sugarG': 2, 'sodiumMg': 140}],
            'missingDetails': None, 'clarificationQuestion': None})
    if prompt.startswith('Write one home-cooked recipe'):
        quick = 'Must be ready in ' in prompt
        return json.dumps({'title': 'Fixture quick soup' if quick else 'Fixture lentil soup',
                           'cookMinutes': 20, 'baseServings': 1, 'steps': ['Simmer lentils in water.'],
                           'ingredients': [{'originalText': '1 cup lentils', 'name': 'lentils',
                                            'quantity': 1, 'unit': 'cup', 'section': 'pantry', 'checkLabel': False}]})
    if prompt.startswith("Check one recipe against each eater's food rules"):
        count = sum(line.startswith('Eater ') for line in prompt.splitlines())
        return json.dumps({'eaters': [{'eater': i + 1, 'verdict': 'pass', 'reason': None} for i in range(count)]})
    if prompt.startswith('You are a commitment extraction assistant.'):
        return json.dumps({'candidates': [{'kind': 'promise', 'title': 'Send the garden plan', 'dueLocalDate': None,
                                           'counterpartyLabel': None, 'evidenceExcerpt': 'I promise to send the garden plan tomorrow.',
                                           'confidence': 'high'}]})
    if prompt.startswith("You are the user's chief of staff."):
        return json.dumps({'owed': True, 'title': 'Send the garden plan for Sender', 'counterpartyLabel': 'Sender',
                           'counterpartyAddress': 'sender@example.test', 'dueLocalDate': None, 'confidence': 'high',
                           'why': ['Sender is waiting for the garden plan.'], 'actions': [{'kind': 'task', 'title': 'Send the garden plan', 'dueLocalDate': None}]})
    return None
