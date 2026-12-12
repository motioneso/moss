#!/usr/bin/env python3
"""Copy the release stage for a separate fixture package; preserve release bytes.

ci-debug.ps1 builds the MSVC debug server with fixture-web first. No release
program, stage, output name, or installer script is overwritten here.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location('windows_build', HERE / 'build.py')
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)


def sha256(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def prepare(work, server):
    """Clone a validated stage and update only the copied server's inventory entry."""
    source, target = work / 'staged', work / 'debug-staged'
    manifest = BUILD.validate(source)
    if sha256(server) == manifest['files']['moss-server.exe']:
        raise ValueError('The fixture server must differ from the release server')
    shutil.copytree(source, target)
    shutil.copy2(server, target / 'moss-server.exe')
    manifest['files']['moss-server.exe'] = sha256(target / 'moss-server.exe')
    (target / 'install-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    BUILD.validate(target)
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--version', required=True)
    args = parser.parse_args()
    work = args.work.resolve()
    release = work / 'out' / f'Moss-{args.version}-setup.exe'
    before = sha256(release)
    server = Path(os.environ['CARGO_TARGET_DIR']) / 'debug/moss-server.exe'
    stage = prepare(work, server)
    subprocess.run([sys.executable, '-I', str(HERE / 'runtime_imports.py'), str(stage)], check=True)
    out = work / 'debug-out'
    subprocess.run([sys.executable, str(HERE / 'build.py'), '--staged', str(stage),
                    '--version', args.version + '-debug', '--out', str(out)], check=True)
    after = sha256(release)
    if after != before:
        raise ValueError('Debug packaging changed the release installer')
    record = {
        'commit': os.environ['GITHUB_SHA'],
        'releaseRunId': os.environ['GITHUB_RUN_ID'],
        'debugRunId': os.environ['GITHUB_RUN_ID'],
        'target': 'x86_64-pc-windows-msvc',
        'profile': 'dev', 'features': ['fixture-web'],
        'releaseSha256Before': before, 'releaseSha256After': after,
        'debugSha256': sha256(out / f'Moss-{args.version}-debug-setup.exe'),
        'releaseServerSha256': sha256(work / 'staged/moss-server.exe'),
        'debugServerSha256': sha256(server),
    }
    (out / 'paired-build.json').write_text(json.dumps(record, indent=2) + '\n')


if __name__ == '__main__':
    main()
