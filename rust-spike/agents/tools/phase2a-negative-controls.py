#!/usr/bin/env python3
"""Remove the runner credential loopback check in a disposable copy and require its test to fail."""
import os
import pathlib
import shutil
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]


def replace_body(source, name, replacement):
    start = source.index('pub fn ' + name)
    opening = source.index('{', start)
    level = 1
    end = opening + 1
    while level:
        level += (source[end] == '{') - (source[end] == '}')
        end += 1
    return source[:opening + 1] + '\n' + replacement + '\n' + source[end - 1:]


TEST = 'relay_credentials_refuse_non_loopback_addresses_before_launch'
CLAUDE_GUARD = 'if !is_loopback_relay_address(address) {'
OPENCODE_GUARD = 'if relayed && !is_loopback_relay_address(address) {'


def disable(source, guard):
    assert source.count(guard) == 1, 'expected one launch guard: ' + guard
    return source.replace(guard, 'if false {')


CONTROLS = {
    'loopback check': lambda s: replace_body(s, 'is_loopback_relay_address', 'true'),
    'Claude launch guard': lambda s: disable(s, CLAUDE_GUARD),
    'OpenCode launch guard': lambda s: disable(s, OPENCODE_GUARD),
}

with tempfile.TemporaryDirectory(prefix='moss-agents-negative-') as scratch:
    copy = pathlib.Path(scratch) / 'agents'
    shutil.copytree(ROOT, copy, ignore=shutil.ignore_patterns('target', '__pycache__'))
    credential = copy / 'src/credential.rs'
    original = credential.read_text()
    target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR') or ROOT / 'target')
    env = dict(os.environ, CARGO_TARGET_DIR=str(target / 'negative'))
    for label, mutate in CONTROLS.items():
        credential.write_text(mutate(original))
        result = subprocess.run(
            ['cargo', '+1.95.0', 'test', '--offline', '-j', '4', TEST],
            cwd=copy,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        failed = f'{TEST} ... FAILED' in result.stdout and 'panicked at' in result.stdout
        if result.returncode == 0 or not failed:
            raise RuntimeError(f'{label} removed, test did not fail:\n' + result.stdout[-3000:])
        print(f'NEGATIVE {label} removed: expected failure, exit {result.returncode}')
        for line in result.stdout.splitlines():
            if 'FAILED' in line or 'panicked' in line or 'test result:' in line:
                print(line[:250])
