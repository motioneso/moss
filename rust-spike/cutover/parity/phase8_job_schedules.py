#!/usr/bin/env python3
"""phase8_job_schedules: port plan 3.3, every schedule compared with the old list.

Each TypeScript schedule is read from its source and compared with the Rust schedule for the same
kind. The check fails when a Rust schedule is removed or changed while its kind stays, when a
TypeScript schedule changes, and when either side has a schedule no row names. Rows with no Rust
schedule must explain their exclusion. Approved Rust-only schedules are checked separately.
Then it plants each fault in a scratch copy and requires the check to fail.
"""
import json
import re
import shutil
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
DATA = 'rust-spike/cutover/parity/phase8-job-schedules.json'
SKIP = ('node_modules', '/dist/', '.test.', '.d.ts')
TS_CALL = re.compile(r'\bboss\.schedule\(\s*([A-Z_]+)')
TS_CONST = re.compile(r'export const ([A-Z_]+_QUEUE)\b[^=]*=\s*(?:\{\s*name:\s*)?"([^"]+)"')


def pull(root, spec):
    p = root / spec['file']
    if not p.is_file():
        return None
    m = re.search(spec['re'], p.read_text())
    return m.group(1) if m else None


def ts_scheduled(root):
    """Queue names the TypeScript source passes to boss.schedule, and external manifest schedules."""
    consts, called = {}, set()
    for p in (root / 'packages').rglob('*.ts'):
        if any(x in str(p) for x in SKIP):
            continue
        text = p.read_text(errors='ignore')
        consts.update({m.group(1): m.group(2) for m in TS_CONST.finditer(text)})
        called |= {m.group(1) for m in TS_CALL.finditer(text)}
    names = [{consts.get(c, c)} for c in called]
    for p in (root / 'external-modules').glob('*/jarvis.module.json'):
        for s in json.loads(p.read_text()).get('worker', {}).get('schedules', []):
            names.append({s.get('queue'), s.get('jobKind'), s.get('id')} - {None})
    return names


def rust_files(root):
    out = set()
    for p in (root / 'modules').glob('*/src/**/*.rs'):
        if '/tests/' in str(p):
            continue
        text = p.read_text(errors='ignore')
        if '"cron"' in text or re.search(r'CRON: &str', text):
            out.add(str(p.relative_to(root)))
    return out


def check(root):
    bad = []
    data = json.loads((root / DATA).read_text())
    rows = data['schedules']
    for r in rows:
        q = r['queue']
        ts = pull(root, r['ts'])
        if ts is None:
            bad.append(f'{q}: the TypeScript schedule is gone from {r["ts"]["file"]}')
        elif ts != r['cron']:
            bad.append(f'{q}: TypeScript schedule is now {ts}, the list says {r["cron"]}')
        if r['rust']:
            check_rust(root, r, bad)
        elif not r.get('note'):
            bad.append(f'{q}: excluded schedule needs a reason')
    native = data.get('rustOnlySchedules', [])
    for r in native:
        if not r.get('note'):
            bad.append(f'{r["queue"]}: Rust-only schedule needs a reason')
        check_rust(root, r, bad)
    named = {r['queue'] for r in rows}
    for alias in ts_scheduled(root):
        if not alias & named:
            bad.append(f'TypeScript schedule for {sorted(alias)[0]} has no row')
    mapped = {r['rust']['file'] for r in rows + native if r['rust']}
    for f in sorted(rust_files(root) - mapped):
        bad.append(f'Rust file {f} declares a schedule that no row names')
    return bad


def check_rust(root, row, bad):
    rs = pull(root, row['rust'])
    if rs is None:
        bad.append(f'{row["queue"]}: the Rust schedule is gone from {row["rust"]["file"]} but the kind stays')
    elif rs != row['cron']:
        bad.append(f'{row["queue"]}: Rust schedule is {rs}, expected {row["cron"]}')


def stage(tmp):
    keep = {DATA}
    data = json.loads((ROOT / DATA).read_text())
    for r in data['schedules'] + data.get('rustOnlySchedules', []):
        if 'ts' in r:
            keep.add(r['ts']['file'])
        if r['rust']:
            keep.add(r['rust']['file'])
    keep |= rust_files(ROOT)
    for p in (ROOT / 'packages').rglob('*.ts'):
        if not any(x in str(p) for x in SKIP) and 'boss.schedule' in p.read_text(errors='ignore'):
            keep.add(str(p.relative_to(ROOT)))
        elif not any(x in str(p) for x in SKIP) and '_QUEUE' in p.read_text(errors='ignore'):
            keep.add(str(p.relative_to(ROOT)))
    keep |= {str(p.relative_to(ROOT)) for p in (ROOT / 'external-modules').glob('*/jarvis.module.json')}
    for rel in keep:
        dst = tmp / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(ROOT / rel, dst)


def sub(path, old, new):
    text = path.read_text()
    assert old in text, f'control text {old!r} not in {path}'
    path.write_text(text.replace(old, new, 1))


def controls():
    missed = []

    def expect(name, fn, needle):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            stage(tmp)
            fn(tmp)
            got = check(tmp)
            ok = any(needle in g for g in got)
            print(f'  control {name}: {"fails as it should" if ok else "NOT CAUGHT"}')
            if not ok:
                missed.append(name)

    expect('Rust schedule removed, kind stays',
           lambda t: sub(t / 'modules/backtrack/src/upkeep.rs', 'pub const CRON: &str = "7 * * * *";', ''),
           'Rust schedule is gone')
    expect('Rust schedule changed, kind stays',
           lambda t: sub(t / 'modules/connectors/src/google_sync.rs', 'const CRON: &str = "*/15 * * * *"', 'const CRON: &str = "*/20 * * * *"'),
           'Rust schedule is */20 * * * *')
    expect('Rust schedule changed in an inline schedule call',
           lambda t: sub(t / 'modules/tasks/src/jobs.rs', '"cron":"0 3 * * *"', '"cron":"0 4 * * *"'),
           'tasks-recurrence-materialize: Rust schedule is 0 4')
    expect('host purge schedule changed, kind stays',
           lambda t: sub(t / 'rust-spike/host-jobs/src/lib.rs', 'DIAGNOSTICS_LOG_PURGE_CRON: &str = "43 * * * *"', 'DIAGNOSTICS_LOG_PURGE_CRON: &str = "44 * * * *"'),
           'diagnostics.log_purge: Rust schedule is 44')
    expect('heartbeat schedule removed, kind stays',
           lambda t: sub(t / 'rust-spike/host-jobs/src/heartbeat.rs', 'pub const SWEEP_CRON: &str = "*/5 * * * *";', ''),
           'chat.heartbeat-sweep: the Rust schedule is gone')
    expect('Rust-only Wellness maintenance schedule changed',
           lambda t: sub(t / 'modules/wellness/src/reminders.rs', '"cron":"0 0 * * *"', '"cron":"0 1 * * *"'),
           'wellness-medication-reminder: Rust schedule is 0 1')
    expect('archived schedule exclusion loses its reason',
           lambda t: sub(t / DATA, '"note": "Archived module; E8-8."', '"note": null'),
           'excluded schedule needs a reason')
    expect('TypeScript schedule changed',
           lambda t: sub(t / 'packages/notes/src/schedule.ts', 'NOTES_SYNC_CRON = "*/15 * * * *"', 'NOTES_SYNC_CRON = "*/10 * * * *"'),
           'TypeScript schedule is now */10')

    def plant_ts(t):
        d = t / 'packages/planted/src'
        d.mkdir(parents=True)
        (d / 'jobs.ts').write_text('export const PLANTED_QUEUE = "planted.queue";\nawait boss.schedule(PLANTED_QUEUE, "* * * * *", {});\n')

    def plant_rust(t):
        d = t / 'modules/planted/src'
        d.mkdir(parents=True)
        (d / 'lib.rs').write_text('const CRON: &str = "* * * * *";\n')

    expect('planted TypeScript schedule with no row', plant_ts, 'planted.queue has no row')
    expect('planted Rust schedule with no row', plant_rust, 'modules/planted/src/lib.rs')
    return missed


def main():
    bad = check(ROOT)
    data = json.loads((ROOT / DATA).read_text())
    rows = data['schedules']
    none = [r for r in rows if not r['rust']]
    print(f'real tree: {len(rows)} legacy schedules, {len(rows) - len(none)} compared, {len(none)} excluded, {len(data.get("rustOnlySchedules", []))} Rust-only, {len(bad)} problem(s)')
    for r in none:
        print(f'  excluded {r["queue"]}: {r["note"]}')
    for r in data.get('rustOnlySchedules', []):
        print(f'  Rust-only {r["queue"]}: {r["note"]}')
    for b in bad:
        print('  -', b)
    missed = controls()
    for m in missed:
        print('MISSED', m)
    return 1 if bad or missed else 0


if __name__ == '__main__':
    sys.exit(main())
