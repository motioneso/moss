#!/usr/bin/env python3
"""Remove each M5 boundary and require its real-server assertion to fail. CI only."""
import os
from pathlib import Path
import subprocess
import sys

from phase7_backup_engine import REPO

HERE = Path(__file__).resolve().parent
SOURCE = REPO / 'rust-spike/shell/app/src/backups.rs'
CONTROLS = {
    'permissions': (
        '''    if let Err(response) = require_admin(&admin, &access).await {
        return response;
    }''',
        '    // negative control: omit administrator check',
        5, 'access controls'),
    'metadata': (
        'json!({"backups":backups,"settings":settings.json(instance),"operation":operation})',
        'json!({"backups":backups,"settings":settings.json(instance),"operation":operation,"words":std::env::var("MOSS_BACKUP_SCREEN_LEAK_FIXTURE").unwrap_or_default()})',
        1, 'metadata projection'),
    'locked': (
        '            key_ready(&instance)?;',
        '            // negative control: omit locked-store error mapping',
        1, 'locked store'),
}


def build_server():
    done = subprocess.run(['cargo', '+1.95.0', 'build', '--locked', '--manifest-path',
                           str(REPO / 'rust-spike/shell/Cargo.toml'), '-p', 'moss-server'])
    if done.returncode:
        raise AssertionError('negative control server build failed')


def main():
    if os.environ.get('GITHUB_ACTIONS') != 'true' or not sys.platform.startswith('linux'):
        raise AssertionError('negative controls require a disposable Linux CI VM')
    original = SOURCE.read_text()
    try:
        for probe, (before, after, count, checkpoint) in CONTROLS.items():
            if original.count(before) != count:
                raise AssertionError('control patch no longer matches: ' + probe)
            SOURCE.write_text(original.replace(before, after))
            try:
                build_server()
                result = subprocess.run([sys.executable, str(HERE / 'phase7_backup_screens.py'),
                                         '--no-build', '--probe', probe, *sys.argv[1:]],
                                        text=True, capture_output=True, timeout=2400)
            finally:
                SOURCE.write_text(original)
            # Do not publish mutated response bytes or browser exceptions.
            expected = 'FAIL: phase7_backup_screens checkpoint: ' + checkpoint
            print(f'control {probe}: exact runner exit {result.returncode}', flush=True)
            if result.returncode != 1 or expected not in result.stdout:
                raise AssertionError('control did not fail at its own assertion: ' + probe)
            print('ok: removed ' + probe + ' boundary failed at ' + checkpoint, flush=True)
        marker = '    boundary("source-stopped")?;'
        SOURCE_RESTORE = REPO / 'rust-spike/shell/app/src/backup_restore.rs'
        restore_original = SOURCE_RESTORE.read_text()
        dispatch = '.and_then(|input| run(&instance, input));'
        reaper = '''        if !child.wait().is_ok_and(|status| status.success()) {
            failed(&owner);
        }'''
        if restore_original.count(dispatch) != 1 or restore_original.count(reaper) != 1:
            raise AssertionError('worker-dispatch fault no longer matches')
        # The actual child process reads its input, then exits before entering restore.
        # First reproduce the stuck
        # progress state without its reaper protection, then require the same fault to recover.
        browser_source = REPO / 'rust-spike/shell/app/assets/backups.js'
        browser_original = browser_source.read_text()
        dismiss = 'byId("retry-button").addEventListener("click", () => act("dismiss-restore"));'
        if browser_original.count(dismiss) != 1:
            raise AssertionError('restore-result dismissal control no longer matches')
        for protected, dismissed in ((False, True), (True, False), (True, True)):
            browser_source.write_text(browser_original if dismissed else browser_original.replace(
                dismiss, 'byId("retry-button").addEventListener("click", load);'))
            fault = restore_original.replace(dispatch, '.and_then(|_input: Value| -> Result<(), String> { std::process::exit(1) });')
            if not protected:
                fault = fault.replace(reaper, '        let _ = child.wait();')
            SOURCE_RESTORE.write_text(fault)
            try:
                build_server()
                result = subprocess.run([sys.executable, str(HERE / 'phase7_backup_screens.py'),
                                         '--no-build', '--probe', 'worker', *sys.argv[1:]],
                                        text=True, capture_output=True, timeout=2400)
                print(f'worker-dispatch fault, protection {protected}, dismissal {dismissed}: exact runner exit {result.returncode}', flush=True)
                if protected and not dismissed:
                    if result.returncode != 1 or 'FAIL: phase7_backup_screens checkpoint: dismiss stale restore result' not in result.stdout:
                        raise AssertionError('original Retry did not reproduce the stale restore result')
                elif protected:
                    if result.returncode != 0 or 'phase7_backup_screens probe PASS' not in result.stdout:
                        raise AssertionError('worker-dispatch fault did not report failure on the original server')
                elif result.returncode != 1 or 'FAIL: phase7_backup_screens checkpoint: worker failure returns to source' not in result.stdout:
                    raise AssertionError('unprotected worker-dispatch fault did not reproduce stuck progress')
            finally:
                SOURCE_RESTORE.write_text(restore_original)
                browser_source.write_text(browser_original)
        if restore_original.count(marker) != 1:
            raise AssertionError('restore fault marker no longer matches')
        SOURCE_RESTORE.write_text(restore_original.replace(marker, marker + '\n    return Err(FAILED.into()); // fixture failure after source drain'))
        try:
            build_server()
            result = subprocess.run([sys.executable, str(HERE / 'phase7_backup_screens.py'),
                                     '--no-build', '--probe', 'rollback', *sys.argv[1:]],
                                    text=True, capture_output=True, timeout=2400)
            print(f'restore drained-source fault: exact runner exit {result.returncode}', flush=True)
            if result.returncode != 0 or 'phase7_backup_screens probe PASS' not in result.stdout:
                raise AssertionError('drained-source fault did not return to the original server')
        finally:
            SOURCE_RESTORE.write_text(restore_original)
        ready = '            record(&instance, "done", entry.created_at)?;'
        protection = '''    // Removing the fence permits new writers. From this point on, keep the selected
    // generation even if service startup or the final status write fails.
    rollback.armed = false;'''
        if restore_original.count(ready) != 1 or restore_original.count(protection) != 1:
            raise AssertionError('activation fault no longer matches')
        for protected in (False, True):
            fault = restore_original.replace(ready, '            return Err(FAILED.into()); // fixture failure after server readiness')
            if not protected:
                fault = fault.replace(protection, '    // negative control: permit rollback after activation')
            SOURCE_RESTORE.write_text(fault)
            try:
                build_server()
                result = subprocess.run([sys.executable, str(HERE / 'phase7_backup_screens.py'),
                                         '--no-build', '--probe', 'activation', *sys.argv[1:]],
                                        text=True, capture_output=True, timeout=2400)
                print(f'activation fault, protection {protected}: exact runner exit {result.returncode}', flush=True)
                if protected:
                    if result.returncode != 0 or 'phase7_backup_screens probe PASS' not in result.stdout:
                        raise AssertionError('activation fault did not keep the selected generation')
                elif result.returncode != 1 or 'FAIL: phase7_backup_screens checkpoint: activated restore stays selected' not in result.stdout:
                    raise AssertionError('unprotected activation fault did not reproduce rollback')
            finally:
                SOURCE_RESTORE.write_text(restore_original)
    finally:
        SOURCE.write_text(original)
        build_server()
    print('backup screen negative controls PASS', flush=True)


if __name__ == '__main__':
    main()
