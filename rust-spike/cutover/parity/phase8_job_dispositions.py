#!/usr/bin/env python3
"""phase8_job_dispositions: every TypeScript job kind has a disposition, and the checklist shows it.

Checks, against the real tree:
  1. Every queue the TypeScript source names (queue constants, manifest jobs, external-module
     queues) is in the classification file or in the extra-queue list.
  2. Each of the 78 job kinds has one disposition row: ported (named), declared-only (the old app
     declared it and never ran it), missing (own build part in
     the plan) or dropped (needs Ben's E8 ruling in phase8-e8-rulings.json).
  3. The generated checklist equals the dispositions minus ruled drops, and a server kind with
     no row fails the run.
Then it plants each fault in a scratch copy and requires the check to fail.
"""
import copy
import json
import re
import shutil
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parity_core as core  # noqa: E402

ROOT = core.ROOT
PLAN = 'docs/superpowers/plans/2026-12-03-rust-phase8-plan.md'
CLASS = 'rust-spike/backup/data/phase8-classification.json'
FIXTURE = {'none-needed': 'none', 'planned-model-fixture': 'model', 'planned-test-peer': 'push',
           'standin': 'standin', 'uncovered': 'uncovered'}
# The old classification filed these under no outside service. The plan appendix moves them.
OVERRIDES = {'chat.scheduled-read': 'model', 'notifications.push.summary': 'push', 'memory:memory.vault-ingest-sweep': 'model',
             'meetings:meetings.capture-maintenance': 'standin', 'meetings:meetings.recording-import': 'standin',
             'meetings:meetings.recording-notice': 'model', 'news:news-refresh': 'standin', 'news:news-revalidate': 'standin', 'notes:notes.sync': 'model',
             'system.upgrade-check': 'standin', 'connectors:calendar-monitor': 'standin',
             'connectors:google-sync-sweep': 'standin',
             # Parts C5 and C6: the sweep only queues beats, and the bookkeeping wake runs a model call.
             'chat.heartbeat-sweep': 'none', 'chat.scheduled-read-bookkeeping': 'model'}
QUEUE_CONST = re.compile(r'export const (\w+_QUEUE)\b[^=]*=\s*(?:\{\s*name:\s*)?["\']([^"\']+)["\']')
SKIP = ('node_modules', '/dist/', '.test.', '.d.ts')


def ts_queues(root):
    """Queue names the TypeScript source and manifests declare."""
    found = {}
    for base in ('packages', 'apps'):
        for p in sorted((root / base).rglob('*.ts')):
            if any(x in str(p) for x in SKIP):
                continue
            for m in QUEUE_CONST.finditer(p.read_text(errors='ignore')):
                found[m.group(2)] = str(p.relative_to(root))
    for p in sorted((root / 'external-modules').glob('*/jarvis.module.json')):
        for q in json.loads(p.read_text()).get('worker', {}).get('queues', []):
            found[q['name']] = str(p.relative_to(root))
    return found


def known_names(cl, disp):
    names = set(cl['queues']) | set(disp.get('extraTypeScriptQueues', {}))
    return names | {n.replace('.', '-', 1) for n in names} | {n.replace('-', '.', 1) for n in names}


def check(root, server_kinds=None, rulings=None):
    """Return a list of problems. Empty means the tree is consistent."""
    bad = []
    cl = json.loads((root / CLASS).read_text())
    disp = json.loads((root / 'rust-spike/cutover/parity/phase8-job-dispositions.json').read_text())
    rows = disp['rows']
    if rulings is None:
        rp = root / 'rust-spike/cutover/parity/phase8-e8-rulings.json'
        rulings = json.loads(rp.read_text()) if rp.is_file() else {'rulings': {}}
    plan = (root / PLAN).read_text()

    known = known_names(cl, disp)
    for name, where in sorted(ts_queues(root).items()):
        if name not in known:
            bad.append(f'TypeScript queue {name} ({where}) has no disposition')

    want = {f'{mid}:{k}' for mid, m in core.manifests(root).items() for k in m.get('jobs', {})}
    want |= {n for n, v in cl['queues'].items() if not v.get('rust')}
    for k in sorted(want - set(rows)):
        bad.append(f'job kind {k} has no disposition row')
    for k in sorted(set(rows) - want):
        bad.append(f'disposition row {k} matches no job kind')

    questions = {q['id'] for q in disp.get('e8Questions', [])}
    drops = {k for k, v in rulings.get('rulings', {}).items() if v.get('decision') == 'drop'}
    parts = {}
    for k, r in rows.items():
        for f in ('trigger', 'plant', 'result', 'fixture', 'disposition'):
            if not r.get(f):
                bad.append(f'{k}: {f} is empty')
        if r.get('disposition') == 'ported':
            if not r.get('rust'):
                bad.append(f'{k}: ported but names no Rust counterpart')
            for ref in r.get('rust') or []:
                if ':' in ref and not ref.startswith('rust-spike') and ref not in want:
                    bad.append(f'{k}: Rust counterpart {ref} is not a declared job kind')
        elif r.get('disposition') == 'missing':
            part = r.get('buildPart')
            if not part:
                bad.append(f'{k}: missing but has no build part')
            elif part in parts:
                bad.append(f'{k}: build part {part} is shared with {parts[part]}')
            else:
                parts[part] = k
                line = next((l for l in plan.split('\n') if l.startswith(f'| {part} ')), None)
                if line is None:
                    bad.append(f'{k}: build part {part} is not in the plan')
                elif f'`{k}`' not in line:
                    bad.append(f'{k}: build part {part} row does not name the kind')
        elif r.get('disposition') == 'declared-only':
            # The old app declared the kind and never ran it. The Rust side must do the same, and say so.
            if not r.get('note') or 'old app' not in r['note']:
                bad.append(f'{k}: declared-only but the note does not name the old-app evidence')
            for ref in r.get('rust') or []:
                if ':' in ref and not ref.startswith('rust-spike') and ref not in want:
                    bad.append(f'{k}: Rust counterpart {ref} is not a declared job kind')
        elif r.get('disposition') == 'dropped':
            if r.get('e8') not in drops:
                bad.append(f'{k}: dropped without a drop ruling from Ben')
        else:
            bad.append(f'{k}: unknown disposition {r.get("disposition")}')
        if r.get('e8') and r['e8'] not in questions:
            bad.append(f'{k}: names {r["e8"]}, which is not an E8 question')
        old = cl['manifestKinds'].get(k) if r.get('scope') == 'manifest' else cl['queues'].get(k)
        if old is not None:
            expect = OVERRIDES.get(k, FIXTURE.get(old['fixture']))
            if r.get('fixture') != expect:
                bad.append(f'{k}: fixture {r.get("fixture")} differs from the classification ({expect})')
    for k, r in disp.get('extraTypeScriptQueues', {}).items():
        if r.get('disposition') == 'dropped' and r.get('e8') not in drops:
            bad.append(f'{k}: dropped without a drop ruling from Ben')
        if r.get('e8') not in questions:
            bad.append(f'{k}: has no E8 question')
    for q in questions:
        if f'**{q}**' not in plan:
            bad.append(f'{q} is not in the plan')

    try:
        rows_made = core.build_checklist(root, cl, server_kinds, disp['rows'], rulings)
    except AssertionError as e:
        bad.append(str(e))
        rows_made = []
    made = {r.id[4:] for r in rows_made if r.id.startswith('job:')}
    ruled = {k for k, r in rows.items() if r.get('e8') in drops and r['scope'] == 'host'}
    need = {k if r['scope'] == 'manifest' else f'host:{k}' for k, r in rows.items()
            if r.get('disposition') != 'ported' or r['scope'] == 'manifest'} - {f'host:{k}' for k in ruled}
    need = {k for k in need if k.startswith('host:') or ':' in k}
    for k in sorted(need - made):
        bad.append(f'checklist has no row for {k}')
    return bad


def stage(tmp):
    """A scratch tree with only what check() reads."""
    for base in ('packages', 'apps'):
        for p in (ROOT / base).rglob('*.ts'):
            if any(x in str(p) for x in SKIP):
                continue
            if 'QUEUE' in p.read_text(errors='ignore'):
                dst = tmp / p.relative_to(ROOT)
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(p, dst)
    for pat in ('modules/*/moss.module.json', 'external-modules/*/jarvis.module.json', CLASS, PLAN,
                'rust-spike/cutover/parity/*.json'):
        for p in ROOT.glob(pat):
            dst = tmp / p.relative_to(ROOT)
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(p, dst)
    (tmp / 'apps').mkdir(exist_ok=True)


def edit_json(path, fn):
    data = json.loads(path.read_text())
    fn(data)
    path.write_text(json.dumps(data))


def controls():
    """Each planted fault must produce a problem. Returns the faults that went unnoticed."""
    missed = []
    DISP = 'rust-spike/cutover/parity/phase8-job-dispositions.json'

    def expect(name, fn, needle, **kw):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            stage(tmp)
            extra = fn(tmp) or {}
            got = check(tmp, **{**kw, **extra})
            print(f'  control {name}: {"fails as it should" if any(needle in g for g in got) else "NOT CAUGHT"}')
            if not any(needle in g for g in got):
                missed.append(name)

    def plant_queue(tmp):
        d = tmp / 'packages/planted/src'
        d.mkdir(parents=True)
        (d / 'jobs.ts').write_text('export const PLANTED_QUEUE = "planted.unmapped-queue";\n')

    def plant_external(tmp):
        edit_json(tmp / 'external-modules/meals/jarvis.module.json',
                  lambda m: m['worker']['queues'].append({'name': 'meals.planted-queue'}))

    def drop_row(tmp):
        edit_json(tmp / DISP, lambda d: d['rows'].pop('chat.extract-facts'))

    def drop_without_ruling(tmp):
        edit_json(tmp / DISP, lambda d: d['rows']['chat.extract-facts'].update(disposition='dropped'))

    def declared_only_without_evidence(tmp):
        edit_json(tmp / DISP, lambda d: d['rows']['wellness:wellness-medication-reminder'].update(disposition='declared-only', note='declared'))

    def missing_without_part(tmp):
        edit_json(tmp / DISP, lambda d: d['rows']['module-build'].update(buildPart=None))

    def ported_without_counterpart(tmp):
        edit_json(tmp / DISP, lambda d: d['rows']['connectors.email-refresh-dispatch'].update(rust=[]))

    expect('planted unmapped TypeScript queue', plant_queue, 'planted.unmapped-queue')
    expect('planted unmapped external-module queue', plant_external, 'meals.planted-queue')
    expect('disposition row removed', drop_row, 'chat.extract-facts')
    expect('drop with no ruling', drop_without_ruling, 'dropped without a drop ruling')
    expect('declared-only kind with no old-app evidence', declared_only_without_evidence, 'does not name the old-app evidence')
    expect('missing kind with no build part', missing_without_part, 'no build part')
    expect('ported kind with no counterpart', ported_without_counterpart, 'names no Rust counterpart')
    expect('planted server kind missing from the checklist', lambda t: None, 'planted.server-kind',
           server_kinds=['host:chat.extract-facts', 'host:planted.server-kind'])

    expect('server reports a host kind under its Rust name', lambda t: None, 'planted.server-kind',
           server_kinds=['host:ai.purge-audit-log', 'host:planted.server-kind'])
    # The Rust name must map to the old row, or the real kind would show as unlisted.
    try:
        core.build_checklist(server_kinds=['host:ai.purge-audit-log'])
        mapped = True
    except AssertionError:
        mapped = False
    print(f'  control renamed host kind maps to its old row: {"as it should" if mapped else "WRONG"}')
    if not mapped:
        missed.append('renamed host kind')

    # A drop Ben ruled removes exactly that row from the checklist.
    disp = json.loads((HERE / 'phase8-job-dispositions.json').read_text())
    ruling = {'rulings': {'E8-3': {'decision': 'drop', 'by': 'Ben', 'date': '2000-01-01'}}}
    ids = {r.id for r in core.build_checklist(dispositions=disp['rows'], rulings=ruling)}
    base = {r.id for r in core.build_checklist(dispositions=disp['rows'], rulings={'rulings': {}})}
    ok = base - ids == {'job:host:chat.purge-classifier-shadow-records'} and not ids - base
    print(f'  control ruled drop leaves the checklist: {"as it should" if ok else "WRONG"}')
    if not ok:
        missed.append('ruled drop')
    return missed


def main():
    problems = check(ROOT)
    print(f'real tree: {len(problems)} problem(s)')
    for p in problems:
        print('  -', p)
    missed = controls()
    for m in missed:
        print('MISSED', m)
    return 1 if problems or missed else 0


if __name__ == '__main__':
    sys.exit(main())
