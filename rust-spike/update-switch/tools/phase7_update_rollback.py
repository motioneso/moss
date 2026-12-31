#!/usr/bin/env python3
"""Native rollback and crash proof, reusing part 8's signed builds and real servers.

Disposable CI only. No screenshots, production database, real keys or user data.
"""
import argparse
import contextlib
import copy
import http.server
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tarfile
import threading
import time
import traceback
import urllib.error
import urllib.request

from phase7_update_switch import Runner, build, command, expect, wait_until, EXE


class Rollback(Runner):
    def setup_peers(self, old):
        # Exhaust every boundary with a single member; the switch gate still proves the cohort.
        pass

    def preflight_controls(self, plan, schema):
        pass

    def prepare(self):
        self.old, self.plan, pause, self.before, self.account, self.planted, _ = self.setup()
        plan = json.loads(self.plan.read_text())
        del plan['pauseAfterSnapshot']
        self.plan.write_text(json.dumps(plan))
        # The trial reads the module list only for a server with an owner. The module loader
        # records the owner a little after sign-up, so wait for that before stopping the server.
        def owner_recorded():
            try:
                return bool(json.loads((self.instance / 'modules.json').read_text()).get('admin_user_id'))
            except ValueError:
                return False
        wait_until(owner_recorded, 'the module list has an owner for the trial to read as', self.server)
        self.install_module()
        self.stop_live()
        self.baseline = self.root / 'baseline'
        self.copy_fixture(self.instance, self.baseline)
        self.saved_cookies = copy.deepcopy(list(self.cookies))

    def module_data(self):
        return Path(json.loads((self.instance / 'modules.json').read_text())['data'])

    def install_module(self):
        # Every trial in this proof then reads a module list and loads a module.
        registry = self.root / 'registry'
        signer = self.args.bin / 'examples' / ('signed_registry' + EXE)
        key = subprocess.check_output([signer, registry], text=True).strip()
        programs = self.programs / 'versions/7.0.0'
        # The server hands its installer the same one-run login. It is never printed or filed.
        urls = subprocess.check_output([programs / ('moss-db' + EXE), 'credentials', '--module-install',
                                        '--root', self.instance / 'database'])
        command([programs / ('moss-server' + EXE), 'install-module', '--instance', self.instance,
                 '--registry-id', 'sample-registry', '--registry-folder', registry, '--root-key', key,
                 '--first-party-key', key, '--approve', 'sample.counter'],
                env=dict(os.environ, MOSS_INSTALL_DATABASE_URL=json.loads(urls)['install_url']))

    def copy_fixture(self, source, target):
        if os.name == 'nt':
            command([self.tool('update-probe'), 'copy-fixture', source, target])
        else:
            shutil.copytree(source, target)

    @staticmethod
    def remove_fixture(folder):
        # Python 3.12 raises if a runtime cleanup removes an enumerated child first.
        # Match 3.13's missing-child behavior, but keep every other error visible.
        def missing_child(_operation, name, error):
            if not isinstance(error, FileNotFoundError) or Path(name) == folder:
                raise error
        shutil.rmtree(folder, onexc=missing_child)

    def stop_live(self):
        expect(self.stop_fixture(), 'fixture servers and databases stop')
        for child in self.children:
            # Do not kill a login action while its database-stop child is still finishing:
            # that would release service.lock before the child has finished writing files.
            if child.poll() is None and child.args[1:2] == ['service-run']:
                child.wait(timeout=210)
            if child.poll() is None:
                child.kill()
            child.wait(timeout=30)
        # stop_fixture also catches the restore drill's unsupervised Postgres on Unix.
        for folder in [self.instance, *self.root.glob('update-*/staged/*/*'), *self.root.glob('update-*/retained/*/*')]:
            if (folder / 'database/db/PG_VERSION').exists():
                command([self.tool('update-probe'), 'clean', folder])

    def reset(self):
        self.stop_live()
        self.remove_fixture(self.instance)
        self.copy_fixture(self.baseline, self.instance)
        (self.instance / 'service-stopped').unlink(missing_ok=True)
        for folder in self.root.glob('update-*'):
            self.remove_fixture(folder)
        for name in ['current.next', 'update-pending.json', 'update-seen.json']:
            (self.programs / name).unlink(missing_ok=True)
        next_program = self.programs / 'versions/7.1.0'
        if next_program.exists():
            self.remove_fixture(next_program)
        (self.programs / 'current').write_text('7.0.0')
        self.cookies.clear()
        for cookie in copy.deepcopy(self.saved_cookies):
            self.cookies.set_cookie(cookie)
        self.server = self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', self.instance])
        wait_until(lambda: (self.instance / 'running.json').exists(), 'N restarted', self.server)
        expect(self.auth('/api/me') == self.before, 'original account and session are intact')

    def at_barrier(self, step):
        try:
            marker = json.loads(self.pause.read_text())
            return marker.get('step') == step and isinstance(marker.get('pid'), int)
        except (OSError, ValueError):
            return False

    def begin(self, step):
        self.pause = self.root / 'boundary.pause'
        self.pause.unlink(missing_ok=True)
        env = dict(os.environ, MOSS_UPDATE_PAUSE_STEP=step, MOSS_UPDATE_PAUSE_FILE=str(self.pause))
        self.updater = self.spawn([self.tool('moss-update'), 'apply', self.plan], env=env)
        wait_until(lambda: self.at_barrier(step), 'update reached ' + step, self.updater, 900)
        journals = list(self.root.glob('update-*/journal.jsonl'))
        expect(len(journals) == 1, 'one journal drives recovery')
        self.journal = journals[0]
        expect(json.loads(self.pause.read_text())['step'] == step, 'kill barrier is the requested durable boundary')

    def kill_updater(self):
        self.updater.kill()
        self.updater.wait(timeout=30)
        self.pause.unlink(missing_ok=True)

    def restart(self, expected_version=None):
        # Replay must happen through the real stable login launcher, even when the instance
        # path is temporarily missing. No test calls the replay implementation directly.
        self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', self.instance])
        wait_until(lambda: not (self.programs / 'update-pending.json').exists()
                   and (self.instance / 'running.json').exists(), 'startup replays the pending journal', seconds=self.args.resume_deadline)
        selected = (self.programs / 'current').read_text().strip()
        if expected_version:
            expect(selected == expected_version, 'startup selects the safe generation')
        expect(self.auth('/api/me') == self.before, 'original account survives recovery')
        probe = 'verify-old' if selected == '7.0.0' else 'verify'
        command([self.tool('update-probe'), probe, self.instance, self.planted['sha256'], self.marker])
        expect(True, 'planted row and attachment survive recovery')
        return selected

    def crash_live(self):
        # Kill only PIDs from this disposable instance. Leave stale records exactly as a crash
        # does; startup must use the locks instead of waiting forever for their removal.
        pids = [json.loads((self.instance / 'running.json').read_text())['pid']]
        service_pid = self.instance / 'service.pid'
        if service_pid.exists():
            pids.append(int(service_pid.read_text()))
        status = json.loads(command([self.tool('moss-db'), 'status', '--root', self.instance / 'database']))
        if status.get('supervisor_pid'):
            pids.append(status['supervisor_pid'])
        for pid in pids:
            try:
                os.kill(pid, signal.SIGTERM if os.name == 'nt' else signal.SIGKILL)
            except ProcessLookupError:
                pass
        time.sleep(.25)

    @contextlib.contextmanager
    def replaced_release(self, change):
        """Signs 7.1.0 again after `change` edits its files, then puts the good feed back."""
        package = self.feed_root / '7.1.0.tar'
        replaced = self.feed_root / 'replaced-7.1.0.tar'
        source = self.root / 'release.json'
        original_source = source.read_bytes()
        signed = {n: (self.feed_root / n).read_bytes() for n in ['index.json', 'index.json.sig']}
        trust = (self.root / 'trust.txt').read_bytes()
        candidate = self.root / 'replaced-build'
        output = self.root / 'replaced-signed'
        try:
            candidate.mkdir()
            with tarfile.open(package) as archive:
                archive.extractall(candidate, filter='data')
            change(candidate)
            # Keep published archives in place: Windows can refuse renaming an open file.
            with tarfile.open(replaced, 'w') as archive:
                for file in sorted(candidate.rglob('*')):
                    if file.is_file():
                        archive.add(file, arcname=file.relative_to(candidate), recursive=False)
            inputs = json.loads(original_source)
            inputs[0].update(file=str(replaced), url=self.feed_url + '/replaced-7.1.0.tar')
            source.write_text(json.dumps(inputs))
            command([self.tool('moss-app-update'), 'release', source, output, '1'])
            for name in ['index.json', 'index.json.sig']:
                shutil.copy2(output / name, self.feed_root / name)
            shutil.copy2(output / 'public-key.txt', self.root / 'trust.txt')
            yield
        finally:
            source.write_bytes(original_source)
            for name, value in signed.items():
                (self.feed_root / name).write_bytes(value)
            (self.root / 'trust.txt').write_bytes(trust)
            shutil.rmtree(candidate, ignore_errors=True)
            shutil.rmtree(output, ignore_errors=True)

    def apply_update(self):
        self.updater = self.spawn([self.tool('moss-update'), 'apply', self.plan])
        return self.updater

    def selected(self):
        return (self.programs / 'current').read_text().strip()

    def refused_steps(self):
        expect('app_update_failed_rolled_back' in Path(self.updater.moss_log).read_text(),
               'the failed update reports that the previous version is running')
        self.journal = next(self.root.glob('update-*/journal.jsonl'))
        return [r['step'] for r in self.records()]

    def migration_failure(self):
        self.reset()
        def fail(build):
            migration = build / 'schema/packages/settings/sql/9998_phase7_update_proof.sql'
            migration.write_text('SELECT 1 / 0; -- deliberately failing N+1 migration\n')
        with self.replaced_release(fail):
            expect(self.apply_update().wait(timeout=900) == 1, 'deliberately failing signed migration is refused')
            steps = self.refused_steps()
            expect('migrate-intent' in steps and 'migrated' not in steps and 'rolled-back' in steps,
                   'migration failure automatically restores the original generation')
            self.restart('7.0.0')
            expect(not (self.instance / 'update-fenced').exists(), 'rolled back N accepts work again')

    def refused_build(self, file, refused):
        self.reset()
        command([self.tool('backup-fixture'), 'write', '--instance', self.instance, '--name', 'accepted', '--hold-ms', '0'])
        # Migration and database checks pass without this file.
        with self.replaced_release(lambda build: (build / file).unlink()):
            updater = self.apply_update()
            wait_until(lambda: updater.poll() is not None or self.selected() == '7.1.0',
                       'the broken build is decided', seconds=900)
            expect(self.selected() == '7.0.0', refused)
            expect(updater.wait(timeout=600) == 1, 'the broken build is refused')
            steps = self.refused_steps()
            expect('checked' in steps and 'trial-intent' in steps and 'trial-passed' not in steps
                   and 'program-selected' not in steps and 'rolled-back' in steps,
                   'the trial start stops the update before the switch')
        self.restart('7.0.0')
        command([self.tool('update-probe'), 'verify-accepted', self.instance])
        expect(True, 'the last write survives the refused build')

    def trial_broken_build(self):
        # The server refuses to start without its sign-in page.
        self.refused_build('web/index.html', 'a build that cannot start never goes live')

    def trial_missing_page_file(self):
        # The server starts, and only the trial's look at the sign-in page finds the gap.
        self.refused_build('web/app.css', 'a build missing a page file never goes live')
        expect('the trial start failed: app_files' in Path(self.updater.moss_log).read_text(),
               'the refusal names the missing app files')

    def trial_broken_module(self):
        self.reset()
        data = self.module_data()
        # Damage the module only after the running server has loaded it.
        wait_until(lambda: any((data / 'compiled-code').glob('*')), 'N loaded the module', self.server)
        for blob in (data / 'modules/blobs/sha256').iterdir():
            blob.write_bytes(b'damaged')
        updater = self.apply_update()
        wait_until(lambda: updater.poll() is not None or self.selected() == '7.1.0',
                   'the damaged module is decided', seconds=900)
        expect(self.selected() == '7.0.0', 'a module the new version cannot load keeps the old version')
        expect(updater.wait(timeout=600) == 1, 'the update with a damaged module is refused')
        steps = self.refused_steps()
        expect('trial-intent' not in steps, 'a damaged module is refused before the timed start')
        expect('checked' in steps and 'program-selected' not in steps and 'rolled-back' in steps,
               'the module build stops the update before the switch')
        expect('the trial start failed: modules' in Path(self.updater.moss_log).read_text(),
               'the refusal names the modules')
        self.restart('7.0.0')

    def trial_slow_build(self):
        self.reset()
        self.begin('modules-building')
        time.sleep(75)
        expect(self.updater.poll() is None and self.records()[-1]['step'] == 'checked',
               'a slow module build is not cut off at 60 seconds')
        self.pause.unlink()
        expect(self.updater.wait(timeout=600) == 0 and self.selected() == '7.1.0',
               'the update goes on after a slow module build')

    def trial_hang(self):
        self.reset()
        self.begin('trial-running')
        started = self.journal.stat().st_mtime  # The last record is trial-intent.
        expect(self.records()[-1]['step'] == 'trial-intent', 'the trial is running')
        wait_until(lambda: any(r['step'] == 'rollback-intent' for r in self.records()),
                   'the hung trial is given up', seconds=300)
        elapsed = time.time() - started
        print(f'TRIAL LIMIT: given up after {elapsed:.1f} seconds', flush=True)
        expect(55 <= elapsed <= 80, 'a hung trial stops at 60 seconds')
        self.pause.unlink(missing_ok=True)
        expect(self.updater.wait(timeout=600) == 1, 'the hung trial is refused')
        steps = self.refused_steps()
        expect('trial-passed' not in steps and 'program-selected' not in steps, 'a hung build never goes live')
        self.restart('7.0.0')

    def trial_safety(self):
        self.reset()
        expect(self.apply_update().wait(timeout=900) == 0,
               'a write during the trial is refused, so a good build goes live')
        self.journal = next(self.root.glob('update-*/journal.jsonl'))
        expect('trial-passed' in [r['step'] for r in self.records()], 'the journal records the passed trial')
        wait_until(lambda: (self.instance / 'running.json').exists(), 'N+1 started', seconds=600)
        server = self.programs / 'versions/7.1.0' / ('moss-server' + EXE)
        done = subprocess.run([server, 'trial', '--instance', self.instance],
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=180)
        print('UNFENCED TRIAL:', done.returncode, done.stdout.strip()[-80:], flush=True)
        expect(done.returncode != 0 and 'moss-trial failed not_fenced' in done.stdout.splitlines(),
               'the trial refuses a folder that is not fenced')

    def trial_quiet(self):
        self.reset()
        self.begin('trial-running')
        staged = next(self.root.glob('update-*/staged/*/*'))
        time.sleep(5)  # Longer than the job runner's two-second poll.
        expect(not (staged / 'running.json').exists() and not (self.instance / 'running.json').exists(),
               'no running record exists during the trial')
        workers = int(command([self.tool('update-probe'), 'worker-connections', staged]))
        expect(workers == 0, 'no job runs during the trial')
        self.pause.unlink()
        expect(self.updater.wait(timeout=900) == 0, 'the released trial passes')

    def accepted_write(self):
        self.reset()
        self.begin('consumers-started')
        expect((self.programs / 'current').read_text() == '7.1.0', 'N+1 is active before the accepted write')
        # A real authenticated server write, acknowledged by HTTP, revokes the original session.
        revoked = copy.deepcopy(list(self.cookies))
        expect(self.auth('/api/auth/sign-out', {}) == {'success': True}, 'N+1 acknowledges session revocation')
        # Also accept a consistent file/database write through the native writer fence protocol.
        command([self.tool('backup-fixture'), 'write', '--instance', self.instance, '--name', 'accepted', '--hold-ms', '0'])
        self.kill_updater()
        self.crash_live()
        self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', self.instance])
        def settled():
            return not (self.programs / 'update-pending.json').exists() and (self.instance / 'running.json').exists()
        wait_until(settled, 'activated startup preserves the selected branch', seconds=900)
        # Even a recovery stop is forbidden from changing the selector to N. This runner's
        # healthy fixture requires the stronger outcome: new service and acknowledged writes.
        expect((self.programs / 'current').read_text() == '7.1.0', 'accepted write never falls back to N')
        command([self.tool('update-probe'), 'verify-accepted', self.instance])
        expect(True, 'acknowledged file and database write survive the crash')
        self.cookies.clear()
        for cookie in revoked:
            self.cookies.set_cookie(cookie)
        request = urllib.request.Request(self.origin + '/api/me')
        try:
            with self.opener.open(request, timeout=60) as response:
                status = response.status
        except urllib.error.HTTPError as error:
            status = error.code
        expect(status == 401, 'acknowledged session revocation survives the crash')

    def recovery_stop(self):
        self.reset()
        self.begin('consumers-started')
        command([self.tool('backup-fixture'), 'write', '--instance', self.instance, '--name', 'accepted', '--hold-ms', '0'])
        self.kill_updater()
        self.crash_live()
        server = self.programs / 'versions/7.1.0' / ('moss-server' + EXE)
        kept = self.root / ('server-kept' + EXE)
        server.rename(kept)
        try:
            launcher = self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', self.instance])
            expect(launcher.wait(timeout=600) == 1, 'unstartable activated version reports recovery needed')
            expect((self.programs / 'current').read_text() == '7.1.0'
                   and (self.programs / 'update-pending.json').exists()
                   and len(list(self.root.glob('update-*/retained/*/instance/database/db/PG_VERSION'))) == 1
                   and (self.instance / 'vault/notes/accepted.txt').exists(),
                   'recovery stop keeps both clusters and the acknowledged write on N+1')
        finally:
            kept.rename(server)
        self.restart('7.1.0')
        command([self.tool('update-probe'), 'verify-accepted', self.instance])

    def outbound(self):
        self.reset()
        self.begin('consumers-started')
        hits = []
        reached, release = threading.Event(), threading.Event()
        class Canary(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                hits.append(self.path)
                reached.set()
                release.wait(120)
                self.send_response(200)
                self.end_headers()
            def log_message(self, *args):
                pass
        canary = http.server.ThreadingHTTPServer(('127.0.0.1', self.args.action_port), Canary)
        threading.Thread(target=canary.serve_forever, daemon=True).start()
        try:
            endpoint = f'127.0.0.1:{self.args.action_port}'
            worker = self.spawn([self.tool('update-probe'), 'outbound', self.instance, endpoint])
            expect(reached.wait(60), 'first N+1 outbound HTTP action reached the real receiver')
            worker.kill()
            worker.wait(timeout=30)
            self.kill_updater()
            self.crash_live()
            release.set()
            selected = self.restart()
            command([self.tool('update-probe'), 'outbound', self.instance, endpoint])
            expect(selected == '7.1.0' and hits == ['/effect'], 'old version never repeats the accepted outbound action')
        finally:
            release.set()
            canary.shutdown()
            canary.server_close()

    def resume_case(self):
        self.reset()
        self.begin('old-cluster-retained')
        self.kill_updater()
        self.restart('7.0.0')

    def recovery_kills(self):
        for step in ['rollback-intent', 'member-rolled-back', 'rolled-back', 'activation-resumed']:
            self.reset()
            self.begin('activated' if step == 'activation-resumed' else 'old-cluster-retained')
            self.kill_updater()
            env = dict(os.environ, MOSS_UPDATE_PAUSE_STEP=step, MOSS_UPDATE_PAUSE_FILE=str(self.pause))
            launcher = self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', self.instance], env=env)
            wait_until(lambda: self.at_barrier(step), 'replay reached ' + step, launcher, 900)
            os.kill(json.loads(self.pause.read_text())['pid'], signal.SIGTERM if os.name == 'nt' else signal.SIGKILL)
            self.pause.unlink(missing_ok=True)
            launcher.wait(timeout=30)
            self.restart('7.1.0' if step == 'activation-resumed' else '7.0.0')
            expect(True, 'a second kill during ' + step + ' is restartable')

    def close(self):
        try:
            # Also stop any restore-drill Postgres left without a supervisor.
            self.stop_live()
        finally:
            # The parent still retries cleanup if the first stop attempt failed.
            super().close()

    def kill_cases(self):
        self.reset()
        self.begin('consumers-started')
        records = self.records()
        self.pause.unlink()
        expect(self.updater.wait(timeout=60) == 0, 'reference signed update succeeds')
        steps = [r['step'] for r in records]
        before = list(dict.fromkeys(steps[:steps.index('activated')]))
        expect('old-cluster-retained' in before and 'program-selected' in before
               and 'restore-roles-intent' in before, 'kill matrix covers restore, swaps and selector')
        for step in before + ['activated', 'consumers-started']:
            self.reset()
            self.begin(step)
            self.kill_updater()
            if step == 'program-selected':
                # Exercise a torn final activation append as well as a durable previous boundary.
                with self.journal.open('ab') as file:
                    file.write(b'{"step":"activated","data":')
            self.restart('7.1.0' if step in ['activated', 'consumers-started'] else '7.0.0')
            expect(True, 'kill at ' + step + ' leaves a runnable version and intact data')
        print('KILL BOUNDARIES:', ', '.join(before + ['activated', 'consumers-started']), flush=True)

    def run(self):
        self.prepare()
        if self.args.case in ['all', 'migration']:
            self.migration_failure()
        if self.args.case in ['all', 'trial', 'trial-broken']:
            self.trial_broken_build()
        if self.args.case in ['all', 'trial', 'trial-pages']:
            self.trial_missing_page_file()
        if self.args.case in ['all', 'trial', 'trial-modules']:
            self.trial_broken_module()
        if self.args.case in ['all', 'trial', 'trial-slow-build']:
            self.trial_slow_build()
        if self.args.case in ['all', 'trial', 'trial-hang']:
            self.trial_hang()
        if self.args.case in ['all', 'trial', 'trial-safety']:
            self.trial_safety()
        if self.args.case in ['all', 'trial', 'trial-quiet']:
            self.trial_quiet()
        if self.args.case in ['all', 'kills']:
            self.kill_cases()
            self.recovery_kills()
        if self.args.case == 'resume':
            self.resume_case()
        if self.args.case in ['all', 'accepted-write']:
            self.accepted_write()
        if self.args.case in ['all', 'recovery']:
            self.recovery_stop()
        if self.args.case in ['all', 'outbound']:
            self.outbound()


class CohortRollback(Rollback):
    def setup_peers(self, old):
        Runner.setup_peers(self, old)

    def run(self):
        self.old, self.plan, _, self.before, _, self.planted, _ = self.setup()
        plan = json.loads(self.plan.read_text())
        del plan['pauseAfterSnapshot']
        self.plan.write_text(json.dumps(plan))
        # The first server has changed folders; the other running and stopped servers have
        # not. All their old login roles are fenced and all candidates already migrated.
        self.begin('cluster-selected')
        self.kill_updater()
        self.restart('7.0.0')
        for member in self.peers.members:
            folder = member['folder']
            if folder.name == 'stopped':
                expect((folder / 'service-stopped').exists() and not (folder / 'running.json').exists()
                       and not (folder / 'database/db/postmaster.pid').exists(),
                       'cohort rollback keeps an owner-stopped server stopped')
                (folder / 'service-stopped').unlink()
                child = self.spawn([self.programs / ('moss-launcher' + EXE), 'service-run', folder])
                wait_until(lambda: (folder / 'running.json').exists(), 'stopped original starts on demand', child)
            expect(self.peers.auth(member, '/api/me') == member['before'], 'cohort rollback preserves each session')
            command([self.tool('update-probe'), 'verify-old', folder, member['planted']['sha256'], member['marker']])
            expect(True, 'partial cohort switch restores every original cluster with data intact')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scratch', type=Path, required=True)
    parser.add_argument('--postgres', type=Path, default=os.environ.get('PHASE7_BACKUP_POSTGRES'))
    parser.add_argument('--bin', type=Path, default=Path(os.environ.get('CARGO_TARGET_DIR', '')) / 'debug')
    parser.add_argument('--port', type=int, default=5196)
    parser.add_argument('--peer-port', type=int, default=5198)
    parser.add_argument('--feed-port', type=int, default=5197)
    parser.add_argument('--action-port', type=int, default=5199)
    parser.add_argument('--case', choices=['all', 'migration', 'trial', 'trial-broken', 'trial-pages', 'trial-modules', 'trial-slow-build', 'trial-hang', 'trial-safety', 'trial-quiet', 'kills', 'resume', 'accepted-write', 'recovery', 'outbound', 'cohort'], default='all')
    parser.add_argument('--resume-deadline', type=int, default=900)
    parser.add_argument('--no-build', action='store_true')
    args = parser.parse_args()
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'Disposable CI only during the quiet-box hold'
    assert os.environ.get('RUSTUP_HOME'), 'Set RUSTUP_HOME explicitly'
    assert args.postgres and args.postgres.is_dir(), 'Supply the pinned --postgres bundle'
    if not args.no_build:
        build()
    runner = None
    try:
        runner = CohortRollback(args) if args.case == 'cohort' else Rollback(args)
        runner.run()
        if args.case == 'all':
            runner.close()
            runner = None
            runner = CohortRollback(args)
            runner.run()
        print('phase7_update_rollback PASS', flush=True)
    except Exception as error:
        # Fixed assertion labels only; arbitrary exceptions may contain fixture credentials.
        label = str(error) if type(error) is AssertionError else type(error).__name__
        print('phase7_update_rollback FAIL:', label, flush=True)
        if isinstance(error, OSError):
            print(f'OS ERROR: errno={error.errno}; winerror={getattr(error, "winerror", None)}', flush=True)
        for frame in traceback.extract_tb(error.__traceback__):
            name = Path(frame.filename).name
            if name in {'phase7_update_rollback.py', 'phase7_update_switch.py', 'shared_instances.py'}:
                print(f'AT: {name}:{frame.lineno} in {frame.name}', flush=True)
        raise SystemExit(1) from None
    finally:
        if runner is not None:
            runner.close()


if __name__ == '__main__':
    main()
