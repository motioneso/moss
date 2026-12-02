#!/usr/bin/env python3
"""Observe accepted-write and crash cases fail with their protections removed."""
import os
from pathlib import Path
import subprocess
import sys

from phase7_update_switch import build, REPO


def main():
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'Disposable CI only'
    args = sys.argv[1:]
    if args[:1] == ['--']:
        args = args[1:]
    controls = [
        ('rollback-after-activation', REPO / 'rust-spike/update-switch/src/recovery.rs',
         'if has(&records, "activated") {', 'if false && has(&records, "activated") {',
         'accepted-write', 'accepted write never falls back to N'),
        ('skip-journal-resume', REPO / 'rust-spike/shell/launcher/src/main.rs',
         '&& root.join("update-pending.json").exists()', '&& false && root.join("update-pending.json").exists()',
         'resume', 'startup replays the pending journal (deadline)'),
    ]
    failed = []
    for name, path, old, new, case, expected in controls:
        original = path.read_bytes()
        old, new = old.encode(), new.encode()
        try:
            assert original.count(old) == 1, 'Guard removal must match exactly once: ' + name
            path.write_bytes(original.replace(old, new))
            build()
            argv = [sys.executable, str(Path(__file__).with_name('phase7_update_rollback.py')),
                    '--no-build', '--case', case, '--resume-deadline', '30', *args]
            print('COMMAND:', subprocess.list2cmdline(argv), flush=True)
            done = subprocess.run(argv, capture_output=True, text=True, timeout=1800)
            print(f'CONTROL: {name}; EXIT: {done.returncode} (expected 1)', flush=True)
            print('\n'.join(done.stdout.splitlines()[-10:]), flush=True)
            if done.returncode != 1 or 'phase7_update_rollback FAIL: ' + expected not in done.stdout:
                failed.append(name)
        finally:
            path.write_bytes(original)
    build()
    if failed:
        raise SystemExit('Guard removals did not fail at their assertion: ' + ', '.join(failed))
    print('update rollback negative controls PASS', flush=True)


if __name__ == '__main__':
    main()
