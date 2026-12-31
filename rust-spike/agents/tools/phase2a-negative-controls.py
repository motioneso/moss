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


with tempfile.TemporaryDirectory(prefix='moss-agents-negative-') as scratch:
    copy = pathlib.Path(scratch) / 'agents'
    shutil.copytree(ROOT, copy, ignore=shutil.ignore_patterns('target', '__pycache__'))
    credential = copy / 'src/credential.rs'
    credential.write_text(
        replace_body(credential.read_text(), 'is_loopback_relay_address', 'true')
    )
    target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR') or ROOT / 'target')
    env = dict(os.environ, CARGO_TARGET_DIR=str(target / 'negative'))
    result = subprocess.run(
        ['cargo', '+1.95.0', 'test', '--offline', '-j', '4', 'relay_credentials_refuse_non_loopback_addresses_before_launch'],
        cwd=copy,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    expected = 'relay_credentials_refuse_non_loopback_addresses_before_launch'
    panicked = f"{expected}' " in result.stdout or f'{expected} ... FAILED' in result.stdout
    if result.returncode == 0 or not panicked or 'panicked at' not in result.stdout:
        raise RuntimeError('credential loopback guard did not fail for the expected reason:\n' + result.stdout[-3000:])
    print(f'NEGATIVE credential loopback check removed: expected failure, exit {result.returncode}')
    for line in result.stdout.splitlines():
        if 'FAILED' in line or 'panicked' in line or 'test result:' in line:
            print(line[:250])
