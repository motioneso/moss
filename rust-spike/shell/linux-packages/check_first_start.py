"""Assertions against a real packaged server after owner signup; no response stubs."""
import json
from pathlib import Path
import time
import urllib.error
import urllib.parse


def check(gate, origin, client):
    root = Path(__file__).resolve().parents[3]
    required = {m['id'] for p in (root / 'modules').glob('*/moss.module.json')
                if (m := json.loads(p.read_text())).get('lifecycle', {}).get('required')}
    deadline = time.monotonic() + 180
    while True:
        try:
            catalog = gate.request(origin, client, '/api/modules/catalog-view')
            break
        except urllib.error.HTTPError as error:
            if error.code != 503 or time.monotonic() >= deadline:
                raise AssertionError(f'Fresh Tasks catalog returned HTTP {error.code}') from None
            time.sleep(1)
    modules = catalog['modules']
    installed = {m['id'] for m in modules if m['installedVersion'] and m['enabled']}
    assert required <= installed, f'Required bundled modules missing: {sorted(required - installed)}'
    assert len(modules) == len({(m['id'], m['source']) for m in modules}), 'Duplicate modules'
    assert not ({'finance', 'meals'} & installed), 'Optional modules activated without consent'
    for module, path in [('tasks', '/tasks'), ('calendar', '/today'),
                         ('people', '/settings/memory/people')]:
        query = urllib.parse.urlencode({'path': path})
        screen = gate.request(origin, client, f'/api/modules/{module}/screen?{query}')
        assert screen['src'] and screen['title'], f'{module} screen is unavailable'
        with client.open(origin + screen['src'], timeout=60) as response:
            assert response.status == 200 and response.read(), f'{module} frame asset is unavailable'
    def module_data(path):
        # Browser proof loads real module data concurrently. Respect the server's four
        # dispatch slots instead of making the verification request a fifth caller.
        available = time.monotonic() + 60
        while True:
            try:
                return gate.request(origin, client, path)
            except urllib.error.HTTPError as error:
                if error.code != 429 or time.monotonic() >= available:
                    raise
                time.sleep(1)

    assert isinstance(module_data('/api/m/people/people')['people'], list)
    module_data('/api/shell')
    print('PASS: fresh native owner has every required module; Tasks catalog, Today and People respond', flush=True)
    return sorted((m['id'], m['installedVersion']) for m in modules)
