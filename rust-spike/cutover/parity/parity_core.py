"""Phase 8 parity runner core. Stdlib only, so every guest OS can run it unchanged.

The core knows one thing about the machine under test, an HTTPS origin plus the CA
certificate that signs it. Installing, starting and restoring live in per-OS drivers.
Each row ends pass, fail or incomplete. A row that cannot be proven here is
incomplete with a reason. Nothing is faked and no response is rewritten.
"""
import http.cookiejar
import json
import secrets
import ssl
import time
import uuid
import urllib.error
import urllib.request
from pathlib import Path

PASS, FAIL, INCOMPLETE = 'pass', 'fail', 'incomplete'
EXIT = {PASS: 0, FAIL: 1, INCOMPLETE: 3}
ROOT = Path(__file__).resolve().parents[3]
CLASSIFICATION = ROOT / 'rust-spike/backup/data/phase8-classification.json'
HERE = Path(__file__).resolve().parent
DISPOSITIONS = HERE / 'phase8-job-dispositions.json'
E8_RULINGS = HERE / 'phase8-e8-rulings.json'

# Chat and job kinds need an outside service or a model this package does not ship.
FIXTURE_REASON = {
    'planned-model-fixture': 'needs the model fixture (built in part 6h); no job row written for this kind yet',
    'planned-test-peer': 'needs the debug-package push peer harness (Ben ruling 2026-12-10)',
    'uncovered': 'needs an outside service and no fixture exists',
}


class Row:
    def __init__(self, rid, section, title):
        self.id, self.section, self.title = rid, section, title
        self.status, self.reason = INCOMPLETE, 'not run'

    def set(self, status, reason=''):
        self.status, self.reason = status, reason
        return self

    def as_json(self):
        return {'id': self.id, 'section': self.section, 'title': self.title,
                'status': self.status, 'reason': self.reason}


def manifests(root=ROOT):
    return {m['id']: m for p in sorted((root / 'modules').glob('*/moss.module.json'))
            for m in [json.loads(p.read_text())]}


def load_dispositions(path=DISPOSITIONS):
    return json.loads(Path(path).read_text())['rows'] if Path(path).is_file() else {}


def dropped_by_ruling(dispositions=None, rulings=None):
    """Job row keys Ben ruled dropped under E8. A drop with no ruling stays on the checklist."""
    rows = load_dispositions() if dispositions is None else dispositions
    given = (json.loads(E8_RULINGS.read_text()) if E8_RULINGS.is_file() else {'rulings': {}}) if rulings is None else rulings
    drops = {k for k, v in given.get('rulings', {}).items() if v.get('decision') == 'drop'}
    return {key for key, r in rows.items() if r.get('e8') in drops}


def packaged_job_kinds(root=ROOT):
    """Job kinds the shipped manifests declare, in checklist row-id form."""
    return sorted(f'{mid}:{key}' for mid, m in manifests(root).items() for key in m.get('jobs', {}))


def old_host_names(kinds, disp=None):
    """Host kinds the server reports under a Rust queue name, put back under the old queue name the checklist uses."""
    disp = load_dispositions() if disp is None else disp
    renamed = {'host:' + v['rustQueue']: 'host:' + k for k, v in disp.items() if v.get('rustQueue')}
    return [renamed.get(k, k) for k in kinds]


def build_checklist(root=ROOT, classification=None, server_kinds=None, dispositions=None, rulings=None):
    """Rows come from the manifests and the shared classification, never a hand list.

    Host kinds Ben ruled dropped under E8 leave the list. Nothing else does.
    """
    cl = classification or json.loads(CLASSIFICATION.read_text())
    disp = load_dispositions() if dispositions is None else dispositions
    dropped = dropped_by_ruling(disp, rulings)
    mods = manifests(root)
    ported = set(cl['modules']['ported'])
    rows = [Row('signin', 'access', 'Owner signs up, signs out and signs back in; a wrong password is refused'),
            Row('chat-tools', 'chat', 'Chat calls a tool and the row it wrote is there'),
            Row('today-real', 'today', 'A fresh owner sees real Today data, not the sample'),
            Row('backup-create', 'backup', 'Backup is created on the final package'),
            Row('backup-verify', 'backup', 'The new backup verifies'),
            Row('restore-second-vm', 'backup', 'The backup restores on a second fresh machine'),
            Row('phone-sharing', 'access', 'A second machine reaches the app once sharing is on')]
    for mid in sorted(mods):
        if mid in ported or mods[mid].get('lifecycle', {}).get('required'):
            # Web research writes nothing, so its second row is a read of one stable public page.
            second = f'{mid}: one read of a stable public page (read-only)' if mid == 'web' else f'{mid}: one write'
            rows += [Row(f'module:{mid}:read', 'modules', f'{mid}: one read'),
                     Row(f'module:{mid}:write', 'modules', second)]
    kinds = {}
    for mid, m in mods.items():
        for key in m.get('jobs', {}):
            kinds[f'{mid}:{key}'] = cl['manifestKinds'].get(f'{mid}:{key}', {'fixture': 'unclassified'})
    for key, meta in cl['manifestKinds'].items():
        kinds.setdefault(key, meta)
    for key in sorted(kinds):
        rows.append(Row(f'job:{key}', 'jobs', f'job kind {key}'))
    for name, meta in sorted(cl['queues'].items()):
        if not meta.get('rust') and name not in dropped:
            rows.append(Row(f'job:host:{name}', 'jobs', f'host job kind {name}'))
    for r in rows:
        if r.id.startswith('job:'):
            key = r.id[4:]
            meta = kinds.get(key) or cl['queues'].get(key.removeprefix('host:'), {})
            r.fixture = meta.get('fixture', 'unclassified')
            r.disposition = disp.get(key.removeprefix('host:') if key.startswith('host:') else key, {})
    ids = [r.id for r in rows]
    assert len(ids) == len(set(ids)), 'duplicate checklist rows'
    if server_kinds is not None:
        # A host kind the Rust server names differently from the old queue reports its Rust name.
        server_kinds = old_host_names(server_kinds, disp)
        missing = sorted(set(server_kinds) - {r.id[4:] for r in rows if r.id.startswith('job:')})
        assert not missing, f'server reports job kinds with no row: {missing}'
    return rows


def verdict(rows):
    statuses = {r.status for r in rows}
    return FAIL if FAIL in statuses else INCOMPLETE if INCOMPLETE in statuses else PASS


def uncovered_rows(rows):
    return [r for r in rows if getattr(r, 'disposition', {}).get('fixture') == 'uncovered']


class Client:
    """HTTPS client that trusts one CA file. Same-origin header like the browser sends."""

    def __init__(self, origin, ca_file):
        self.origin = origin
        ctx = ssl.create_default_context(cafile=str(ca_file))
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPSHandler(context=ctx),
                                                  urllib.request.HTTPCookieProcessor(self.jar))

    def call(self, method, path, body=None, timeout=60):
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(self.origin + path, data=data, method=method,
                                     headers={'Origin': self.origin, 'Content-Type': 'application/json'})
        try:
            with self.opener.open(req, timeout=timeout) as r:
                raw = r.read()
                return r.status, (json.loads(raw) if raw[:1] in (b'{', b'[') else raw.decode(errors='replace'))
        except urllib.error.HTTPError as e:
            raw = e.read()
            try:
                return e.code, json.loads(raw)
            except ValueError:
                return e.code, raw.decode(errors='replace')

    def call_raw(self, method, path, data, timeout=60):
        """Sends raw bytes as the body (an upload part). Returns (status, parsed body)."""
        req = urllib.request.Request(self.origin + path, data=data, method=method,
                                     headers={'Origin': self.origin, 'Content-Type': 'application/octet-stream'})
        try:
            with self.opener.open(req, timeout=timeout) as r:
                raw = r.read()
                return r.status, (json.loads(raw) if raw[:1] in (b'{', b'[') else raw.decode(errors='replace'))
        except urllib.error.HTTPError as e:
            raw = e.read()
            try:
                return e.code, json.loads(raw)
            except ValueError:
                return e.code, raw.decode(errors='replace')

    def wait(self, path, ok=(200,), deadline=240):
        end = time.monotonic() + deadline
        while True:
            status, body = self.call('GET', path)
            if status in ok:
                return body
            if time.monotonic() > end:
                raise AssertionError(f'{path} stayed at HTTP {status} for {deadline}s')
            time.sleep(2)


# One real read and one real write per module. Bodies were found by calling the packaged server.
WRITES = {
    'tasks': ('POST', '/tasks', {'title': 'parity task'}),
    'goals': ('POST', '/goals', {'title': 'parity goal', 'desiredOutcome': 'done'}),
    'memory': ('POST', '/memories', {'text': 'parity memory'}),
    'briefings': ('POST', '/definitions', {'title': 'parity briefing'}),
    'weather': ('PUT', '/unit', {'unit': 'metric'}),
    'people': ('POST', '/people', {'displayName': 'Parity Person'}),
    'scratchpad': ('PUT', '/note', {'body': 'parity', 'revision': 0}),
    'calendar': ('PATCH', '/display-settings', {'view': 'week', 'cursor': '2026-12-04', 'workWeek': True}),
    'email': ('PUT', '/draft-policy', {'tier': 'ask_each_time'}),
    'backtrack': ('PUT', '/preferences', {'paused': True}),
    'commitments': ('POST', '/extract', {'sourceKind': 'notes'}),
}
READS = {
    'backtrack': '/status', 'briefings': '/definitions', 'calendar': '/events',
    'commitments': '/candidates', 'connectors': '/providers', 'email': '/messages',
    'finance': '/finance/accounts', 'goals': '/goals', 'meetings': '/records',
    'memory': '/dashboard', 'news': '/overview', 'notes': '/notes-source', 'people': '/people',
    'scratchpad': '/note', 'sports': '/follows', 'tasks': '/tasks', 'weather': '/forecast',
    'web': '/status', 'wellness': '/wellness/checkins',
}


# The six optional modules ship in the cache, not installed. Each write carries a unique marker,
# and the write only passes when a later read finds that marker. Bodies come from the running package.
def _uuid():
    return str(uuid.uuid4())


OPTIONAL = ('finance', 'meals', 'meetings', 'news', 'sports', 'wellness')
PROBES = {
    'finance': {'write': ('POST', '/finance/manual/accounts',
                          lambda m: {'operationId': _uuid(), 'name': m, 'accountType': 'checking', 'openingBalanceCents': 0, 'isoCurrency': 'USD', 'openingDate': '2026-01-01'}),
                'back': ('GET', '/finance/accounts', None), 'read': ('GET', '/finance/accounts', None)},
    'meals': {'write': ('POST', '/meals/screen/tool',
                        lambda m: {'tool': 'meals.household.save', 'parameters': {'name': m}}),
              'back': ('POST', '/meals/screen/tool', lambda m: {'tool': 'meals.kitchen.get', 'parameters': {}}),
              'read': ('POST', '/meals/screen/tool', lambda m: {'tool': 'meals.kitchen.get', 'parameters': {}})},
    'meetings': {'write': ('POST', '/records', lambda m: {'requestKey': _uuid(), 'title': m}),
                 'back': ('GET', '/records', None), 'read': ('GET', '/records', None)},
    'news': {'write': ('POST', '/prefs', lambda m: {'kind': 'topic', 'key': 'science'}),
             'back': ('GET', '/prefs', None), 'read': ('GET', '/prefs', None)},
    'sports': {'write': ('POST', '/follows', lambda m: {'competitionKey': 'nfl'}),
               'back': ('GET', '/follows', None), 'read': ('GET', '/follows', None)},
    'wellness': {'write': ('POST', '/wellness/checkins', lambda m: {'feelingCore': 'happy', 'note': m}),
                 'back': ('GET', '/wellness/checkins', None), 'read': ('GET', '/wellness/checkins', None)},
}
# Sports follows and news topics hold a fixed key, not free text, so the read-back looks for that key. A repeat write returns the existing row, so these two only prove the write on a fresh instance.
BACK_NEEDLE = {'sports': 'nfl', 'news': 'science'}


def _spec_call(client, base, spec, marker):
    method, path, body = spec
    return client.call(method, base + path, body(marker) if callable(body) else body)


def run_probe(client, rows, mid):
    """Write with a unique marker, read it back. Returns after setting the module's read and write rows."""
    probe = PROBES[mid]
    base = f'/api/m/{mid}'
    by = {r.id: r for r in rows}
    marker = 'parity-' + secrets.token_hex(4)
    read, write = by.get(f'module:{mid}:read'), by.get(f'module:{mid}:write')
    if read is not None:
        s, _ = _spec_call(client, base, probe['read'], marker)
        read.set(PASS if s == 200 else FAIL, '' if s == 200 else f'HTTP {s}')
    if write is not None:
        s, out = _spec_call(client, base, probe['write'], marker)
        if s not in (200, 201, 202):
            return write.set(FAIL, f'HTTP {s}: {json.dumps(out)[:120]}')
        s, back = _spec_call(client, base, probe['back'], marker)
        needle = BACK_NEEDLE.get(mid, marker)
        if s != 200:
            return write.set(FAIL, f'read-back returned HTTP {s}')
        if needle not in json.dumps(back):
            return write.set(FAIL, 'the write was accepted but the read did not show it')
        write.set(PASS)


def install_optional(client, mods):
    """Optional modules install through the review and execute routes the install screen uses.

    The catalog names each module's source. The review saves an operation, execute runs it, and the
    operation is polled until it ends. Returns {module: reason} for each one that did not install.
    """
    st, cat = client.call('GET', '/api/modules/catalog-view')
    if st != 200 or not isinstance(cat, dict) or 'modules' not in cat:
        return {m: f'catalog returned HTTP {st}' for m in mods}
    have = {m['id'] for m in cat['modules'] if m['installedVersion'] and m['enabled']}
    offered = {m['id']: m for m in cat['modules']}
    errors = {}
    for mid in sorted(set(mods) - have):
        offer = offered.get(mid)
        if offer is None:
            errors[mid] = 'the catalog does not offer it'
            continue
        err = install_one(client, offer['source'], mid)
        if err:
            errors[mid] = err
    return errors


def install_one(client, source, mid, deadline=600):
    """One install the way the screen does it. Returns None on success, else the plain reason."""
    s, review = client.call('POST', '/api/modules/review', {'source': source, 'module': mid}, timeout=120)
    if s != 200 or not isinstance(review, dict):
        return f'review HTTP {s}: {_reason(review)}'
    op = review.get('id')
    if not op:
        return f'review gave no operation: {json.dumps(review)[:120]}'
    s, out = client.call('POST', f'/api/modules/operations/{op}/execute', {'approve': True}, timeout=deadline)
    if s not in (200, 202):
        return f'execute HTTP {s}: {_reason(out)}'
    state = out
    end = time.monotonic() + deadline
    while True:
        result = state.get('result') if isinstance(state, dict) else None
        if result:
            return None if result.get('ok') else f"install failed: {result.get('message')}"
        if time.monotonic() > end:
            return 'install did not finish'
        time.sleep(2)
        s, state = client.call('GET', f'/api/modules/operations/{op}')


def _reason(body):
    if isinstance(body, dict):
        return str(body.get('reason') or body.get('error') or body.get('message') or json.dumps(body)[:160])
    return str(body)[:160]


def run_signin(client, row, acct):
    s, _ = client.call('POST', '/api/auth/sign-up/email', acct)
    if s != 200:
        return row.set(FAIL, f'sign-up returned HTTP {s}')
    client.call('POST', '/api/auth/sign-out', {})
    after, _ = client.call('GET', '/api/shell')
    if after == 200:
        return row.set(FAIL, 'a signed-out session could still read the app')
    bad, _ = client.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password'] + 'x'})
    if bad not in (400, 401, 403):
        return row.set(FAIL, f'a wrong password got HTTP {bad}, not a refusal')
    good, _ = client.call('POST', '/api/auth/sign-in/email', {'email': acct['email'], 'password': acct['password']})
    return row.set(PASS) if good == 200 else row.set(FAIL, f'sign-in returned HTTP {good}')


def run_module(client, rows, mid):
    if any(r.status == FAIL for r in rows if r.id.startswith(f'module:{mid}:')):
        return
    base = f'/api/m/{mid}'
    by = {r.id: r for r in rows}
    read, write = by.get(f'module:{mid}:read'), by.get(f'module:{mid}:write')
    if mid in PROBES:
        return run_probe(client, rows, mid)
    if read is not None:
        path = READS.get(mid)
        if path is None:
            read.set(INCOMPLETE, 'no plain read route in the manifest')
        else:
            s, _ = client.call('GET', base + path)
            read.set(PASS if s == 200 else FAIL, '' if s == 200 else f'HTTP {s}')
    if write is not None:
        spec = WRITES.get(mid)
        if spec is None:
            write.set(INCOMPLETE, 'no safe write found: needs a linked account, a notes folder or a payment source')
        else:
            s, _ = client.call(spec[0], base + spec[1], spec[2])
            write.set(PASS if s in (200, 201, 202) else FAIL, '' if s in (200, 201, 202) else f'HTTP {s}')


# Part 6n. Three rows need setup only the guest can do: a notes folder inside the account's
# notes root, a mail account on the GreenMail test server, and a public page to read. Each row
# stays incomplete when no setup was given, and fails when the setup was given and the product
# does not honour it.
WEB_PAGE = 'https://example.com/'
WEB_PHRASE = 'Example Domain'
MAIL_PROVIDER = 'imap-proton'


def run_notes_write(client, row, folder):
    """Point the notes source at a test folder, then read the saved choice back."""
    if not folder:
        return row.set(INCOMPLETE, 'no test notes folder was set up')
    # A saved choice equal to the test folder would make the read-back pass without a save, so clear it first.
    s, now = client.call('GET', '/api/m/notes/notes-source')
    if s == 200 and isinstance(now, dict) and now.get('path') == folder:
        s, out = client.call('PUT', '/api/m/notes/notes-source', {'path': None})
        if s != 200:
            return row.set(FAIL, f'clearing the saved notes folder returned HTTP {s}: {_reason(out)}')
    s, out = client.call('PUT', '/api/m/notes/notes-source', {'path': folder})
    if s != 200:
        return row.set(FAIL, f'saving the notes folder returned HTTP {s}: {_reason(out)}')
    s, back = client.call('GET', '/api/m/notes/notes-source')
    got = back.get('path') if isinstance(back, dict) else None
    if s != 200 or got != folder:
        return row.set(FAIL, f'the notes folder was accepted but read back as {got!r} (HTTP {s})')
    row.set(PASS)


def run_mail_write(client, row, mail):
    """Add a mail account by login, then find it in the account list with no password in it."""
    if not mail:
        return row.set(INCOMPLETE, 'no mail test account was set up')
    login = {'providerId': MAIL_PROVIDER, 'username': mail['username'], 'password': mail['password']}
    s, out = client.call('POST', '/api/m/connectors/imap/connect', login)
    if s != 201:
        return row.set(FAIL, f'adding the mail account returned HTTP {s}: {_reason(out)}')
    made = (out.get('account') or {}).get('id') if isinstance(out, dict) else None
    s, back = client.call('GET', '/api/m/connectors/accounts')
    if s != 200 or not isinstance(back, dict):
        return row.set(FAIL, f'listing accounts returned HTTP {s}')
    if mail['password'] in json.dumps(back) or mail['password'] in json.dumps(out):
        return row.set(FAIL, 'the mail password came back in an answer')
    found = [a for a in back.get('accounts', []) if a.get('id') == made]
    if not made or not found:
        return row.set(FAIL, 'the account was accepted but the account list does not show it')
    if found[0].get('providerId') != MAIL_PROVIDER or found[0].get('status') != 'active' or not found[0].get('hasSecret'):
        return row.set(FAIL, 'the listed account is not an active mail account with a saved login')
    row.set(PASS)


def run_web_read(client, row, url=WEB_PAGE, phrase=WEB_PHRASE):
    """A read-only row. The page text must hold a known phrase, because a refused page is still HTTP 200."""
    s, out = client.call('POST', '/api/m/web/read', {'urls': [url]}, timeout=90)
    if s != 200 or not isinstance(out, dict):
        return row.set(FAIL, f'reading the page returned HTTP {s}: {_reason(out)}')
    skipped = [d for d in out.get('trace', {}).get('documents', []) if d.get('status') == 'skipped']
    if skipped:
        return row.set(FAIL, f"the page was not read: {skipped[0].get('reason')}")
    if phrase not in json.dumps(out.get('documents', [])):
        return row.set(FAIL, 'the page came back without its known text')
    row.set(PASS)


def run_setup_writes(client, rows, setup):
    """Runs the three rows. `setup` has optional notes_dir, mail {username, password}, web_url."""
    by = {r.id: r for r in rows}
    steps = (('module:notes:write', lambda r: run_notes_write(client, r, setup.get('notes_dir'))),
             ('module:connectors:write', lambda r: run_mail_write(client, r, setup.get('mail'))),
             ('module:web:write', lambda r: run_web_read(client, r, setup.get('web_url') or WEB_PAGE)))
    for rid, step in steps:
        if rid not in by:
            continue
        try:
            step(by[rid])
        except Exception as e:
            by[rid].set(FAIL, f'check crashed: {e}')


SAMPLE_TODAY_TEXT = ('A LIGHT', 'Plan the garden beds', 'Call with the plumber', 'Grocery run for the week',
                     'Good afternoon, Sam', 'Good morning, Sam', 'Good evening, Sam')


def judge_today(row, obs, marker=None):
    """Turns what the browser saw on the real Today screen into a verdict. Every leg must hold."""
    if not isinstance(obs, dict) or not obs.get('before') or not obs.get('after'):
        return row.set(FAIL, 'the browser run did not return what the screen showed')
    if marker is not None and obs.get('marker') != marker:
        return row.set(FAIL, 'the browser results belong to a different run')
    text = obs['before'].get('text', '') + ' ' + obs['after'].get('text', '')
    seen = [t for t in SAMPLE_TODAY_TEXT if t in text]
    if seen:
        return row.set(FAIL, f'Today still shows sample content: {seen[0]}')
    if (obs['before'].get('headline'), obs['before'].get('lede')) == (obs['after'].get('headline'), obs['after'].get('lede')):
        return row.set(FAIL, 'Today did not change after a task due today was added, so it is not reading real data')
    if obs['after'].get('quietLine'):
        return row.set(FAIL, 'Today still says nothing is pressing after a task due today was added')
    if not obs.get('rail'):
        return row.set(FAIL, 'Wellness is installed but the quick actions did not show on Today')
    if not obs.get('doseSaved'):
        return row.set(FAIL, 'logging a dose from Today saved nothing: the dose did not read back as taken')
    if not obs.get('checkinSaved'):
        return row.set(FAIL, 'saving a check-in from Today saved nothing: the check-in did not read back')
    return row.set(PASS)


def run_today(client, row, browser=None):
    """Drives the real Today screen in a browser on a fresh owner. `browser(marker)` returns what it saw."""
    if browser is None:
        return row.set(INCOMPLETE, 'Today is checked in a browser and none was available on this machine')
    marker = 'parity-' + secrets.token_hex(4)
    try:
        obs = browser(marker)
    except Exception as e:
        return row.set(FAIL, f'the browser run crashed: {e}')
    if obs is None:
        return row.set(INCOMPLETE, 'Today is checked in a browser and this machine has no browser tooling')
    return judge_today(row, obs, marker)


JOB_STATUS = '/api/jobs/status'


def server_job_kinds(client):
    """Job kinds the running server reports through the owner route. Zero kinds or an error is a failure."""
    status, body = client.call('GET', JOB_STATUS + '?limit=1')
    if status != 200 or not isinstance(body, dict) or not body.get('kinds'):
        raise AssertionError(f'job status route returned HTTP {status} with no job kinds: {str(body)[:200]}')
    return sorted(body['kinds'])


def job_runs(client, kind=None):
    path = JOB_STATUS + ('?kind=' + kind if kind else '') + ('&' if kind else '?') + 'limit=1000'
    status, body = client.call('GET', path)
    if status != 200:
        raise AssertionError(f'job status route returned HTTP {status}')
    return body['runs']


def wait_job(client, kind, before, job_id=None, deadline=180):
    """Waits for the one run this row started (found by diffing run ids). Returns its final row."""
    end = time.monotonic() + deadline
    while time.monotonic() < end:
        fresh = [r for r in job_runs(client, kind) if r['id'] not in before and (job_id is None or r['id'] == job_id)]
        done = [r for r in fresh if r['state'] in ('completed', 'failed')]
        if done:
            return done[0]
        time.sleep(2)
    raise AssertionError(f'no finished run of {kind} within {deadline}s')


def judge_run(run, result_ok, why=''):
    """A finished run passes only when the kind's own result is present. Completed alone proves nothing."""
    if run['state'] != 'completed':
        return FAIL, f"run ended {run['state']} ({run.get('failureCode')})"
    if not result_ok:
        return FAIL, f'run completed but its result is missing: {why}'
    return PASS, ''


def job_tasks_deferred_status(client, ctx):
    """Plants a task, asks for a later status through the route, then reads the task back."""
    kind = 'tasks:tasks-deferred-status'
    s, made = client.call('POST', '/api/m/tasks/tasks', {'title': 'job row ' + secrets.token_hex(3)})
    if s not in (200, 201):
        return FAIL, f'planting the task returned HTTP {s}'
    tid = (made.get('task') or made)['id']
    before = {r['id'] for r in job_runs(client, kind)}
    s, queued = client.call('POST', f'/api/m/tasks/tasks/{tid}/deferred-status', {'status': 'done'})
    if s != 202:
        return FAIL, f'trigger returned HTTP {s}'
    run = wait_job(client, kind, before, queued.get('jobId'))
    s, body = client.call('GET', f'/api/m/tasks/tasks/{tid}')
    got = ((body.get('task') or body) if isinstance(body, dict) else {}).get('status')
    return judge_run(run, got == 'done', f'task status is {got!r}, wanted done')


# Row id to check. A new port adds its row here: plant, trigger, wait, judge on the 6d result.
JOB_ROWS = {'job:tasks:tasks-deferred-status': job_tasks_deferred_status}


def run_jobs(rows, client=None, ctx=None):
    """Runs every registered job row against the live server. Others stay incomplete with a reason."""
    for r in rows:
        if not r.id.startswith('job:'):
            continue
        check = JOB_ROWS.get(r.id) if client is not None else None
        d = getattr(r, 'disposition', {})
        if (ctx or {}).get('only') and r.id not in ctx['only'].split(','):
            r.set(INCOMPLETE, 'not selected: this run covers one row')
        elif check:
            try:
                status, reason = check(client, ctx or {})
                r.set(status, reason)
            except Exception as e:
                r.set(FAIL, f'check crashed: {e}')
        elif d.get('disposition') == 'missing':
            r.set(INCOMPLETE, f"no Rust counterpart yet (build part {d.get('buildPart')})")
        elif r.fixture in FIXTURE_REASON:
            r.set(INCOMPLETE, FIXTURE_REASON[r.fixture])
        else:
            r.set(INCOMPLETE, 'no job row written for this kind yet (see the README, "How to add a job row")')


def check_server_kinds(client, rows):
    """Every kind the server reports needs a checklist row. Raises on a route error or a missing row."""
    kinds = server_job_kinds(client)
    kinds = old_host_names(kinds)
    have = {r.id[4:] for r in rows if r.id.startswith('job:')}
    missing = sorted(set(kinds) - have)
    if missing:
        raise AssertionError(f'server reports job kinds with no row: {missing}')
    return kinds


def run_all(origin, ca_file, acct, rows=None, installed=None, setup=None, browser=None):
    rows = rows or build_checklist()
    by = {r.id: r for r in rows}
    c = Client(origin, ca_file)
    try:
        run_signin(c, by['signin'], acct)
    except Exception as e:
        by['signin'].set(FAIL, f'sign-in check crashed: {e}')
    if by['signin'].status != PASS:
        for r in rows:
            if r.status == INCOMPLETE and r.id.startswith(('module:', 'today-real')):
                r.set(INCOMPLETE, 'not run because sign-in failed')
        run_jobs(rows)
        return rows
    c.wait('/api/modules/catalog-view', deadline=300)
    wanted = {r.id.split(':')[1] for r in rows if r.id.startswith('module:')}
    errors = install_optional(c, {m: v for m, v in manifests().items() if m in wanted})
    for mid, err in errors.items():
        for r in rows:
            if r.id.startswith(f'module:{mid}:'):
                r.set(FAIL, f'install through consent route returned {err}')
    for mid in sorted({r.id.split(':')[1] for r in rows if r.id.startswith('module:')}):
        try:
            run_module(c, rows, mid)
        except Exception as e:
            for r in rows:
                if r.id.startswith(f'module:{mid}:') and r.status != FAIL:
                    r.set(FAIL, f'check crashed: {e}')
    if setup:
        run_setup_writes(c, rows, setup)
    try:
        run_today(c, by['today-real'], browser)
    except Exception as e:
        by['today-real'].set(FAIL, f'check crashed: {e}')
    try:
        check_server_kinds(c, rows)
    except Exception as e:
        for r in rows:
            if r.id.startswith('job:'):
                r.set(FAIL, f'server job kinds check: {e}')
    else:
        run_jobs(rows, c, setup)
    return rows


def report(rows):
    return {'verdict': verdict(rows), 'rows': [r.as_json() for r in rows],
            'counts': {s: sum(1 for r in rows if r.status == s) for s in (PASS, FAIL, INCOMPLETE)}}


def run_sharing(row):
    """Turning sharing on needs the operating system's own permission prompt, which no
    headless guest can answer. Phase 7 proved it on a real desktop. This row stays open."""
    return row.set(INCOMPLETE, 'sharing needs the OS permission prompt; not driven on a headless guest')


def run_chat(client, row, turn=None):
    """Chat with tools passes only on a recorded tool call and the row it wrote.

    `turn` runs one real chat turn on the guest and returns (ok, reason); see chat_row.py. Without
    it there is no model to talk to: a missing fixture, so the row stays open, never a pass on sample replies."""
    if turn is None:
        return row.set(INCOMPLETE, 'no model fixture was given, so no real chat turn was sent')
    try:
        ok, why = turn(client)
    except Exception as e:  # a broken setup is a failed row, not a crashed run
        return row.set(FAIL, f'chat turn setup failed: {e}'[:300])
    return row.set(PASS) if ok else row.set(FAIL, why[:300])


def run_backup(client, rows):
    """Create then verify a backup through the app's own backup route."""
    by = {r.id: r for r in rows}
    s, body = client.call('POST', '/api/backups', {'action': 'backup'}, timeout=600)
    if s != 200 or not body.get('backups'):
        msg = body.get('message') if isinstance(body, dict) else body
        code = f" ({body['code']})" if isinstance(body, dict) and body.get('code') else ''
        by['backup-create'].set(FAIL, f'HTTP {s}: {msg}{code}')
        by['backup-verify'].set(INCOMPLETE, 'no backup to verify')
        return None
    bid = body['backups'][0]['id']
    by['backup-create'].set(PASS)
    s, body = client.call('POST', '/api/backups', {'action': 'verify', 'id': bid}, timeout=900)
    ok = s == 200 and any(b['id'] == bid and b['verified'] for b in body.get('backups', []))
    by['backup-verify'].set(PASS if ok else FAIL, '' if ok else f'HTTP {s}')
    return bid


def run_restore(make_client, row, bid, words, acct, own):
    """Restore on a second machine is not reachable over the server's own interface.

    The server's restore route reopens the backup with the key store of the machine it
    runs on, so it only restores that machine's own backups (verified: a backup from
    another machine ends in app_restore_failed after the credentials step). Moving a backup
    to a new computer is the desktop app's new-computer flow, which needs a graphical
    session and a file picker. The row stays incomplete instead of reporting a failure
    the product does not have."""
    return row.set(INCOMPLETE, 'new-computer restore only runs in the desktop app window; '
                   'the server route restores a machine\'s own backups only')


# Part 6o: the focused restore and sharing rows.

ANSWERED, REFUSED = 'answered', 'refused'


def probe(origin, ca_file, acct, timeout=6):
    """What a second machine sees. ANSWERED only when the server serves its sign-in page and
    then lets the real account in. Any refusal, timeout or error page is REFUSED."""
    client = Client(origin, ca_file)
    try:
        status, _ = client.call('GET', '/sign-in', timeout=timeout)
        if status != 200:
            return REFUSED, f'sign-in page returned HTTP {status}'
        status, _ = client.call('POST', '/api/auth/sign-in/email', acct, timeout=timeout)
        if status != 200:
            return REFUSED, f'sign-in returned HTTP {status}'
        status, body = client.call('GET', '/api/me', timeout=timeout)
        if status == 200 and isinstance(body, dict) and body.get('user', {}).get('email') == acct['email']:
            return ANSWERED, ''
        return REFUSED, f'/api/me returned HTTP {status}'
    except (OSError, ssl.SSLError, ValueError) as e:
        return REFUSED, type(e).__name__


def judge_sharing(row, off_before, on, off_after):
    """Pass only when sharing off is refused, on is answered and off again is refused.
    Each argument is the (state, detail) pair from probe."""
    if off_before[0] != REFUSED:
        return row.set(FAIL, 'a second machine reached the server before sharing was turned on')
    if on[0] != ANSWERED:
        return row.set(FAIL, f'a second machine could not reach the server with sharing on: {on[1]}')
    if off_after[0] != REFUSED:
        return row.set(FAIL, 'a second machine still reached the server after sharing was turned off')
    return row.set(PASS)


def judge_restore(row, returncode, detail=''):
    """The desktop restore screen run ends 0 only after it refused wrong words and then
    restored and signed in. Anything else is a failure."""
    if returncode == 0:
        return row.set(PASS)
    return row.set(FAIL, f'restore screen run exited {returncode}: {detail}'.rstrip(': '))


DAMAGED_STEP = 'damaged archive target listing'
CONTROL_REFUSED = 'control: wrong words refused on screen'


def judge_restore_windows(row, returncode, stdout, detail='', control=False):
    """Windows restore screen run. Both runs must show the damaged-archive step ran. The positive run
    passes on exit 0. The wrong-words control passes its own check only when the screen printed its
    refusal, and then the row itself fails (nothing was restored), for that stated reason. A control
    that stops any other way is incomplete, never a refusal."""
    if DAMAGED_STEP not in stdout:
        return row.set(INCOMPLETE if control else FAIL, f'the damaged-archive step did not run (exit {returncode}) {detail}'.strip())
    if control:
        if returncode == 0 and CONTROL_REFUSED in stdout:
            return row.set(FAIL, 'the restore screen refused the wrong recovery words (wrong-key alert shown), nothing restored')
        return row.set(INCOMPLETE, f'the control stopped before the screen refused the words (exit {returncode}) {detail}'.strip())
    return judge_restore(row, returncode, detail)


def judge_sharing_linked(row, off_before, on, off_after, link_alive, link_detail=''):
    """judge_sharing, but only once the private link to the owner's machine is shown alive on its own.
    With a dead link every probe is refused, so the sharing result would say nothing."""
    if not link_alive:
        return row.set(INCOMPLETE, f'the private link to the owner machine is not alive ({link_detail}); sharing was not judged')
    return judge_sharing(row, off_before, on, off_after)
