#!/usr/bin/env python3
"""Remove each disk-result guard, rebuild, and observe the real browser case fail."""
import os
from pathlib import Path
import subprocess
import sys

from phase7_app_screens import build_screens
from phase7_update_switch import REPO

DISK = REPO / 'rust-spike/shell/connect/src/disk.rs'


def main():
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'Disposable CI only'
    args = sys.argv[1:]
    if args[:1] == ['--']:
        args = args[1:]
    controls = [
        # A verified result without a protection claim must never read as On.
        ('on-without-claim', 'Status::Verified if claim_protection => "on",',
         'Status::Verified => "on",'),
        # An unreadable result must never read as Off or On.
        ('off-for-unknown', '        _ => "unknown",\n    };\n    json!({"screen":"disk"',
         '        _ => "off",\n    };\n    json!({"screen":"disk"'),
    ]
    failed = []
    for name, old, new in controls:
        original = DISK.read_bytes()
        try:
            assert original.count(old.encode()) == 1, 'Guard removal must match exactly once: ' + name
            DISK.write_bytes(original.replace(old.encode(), new.encode()))
            build_screens()
            argv = [sys.executable, str(Path(__file__).with_name('phase7_app_screens.py')),
                    '--no-build', '--case', 'disk', *args]
            print('COMMAND:', subprocess.list2cmdline(argv), flush=True)
            done = subprocess.run(argv, capture_output=True, text=True, timeout=1800)
            print(f'CONTROL: {name}; EXIT: {done.returncode} (expected 1)', flush=True)
            print('\n'.join(done.stdout.splitlines()[-8:]), flush=True)
            if done.returncode != 1 or 'phase7_app_screens FAIL: every browser case passed (failed: disk)' not in done.stdout:
                failed.append(name)
        finally:
            DISK.write_bytes(original)
    build_screens()
    if failed:
        raise SystemExit('Guard removals did not fail at their assertion: ' + ', '.join(failed))
    print('app screens negative controls PASS', flush=True)


if __name__ == '__main__':
    main()
