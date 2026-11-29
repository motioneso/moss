#!/usr/bin/env python3
"""Remove each guard, rebuild serially and observe the same native runner fail its assertion."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
RUNNER = HERE / 'phase7_update_switch.py'
spec = importlib.util.spec_from_file_location('update_runner', RUNNER)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


def main():
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'Negative rebuilds run only on disposable CI'
    args = sys.argv[1:]
    if args[:1] == ['--']:
        args = args[1:]
    fence = REPO / 'rust-spike/backup/src/fence.rs'
    apply = REPO / 'rust-spike/update-switch/src/main.rs'
    consumers = REPO / 'rust-spike/portability/src/update_fence.rs'
    download = REPO / 'rust-spike/update-switch/src/download.rs'
    inventory = REPO / 'rust-spike/portability/src/installed_instances.rs'
    controls = [
        ('no-artifact-digest', download, [
            ('total == artifact.size && format!("{:x}", hash.finalize()) == artifact.digest',
             'total == artifact.size'),
        ], 'damaged signed artifact refused before shutdown at the intended gate'),
        ('no-writer-fence', fence, [
            ('    portability::update_fence::check(instance)?;\n', ''),
        ], 'a write attempted after snapshot is refused with a clear error'),
        ('no-consumer-drain', apply, [
            ('lock(&instance.join(portability::update_fence::CONSUMERS))',
             'std::fs::File::open(instance.join(portability::update_fence::CONSUMERS))'),
        ], 'snapshot waits for the existing native writer to drain'),
        ('no-consumer-guard', consumers, [
            ('    if !crate::file_lock::try_shared(&file)? {\n        return Err(io::Error::other(ERROR));\n    }\n', ''),
        ], 'snapshot waits for the existing native writer to drain'),
        ('no-other-instances', apply, [
            ('portability::installed_instances::cohort(&old, &instance)?', 'vec![instance.clone()]'),
        ], 'every other server stays fenced during the snapshot'),
        ('no-generation-guard', inventory, [
            ('    let binding = json_file(&folder.join(BINDING))',
             '    if !updating { return Ok(()); }\n    let binding = json_file(&folder.join(BINDING))'),
        ], 'old program refuses a different instance generation before startup'),
        ('activation-after-consumers', apply, [
            ('    journal::require_activation(journal_path)?;', ''),
            ('    record_activation(&mut journal, &members, &next)?;\n', ''),
            ('    journal.record("consumers-started", json!({}))?;',
             '    std::thread::sleep(Duration::from_secs(3));\n'
             '    record_activation(&mut journal, &members, &next)?;\n'
             '    journal.record("consumers-started", json!({}))?;'),
            ('            journal::require_activation(&journal_path)?;', ''),
        ], 'activation is durable before the first new consumer starts'),
    ]
    failures = []
    for name, path, patches, expected in controls:
        original = path.read_text()
        try:
            patched = original
            for old, new in patches:
                assert old in patched, 'Negative patch no longer matches ' + name
                patched = patched.replace(old, new)
            path.write_text(patched)
            runner.build()
            argv = [sys.executable, str(RUNNER), '--no-build', *args]
            print('COMMAND:', subprocess.list2cmdline(argv), flush=True)
            done = subprocess.run(argv, capture_output=True, text=True, timeout=1800)
            print(f'CONTROL: {name}; EXIT: {done.returncode} (expected 1)', flush=True)
            # Runner prints fixed labels only, never its private fixture logs.
            print('\n'.join(done.stdout.splitlines()[-8:]), flush=True)
            if done.returncode != 1 or 'phase7_update_switch FAIL: ' + expected not in done.stdout:
                failures.append(name)
            if done.returncode == 2:
                # A broken fixture cannot prove later guard removals.
                break
        finally:
            path.write_text(original)
    runner.build()
    if failures:
        raise SystemExit('Controls did not fail at their own assertion: ' + ', '.join(failures))
    print('update switch negative controls PASS', flush=True)


if __name__ == '__main__':
    main()
