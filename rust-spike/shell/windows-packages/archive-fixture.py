"""Transport a verified debug installer payload without running its installer on the test VM.

Runs on the existing Windows packaging runner. This is fixture evidence only: the
archive never qualifies installation, shortcuts, service registration or uninstall.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
import zipfile

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location('debug_package', HERE / 'debug-package.py')
DEBUG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DEBUG)
VERSION = '7.0.0-debug'


def verify_pair(release, fixtures, commit, run_id):
    pair = json.loads((fixtures / 'paired-build.json').read_text())
    if not re.fullmatch(r'[0-9a-f]{40}', commit) or not run_id.isdecimal():
        raise ValueError('Expected a source commit and packaging run ID')
    expected = {'commit': commit, 'releaseRunId': run_id, 'debugRunId': run_id,
                'target': 'x86_64-pc-windows-msvc', 'profile': 'dev', 'features': ['fixture-web']}
    if any(pair.get(key) != value for key, value in expected.items()):
        raise ValueError('Fixture provenance does not match its source run')
    release_hash = DEBUG.sha256(release / 'Moss-7.0.0-setup.exe')
    if not (release_hash == pair['releaseSha256Before'] == pair['releaseSha256After']):
        raise ValueError('Release installer changed')
    if DEBUG.sha256(fixtures / f'Moss-{VERSION}-setup.exe') != pair['debugSha256']:
        raise ValueError('Debug installer changed')
    return pair


def archive_payload(root, pair, out):
    if (root / 'current').read_text().strip() != VERSION:
        raise ValueError('Expected the separate debug version')
    stage = root / 'versions' / VERSION
    manifest = DEBUG.BUILD.validate(stage)
    if DEBUG.sha256(stage / 'moss-server.exe') != pair['debugServerSha256']:
        raise ValueError('Installed debug server changed')
    # Include only the package layout, never machine-specific uninstaller records.
    members = [Path('current'), Path('package.json'), Path('uninstall-cleanup.ps1')]
    libraries = [Path(name) for name in manifest['files'] if '/' not in name and name.lower().endswith('.dll')]
    for name in [Path('moss-launcher.exe'), *libraries]:
        if DEBUG.sha256(root / name) != manifest['files'][name.as_posix()]:
            raise ValueError('Stable launcher or runtime library changed')
        members.append(name)
    members.extend(Path('versions') / VERSION / name for name in manifest['files'])
    members.append(Path('versions') / VERSION / 'install-manifest.json')
    out.mkdir(parents=True, exist_ok=True)
    archive = out / f'Moss-{VERSION}-fixtures.zip'
    with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED) as zipped:
        for name in members:
            zipped.write(root / name, name.as_posix())
    return archive, len(manifest['files'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('release', 'fixtures', 'root', 'out'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--expected-commit', required=True)
    parser.add_argument('--source-run', required=True)
    args = parser.parse_args()
    pair = verify_pair(args.release, args.fixtures, args.expected_commit, args.source_run)
    if args.root.exists():
        raise ValueError('Extraction requires a fresh runner-owned folder')
    log = args.root.with_suffix('.install.log')
    subprocess.run([str((args.fixtures / f'Moss-{VERSION}-setup.exe').resolve()),
                    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-',
                    '/DIR=' + str(args.root.resolve()), '/LOG=' + str(log.resolve())],
                   check=True, timeout=240)
    deadline = time.monotonic() + 240
    while not (log.is_file() and 'Installation process succeeded' in log.read_text(errors='replace')):
        if time.monotonic() >= deadline:
            raise TimeoutError('The runner installer never recorded successful completion')
        time.sleep(2)
    archive, count = archive_payload(args.root, pair, args.out)
    verify_pair(args.release, args.fixtures, args.expected_commit, args.source_run)
    shutil.copyfile(args.fixtures / 'paired-build.json', args.out / 'paired-build.json')
    record = {'sourceCommit': pair['commit'], 'sourceRunId': args.source_run,
              'archiveCommit': os.environ['GITHUB_SHA'], 'archiveRunId': os.environ['GITHUB_RUN_ID'],
              'releaseSha256': pair['releaseSha256After'], 'debugSha256': pair['debugSha256'],
              'debugServerSha256': pair['debugServerSha256'], 'validatedFiles': count,
              'archiveSha256': DEBUG.sha256(archive), 'installerOnTestVmQualified': False}
    (args.out / 'archive-build.json').write_text(json.dumps(record, indent=2) + '\n')
    print(json.dumps(record))


if __name__ == '__main__':
    main()
