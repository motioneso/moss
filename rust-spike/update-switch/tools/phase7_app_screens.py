#!/usr/bin/env python3
"""phase7_app_screens: real desktop app screens in a real browser, against a real throwaway server.

Reuses the signed update fixture of the update proofs. Every dev instance runs the library code
the app runs. The only fixed value is the disk result in the on, off, unknown and unclaimed
instances, because a runner has no controlled disk encryption. No intercepted responses.
Disposable CI only. Generated values only; nothing private is printed.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import ssl
import subprocess
import sys
import tarfile
import traceback
import urllib.error
import urllib.request

from phase7_update_rollback import Rollback
from phase7_update_switch import REPO, EXE, build, command, expect, wait_until

DISK_MODES = ['real', 'on', 'off', 'unknown', 'unclaimed']
CASES = ['firstRun', 'disk', 'servers', 'serverPage', 'updateAvailable', 'updating', 'failed', 'recovery']
PAUSE_STEP = 'old-cluster-retained'


def build_screens():
    build()
    env = dict(os.environ, CARGO_BUILD_JOBS='1', CARGO_PROFILE_DEV_DEBUG='0', CARGO_INCREMENTAL='0')
    argv = ['cargo', '+1.95.0', 'build', '--locked', '--manifest-path', str(REPO / 'rust-spike/shell/Cargo.toml'),
            '-p', 'moss-app', '--example', 'app-screens-dev']
    print('COMMAND:', subprocess.list2cmdline(argv), flush=True)
    subprocess.run(argv, env=env, check=True)
    build_web()


def server_web():
    return Path(os.environ['CARGO_TARGET_DIR']) / 'app-screens-web'


def build_web():
    """The web app an installed server serves. Settings / Updates is one of its screens."""
    env = dict(os.environ, CARGO_BUILD_JOBS='1', CARGO_PROFILE_DEV_DEBUG='0', CARGO_INCREMENTAL='0')

    def run(*argv):
        argv = list(map(str, argv))
        print('COMMAND:', subprocess.list2cmdline(argv), flush=True)
        subprocess.run(argv, env=env, check=True)

    cargo = ['cargo', '+1.95.0', 'build', '--locked', '--manifest-path']
    run(*cargo, REPO / 'rust-spike/shell/Cargo.toml', '-p', 'moss-shell-ui', '--target', 'wasm32-unknown-unknown')
    run(*cargo, REPO / 'rust-spike/ui/bindgen/Cargo.toml')
    target, web = Path(os.environ['CARGO_TARGET_DIR']), server_web()
    shutil.rmtree(web, ignore_errors=True)
    run(target / f'debug/ui-bindgen{EXE}', target / 'wasm32-unknown-unknown/debug/moss-shell-ui.wasm', web, 'app')
    run(sys.executable, REPO / 'rust-spike/shell/assets/build-assets.py', web)
    run(sys.executable, REPO / 'rust-spike/module-ui/build-assets.py', web / 'module-shared')
    shutil.copy2(REPO / 'rust-spike/shell/assets/index.html', web / 'index.html')


class AppScreens(Rollback):
    def __init__(self, args):
        super().__init__(args)
        self.dev_children = []

    def close(self):
        for child in self.dev_children:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=30)
        super().close()

    def prepare(self):
        super().prepare()
        old = self.programs / 'versions/7.0.0'
        shutil.copy2(self.tool('moss-update'), old / ('moss-update' + EXE))
        # The updater reads this the same way an installed app does: names inside the program folder.
        (self.programs / 'update.json').write_text(json.dumps(
            dict(feed=self.feed_url, keyId='generated-ci', publicKey='trust.txt', feedCa='feed-ca.crt')))
        self.sync_trust()
        self.web = self.root / 'web'
        self.web.mkdir()
        command([sys.executable, REPO / 'rust-spike/shell/assets/build-assets.py', self.web])
        # The shared fixture serves a one-line stub page, and serverPage needs the real web app.
        shutil.copytree(server_web(), old / 'web', dirs_exist_ok=True)
        self.proof = Path(self.args.proof).resolve()
        self.trace = self.root / 'app-screens.trace'
        self.pause_file = self.root / 'app-screens.pause'
        self.start_dev_instances(old)

    def sync_trust(self):
        for name in ('trust.txt', 'feed-ca.crt'):
            shutil.copy2(self.root / name, self.programs / name)

    def start_dev_instances(self, old):
        self.origins = {}
        modes = [(mode, mode, {}) for mode in DISK_MODES]
        modes.append(('paused', 'real', dict(MOSS_UPDATE_PAUSE_STEP=PAUSE_STEP, MOSS_UPDATE_PAUSE_FILE=str(self.pause_file))))
        context = ssl._create_unverified_context()  # Generated local dev servers only.
        for index, (name, disk, extra) in enumerate(modes):
            port = self.args.dev_port + index
            data = self.root / ('dev-' + name)
            data.mkdir()
            argv = [self.bin / 'examples' / ('app-screens-dev' + EXE), data, old, self.instance, self.web, port, self.trace, disk]
            # Not self.spawn: a reset stops every tracked child, and these keep running across cases.
            log = open(self.root / f'dev-{name}.log', 'wb')
            self.log_handles.append(log)
            child = subprocess.Popen(list(map(str, argv)), env=dict(os.environ, **extra),
                                     stdin=subprocess.DEVNULL, stdout=log, stderr=log)
            self.dev_children.append(child)
            origin = f'https://127.0.0.1:{port}'

            def ready(origin=origin):
                try:
                    with urllib.request.urlopen(origin + '/', context=context, timeout=2) as reply:
                        return reply.status == 200
                except (OSError, urllib.error.HTTPError):
                    return False
            wait_until(ready, f'{name} dev instance ready', child, 300)
            self.origins[name] = origin

    def reset(self):
        super().reset()
        (self.programs / 'update-check.json').unlink(missing_ok=True)
        (self.programs / 'update-plan.json').unlink(missing_ok=True)
        self.trace.unlink(missing_ok=True)
        self.pause_file.unlink(missing_ok=True)

    def browse(self, case):
        config = dict(
            origins=self.origins, case=case, proof=str(self.proof), trace=str(self.trace),
            versions=dict(old='7.0.0', next='7.1.0'), pause=str(self.pause_file), pauseStep=PAUSE_STEP,
            server=dict(origin=self.origin, email=self.account['email'], password=self.account['password']))
        done = subprocess.run(['node', str(REPO / 'rust-spike/update-switch/tools/app-screens-browser.mjs')],
                              input=json.dumps(config), text=True, capture_output=True, timeout=1800, cwd=REPO)
        print(done.stdout.strip()[-400:], flush=True)
        if done.returncode:
            # The driver prints assertion text only; cut it short in case a page echoes a value.
            print(done.stderr[:1500].replace(self.account['password'], '[generated]'), file=sys.stderr, flush=True)
            self.diagnose_check()
            raise AssertionError(f'browser case {case}')
        expect(True, f'browser case {case} passed')

    def diagnose_check(self):
        """Runs the updater's check by hand. Its stderr holds fixed public codes only."""
        plan = self.programs / 'update-plan.json'
        if not plan.exists():
            return
        done = subprocess.run([str(self.programs / 'versions/7.0.0' / ('moss-update' + EXE)), 'check', str(plan)],
                              capture_output=True, text=True, timeout=120)
        print('DIAGNOSTIC check exit', done.returncode, 'stdout', done.stdout[:200], 'stderr', done.stderr[:300], flush=True)

    def failing_feed(self):
        """Publishes the same release with a migration that fails, the way part 9 does."""
        package = self.feed_root / '7.1.0.tar'
        failing = self.feed_root / 'failing-7.1.0.tar'
        source = self.root / 'release.json'
        candidate = self.root / 'failing-build'
        candidate.mkdir()
        with tarfile.open(package) as archive:
            archive.extractall(candidate, filter='data')
        (candidate / 'schema/packages/settings/sql/9998_phase7_update_proof.sql').write_text(
            'SELECT 1 / 0; -- deliberately failing N+1 migration\n')
        with tarfile.open(failing, 'w') as archive:
            for file in sorted(candidate.rglob('*')):
                if file.is_file():
                    archive.add(file, arcname=file.relative_to(candidate), recursive=False)
        inputs = json.loads(source.read_text())
        inputs[0].update(file=str(failing), url=self.feed_url + '/failing-7.1.0.tar')
        failed_source = self.root / 'failing-release.json'
        failed_source.write_text(json.dumps(inputs))
        output = self.root / 'failed-signed'
        command([self.tool('moss-app-update'), 'release', failed_source, output, '1'])
        shutil.rmtree(candidate)
        return output

    def run_case(self, case):
        self.reset()
        self.browse(case)

    def run_failed(self):
        saved = {n: (self.feed_root / n).read_bytes() for n in ['index.json', 'index.json.sig']}
        trust = (self.root / 'trust.txt').read_bytes()
        output = self.failing_feed()
        self.reset()
        try:
            for name in saved:
                shutil.copy2(output / name, self.feed_root / name)
            shutil.copy2(output / 'public-key.txt', self.root / 'trust.txt')
            self.sync_trust()
            self.browse('failed')
        finally:
            for name, value in saved.items():
                (self.feed_root / name).write_bytes(value)
            (self.root / 'trust.txt').write_bytes(trust)
            self.sync_trust()

    def run(self):
        self.prepare()
        chosen = CASES if self.args.case == 'all' else [self.args.case]
        broken = []
        for case in chosen:
            # Every case runs even after one fails, so a single CI run shows all of them.
            try:
                self.run_failed() if case == 'failed' else self.run_case(case)
            except AssertionError:
                broken.append(case)
        expect(not broken, 'every browser case passed' + (' (failed: ' + ', '.join(broken) + ')' if broken else ''))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scratch', type=Path, required=True)
    parser.add_argument('--postgres', type=Path, default=os.environ.get('PHASE7_BACKUP_POSTGRES'))
    parser.add_argument('--bin', type=Path, default=Path(os.environ.get('CARGO_TARGET_DIR', '')) / 'debug')
    parser.add_argument('--proof', type=Path, default=None)
    parser.add_argument('--port', type=int, default=5196)
    parser.add_argument('--peer-port', type=int, default=5198)
    parser.add_argument('--feed-port', type=int, default=5197)
    parser.add_argument('--action-port', type=int, default=5199)
    parser.add_argument('--dev-port', type=int, default=5200, help='first of seven consecutive ports')
    parser.add_argument('--resume-deadline', type=int, default=900)
    parser.add_argument('--case', choices=['all', *CASES], default='all')
    parser.add_argument('--no-build', action='store_true')
    args = parser.parse_args()
    if args.proof is None:
        args.proof = args.scratch.resolve().parent / (args.scratch.name + '-screenshots')
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'Disposable CI only'
    assert os.environ.get('RUSTUP_HOME'), 'Set RUSTUP_HOME explicitly'
    assert args.postgres and args.postgres.is_dir(), 'Supply the pinned --postgres bundle'
    if not args.no_build:
        build_screens()
    runner = None
    try:
        runner = AppScreens(args)
        runner.run()
        print('phase7_app_screens PASS', flush=True)
    except Exception as error:
        # Fixed assertion labels only; arbitrary exceptions may contain fixture credentials.
        label = str(error) if type(error) is AssertionError else type(error).__name__
        print('phase7_app_screens FAIL:', label, flush=True)
        for frame in traceback.extract_tb(error.__traceback__):
            name = Path(frame.filename).name
            if name in {'phase7_app_screens.py', 'phase7_update_rollback.py', 'phase7_update_switch.py'}:
                print(f'AT: {name}:{frame.lineno} in {frame.name}', flush=True)
        raise SystemExit(1) from None
    finally:
        if runner is not None:
            runner.close()


if __name__ == '__main__':
    main()
