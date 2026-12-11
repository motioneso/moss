"""macOS guest driver for the parity runner (phase 8 part 6c). Runs on a clean macOS machine.

all    installs the package, creates the test instance, moves its keys into the login Keychain,
       starts the login service, drives the shared core and writes one results file.
setup  and run do the two halves on their own.

Same rows and same results file as guest_linux. The row logic lives in parity_core, and run()
is guest_linux.run with the Mac instance folder, so nothing about the rows can drift.
Standard library only: a clean Mac has nothing else.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_linux  # noqa: E402

HOME = Path.home()
APP = Path('/Applications/Moss.app')
PROGRAMS = APP / 'Contents/Resources/programs'
FOLDER = HOME / 'Library/Application Support/Moss/servers/default'
PORT = '5199'
KEYCHAIN_NAME = 'moss-instance-default'
# Same private files the Linux guest keeps beside the results.
PRIVATE = ('.moss-parity-words', '.moss-parity-account', 'results.json', 'backup-id')


def sh(*cmd, check=True, timeout=900, stdin=None):
    return subprocess.run([str(c) for c in cmd], check=check, timeout=timeout, input=stdin, text=True,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def program_dir(programs=PROGRAMS):
    """The staged program folder the bundle's selector names."""
    version = (programs / 'current').read_text().strip()
    return programs / 'versions' / version


def find_inputs(folder):
    """The disk image and the fixture inside one folder. Fails with a plain message."""
    folder = Path(folder)
    dmgs = sorted(folder.glob('Moss-*.dmg'))
    fixture = folder / 'instance-fixture'
    if len(dmgs) != 1:
        raise SystemExit(f'Expected exactly one Moss-*.dmg in {folder}, found {len(dmgs)}.')
    if not fixture.is_file():
        raise SystemExit(f'No instance-fixture in {folder}.')
    return dmgs[0], fixture


def strip_quarantine(*paths):
    """The first-open warning was checked in phase 7. Terminal cannot answer it, so the marks go."""
    for p in paths:
        sh('xattr', '-dr', 'com.apple.quarantine', p, check=False)


def install_package(dmg, mount=None):
    """Mount the disk image and copy Moss.app to Applications, as the drag install does."""
    mount = mount or tempfile.mkdtemp(prefix='moss-parity-mount-')
    sh('hdiutil', 'attach', '-nobrowse', '-readonly', '-mountpoint', mount, dmg)
    try:
        sh('ditto', Path(mount) / 'Moss.app', APP)
    finally:
        sh('hdiutil', 'detach', mount, check=False)
    strip_quarantine(APP)


def reset():
    """Back to a fresh install: stop the login service, drop the instance, its Keychain entry and the app."""
    try:
        sh(program_dir() / 'moss-launcher', 'service-stop', FOLDER, check=False)
        sh(program_dir() / 'moss-launcher', 'service-remove', FOLDER, check=False)
    except (OSError, subprocess.SubprocessError):
        pass
    # A login file left behind after the app is gone would start a dead service.
    for plist in (HOME / 'Library/LaunchAgents').glob('moss-server-*.plist'):
        plist.unlink(missing_ok=True)
    sh('security', 'delete-generic-password', '-s', KEYCHAIN_NAME, '-a', KEYCHAIN_NAME, check=False)
    sh('rm', '-rf', FOLDER, APP, *[HOME / n for n in PRIVATE])


def migrate_keys(program):
    """Moves the plain credentials into the Keychain. The words stay in a mode 600 file."""
    old = os.umask(0o077)
    try:
        out = sh(program / 'moss-server', 'migrate-keys', '--instance', FOLDER, stdin='SAVED\n').stdout
    finally:
        os.umask(old)
    words = HOME / '.moss-parity-words'
    words.write_text(out.splitlines()[1].strip() + '\n')
    words.chmod(0o600)


def setup(args):
    dmg, fixture = find_inputs(args.inputs)
    strip_quarantine(args.inputs)
    # A CI download zip drops the execute bit.
    fixture.chmod(0o755)
    reset()
    install_package(dmg)
    program = program_dir()
    FOLDER.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    sh(fixture, program, FOLDER, PORT)
    migrate_keys(program)
    sh(program / 'moss-launcher', 'service-start', FOLDER)
    end = time.monotonic() + 240
    while not (FOLDER / 'running.json').is_file():
        assert time.monotonic() < end, 'server never wrote running.json'
        time.sleep(2)
    print('setup done')


def run(args):
    return guest_linux.run(args, folder=FOLDER)


def run_all(args):
    setup(args)
    return run(args)


def parser():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    spec = {'all': ('inputs', 'out'), 'setup': ('inputs',), 'run': ('out',)}
    for name, needs in spec.items():
        p = sub.add_parser(name)
        if 'inputs' in needs:
            p.add_argument('--inputs', required=True, help='folder holding Moss-*.dmg and instance-fixture')
        if 'out' in needs:
            p.add_argument('--out', required=True)
            p.set_defaults(model_url=None, negative=None)
    return ap


if __name__ == '__main__':
    a = parser().parse_args()
    sys.exit({'all': run_all, 'setup': lambda x: setup(x) or 0, 'run': run}[a.cmd](a))
