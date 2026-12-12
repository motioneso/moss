"""F19 deterministic byte-lock proof on a disposable, already running Windows instance.

The test process holds the actual host.lock path throughout the backup call. A second
held file under an ordinary user directory must fail backup; releasing that file must
restore success while the original host lock remains held. This tests backup selection,
not the module installer's timing or its ownership of the lock.
"""
import argparse
import contextlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs
import guest_setup_writes
import guest_windows
import guest_windows_jobs
from guest_windows_lock_probe import read_first_byte
import parity_core as core


@contextlib.contextmanager
def hold(path):
    import msvcrt
    with Path(path).open('a+b', buffering=0) as stream:
        # A byte must exist for ReadFile to demonstrate the live lock violation.
        if stream.seek(0, 2) == 0:
            stream.write(b'0')
        stream.seek(0)
        msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
        try:
            yield
        finally:
            stream.seek(0)
            msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)


def locked(path):
    try:
        read_first_byte(path)
    except OSError as exc:
        if getattr(exc, 'winerror', None) == 33:
            return 33
        raise
    raise AssertionError('ReadFile did not observe the held byte lock')


def attempt(client, path, label):
    before = locked(path)
    rows = [core.Row('backup-create', 'backup', ''), core.Row('backup-verify', 'backup', '')]
    core.run_backup(client, rows)
    after = locked(path)
    return {'phase': label, 'readBefore': before, 'readAfter': after, 'rows': [r.as_json() for r in rows]}


def run(client, folder):
    folder = Path(folder)
    runtime = folder / 'modules/modules/host.lock'
    assert runtime.is_file(), 'the real module host lock path does not exist'
    control = folder / 'f19-user-file-control/host.lock'
    control.parent.mkdir()
    receipts = []
    try:
        with hold(runtime):
            receipts.append(attempt(client, runtime, 'runtime-lock-held'))
            with hold(control):
                receipts.append(attempt(client, control, 'user-file-lock-held'))
            control.unlink()
            receipts.append(attempt(client, runtime, 'user-lock-removed-runtime-still-held'))
    finally:
        control.unlink(missing_ok=True)
        control.parent.rmdir()
    return receipts


def qualifies(receipts):
    phases = ['runtime-lock-held', 'user-file-lock-held', 'user-lock-removed-runtime-still-held']
    expected = ['backup-create', 'backup-verify']
    if len(receipts) != 3:
        return False
    for receipt, phase in zip(receipts, phases):
        if (receipt.get('phase') != phase or receipt.get('readBefore') != 33
                or receipt.get('readAfter') != 33
                or [r.get('id') for r in receipt.get('rows', [])] != expected):
            return False
    first, control, recovered = receipts
    return (all(r['status'] == core.PASS for r in first['rows'] + recovered['rows'])
            and control['rows'][0]['status'] == core.FAIL
            and control['rows'][1]['status'] == core.INCOMPLETE
            and 'HTTP 422' in control['rows'][0]['reason']
            and 'app_backup_failed' in control['rows'][0]['reason'])


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', required=True)
    args = ap.parse_args(argv)
    guest_windows_jobs.bind()
    client = guest_setup_writes.client()
    guest_jobs.sign_in(client, json.loads(guest_setup_writes.ACCOUNT.read_text()))
    receipts = run(client, guest_windows.FOLDER)
    result = {'qualified': qualifies(receipts), 'holder': 'test process', 'attempts': receipts}
    Path(args.out).write_text(json.dumps(result, indent=1))
    print(json.dumps(result))
    return 0 if result['qualified'] else 1


if __name__ == '__main__':
    sys.exit(main())
