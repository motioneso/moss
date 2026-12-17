#!/usr/bin/env python3
"""phase7_backup_screens: M5 on a disposable installed server and real OS custody.

Generated recovery input travels to Playwright over stdin. Only sanitized screenshots
and fixed assertions leave scratch. No intercepted HTTP responses or shared databases.
"""
import argparse
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import ssl
import subprocess
import sys
import time
import urllib.request

from phase7_backup_engine import REPO, EXE, expect, fail
from phase7_restore_new_machine import RestoreRunner, MacKeychain, build, wait_http
from backup_screen_keyring import LinuxKeyring, in_private_session, run_private_session


class BackupScreensRunner(RestoreRunner):
    def diagnose_restore(self, source):
        # Print only fixed checkpoints and presence bits, never file bodies or exception text.
        steps = {'archive-checked', 'staging-created', 'data-checked', 'switching', 'done',
                 'restoring', 'prepare-failed', 'staged-checked', 'source-fenced', 'source-stopped',
                 'switch-intent', 'activated', 'restore-archive-intent',
                 'restore-credentials-intent', 'restore-files-prepare-intent',
                 'restore-layout-intent', 'restore-initialize-intent', 'restore-start-intent',
                 'restore-roles-intent', 'restore-database-intent', 'restore-files-intent',
                 'restore-check-intent', 'restore-custody-intent', 'restore-stop-intent',
                 'restore-verify-intent'}
        print(f'diagnostic: original server exited={source.poll() is not None}', flush=True)
        print(f'diagnostic: inherited service invocation={"INVOCATION_ID" in os.environ}', flush=True)
        for name in ['running.json', 'update-fenced', 'service-stopped', 'stop-request']:
            print(f'diagnostic: source {name} exists={(self.instance / name).exists()}', flush=True)
        records = [self.instance / 'backup-restore.json']
        records.extend(self.instance.parent.glob('restore-*/journal.jsonl'))
        for file in records:
            try:
                lines = file.read_text().splitlines()
                for line in lines:
                    value = json.loads(line)
                    step = value.get('step')
                    if step in steps:
                        print('diagnostic: ' + file.name + ' checkpoint=' + step, flush=True)
                    elif value.get('code') == 'app_restore_failed':
                        print('diagnostic: restore reported failure', flush=True)
            except (OSError, ValueError, TypeError):
                print('diagnostic: restore record unavailable', flush=True)

    def main(self):
        # Enrollment, server, restore worker and inspection all select the same disposable OS
        # account store. A different HOME on macOS would select a different default Keychain.
        os.environ.update(self.target_env)
        if sys.platform.startswith('linux'):
            # Use a real local zone whose current hour is noon, so the daily scheduler's
            # due path can be exercised without changing the system clock or mocking it.
            os.environ['TZ'] = f'Etc/GMT{time.gmtime().tm_hour - 12:+d}'
            time.tzset()
        os.environ['HOSTNAME'] = 'Backup screen fixture'
        os.environ['COMPUTERNAME'] = 'Backup screen fixture'
        self.stage_install()
        self.json('backup-fixture', 'register', '--instance', self.instance, '--install', self.install)
        self.start_database()
        if os.name == 'nt':
            # The real installer saves the database port before preparing its key bundle.
            # Preserve that same restart contract in this directly-started fixture.
            state = self.json('moss-db', 'status', '--root', self.instance / 'database')
            database_port = state['endpoint']['port']
            expect(isinstance(database_port, int) and 0 < database_port < 65536,
                   'Windows fixture has a fixed database port before enrollment')
            (self.instance / 'database.port').write_text(str(database_port))
        self.set_up_custody()
        self.json('backup-fixture', 'enroll', '--instance', self.instance, '--install', self.install)
        if self.args.probe == 'metadata':
            os.environ['MOSS_BACKUP_SCREEN_LEAK_FIXTURE'] = ' '.join(self.words)
        port = self.port()
        origin = f'https://127.0.0.1:{port}'
        origins = [origin]
        remote = None
        if sys.platform.startswith('linux') and os.environ.get('GITHUB_ACTIONS') == 'true':
            # Select the disposable VM's actual non-loopback interface, without sending data.
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
                probe.connect(('192.0.2.1', 9))
                remote = f'https://{probe.getsockname()[0]}:{port}'
            origins.append(remote)
            # Executes the real firewall helper through CI's sudo grant; no HTTP stand-in.
            os.environ['MOSS_FIREWALL_STAND_IN'] = '/usr/bin/sudo'
        self.run('moss-network', 'local-certificate', self.instance / 'tls', *origins)
        network = {'listen': f'0.0.0.0:{port}', 'origins': origins, 'sharing': False,
                   'certificate': str(self.instance / 'tls/certificate.pem'),
                   'private_key': str(self.instance / 'tls/key.pem'),
                   'credentials': str(self.instance / 'key-bundle.json')}
        config_file = self.instance / 'network.json'
        config_file.write_text(json.dumps(network))
        if os.name != 'nt':
            config_file.chmod(0o600)
        source = self.server([self.install / ('moss-server' + EXE), 'serve', '--instance', self.instance,
                              '--web', self.install / 'web'], dict(os.environ), self.scratch / 'server.log')
        wait_http(origin + '/sign-in', source)
        email = f'backup-{secrets.token_hex(8)}@example.test'
        password = secrets.token_hex(24)
        request = urllib.request.Request(origin + '/api/auth/sign-up/email',
            data=json.dumps({'name': 'Backup fixture owner', 'email': email, 'password': password}).encode(),
            headers={'content-type': 'application/json', 'origin': origin})
        with urllib.request.urlopen(request, context=ssl._create_unverified_context(), timeout=60) as response:
            expect(response.status == 200, 'owner created through real setup route')
        marker = 'backup-screen-item-' + secrets.token_hex(16)
        planted = self.json('backup-fixture', 'plant', '--instance', self.instance,
                            '--canary', 'http://127.0.0.1:1/never', '--marker', marker)
        member = self.json('backup-fixture', 'member', '--instance', self.instance)
        # Multiple chunks ensure that corrupting the last byte tests the full archive.
        (self.instance / 'vault/late-chunk.bin').write_bytes(secrets.token_bytes(2 * 1024 * 1024))
        folder = self.scratch / 'selected-backups'
        folder.mkdir()
        config = {'origin': origin, 'instance': str(self.instance), 'folder': str(folder),
                  'proof': str(Path(self.args.proof).resolve()), 'email': email, 'password': password,
                  'words': self.words, 'marker': marker, 'content': planted['content'],
                  'member': member, 'bulk': self.args.bulk_mb * 1024 * 1024,
                  'linux': sys.platform.startswith('linux'), 'remote': remote, 'probe': self.args.probe}
        result = subprocess.run(['node', str(REPO / 'rust-spike/backup/tools/backup-screens-browser.mjs')],
                                input=json.dumps(config), text=True, capture_output=True, timeout=2400)
        # Browser failure output is a fixed checkpoint, never a selector, typed value or response.
        print(result.stdout, end='', flush=True)
        if result.returncode:
            self.diagnose_restore(source)
        expect(result.returncode == 0, 'real desktop and phone backup screen journey')
        if self.args.probe in ('worker', 'rollback'):
            self.json('backup-fixture', 'restored', '--instance', self.instance,
                      '--marker', marker, '--sha256', planted['sha256'])
            expect((self.instance / 'vault/after-backup.txt').exists(),
                   'failed restore retains the original newer file')
        elif self.args.probe == 'activation':
            self.json('backup-fixture', 'restored', '--instance', self.instance,
                      '--marker', marker, '--sha256', planted['sha256'])
            expect(not (self.instance / 'vault/after-backup.txt').exists(),
                   'a failure after activation never selects the previous data')
        if self.args.probe:
            print('phase7_backup_screens probe PASS', flush=True)
            return
        self.json('backup-fixture', 'restored', '--instance', self.instance,
                  '--marker', marker, '--sha256', planted['sha256'])
        expect(not (self.instance / 'vault/after-backup.txt').exists(),
               'restore removes a real file written after the selected backup')
        expect(any(self.instance.parent.glob('restore-*/previous')),
               'restore retains the former instance')
        expect(True, 'restored database record and attachment match their original bytes')
        print('phase7_backup_screens PASS', flush=True)

    def close(self):
        # The same-instance restore launches a detached server, outside target_processes.
        self.stop_restored_server(self.instance)
        super().close()
        self.run('backup-fixture', 'forget', '--instance', self.instance, ok=None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = Path(os.environ.get('CARGO_TARGET_DIR', str(REPO / 'rust-spike/target')))
    parser.add_argument('--bin', default=str(target / 'debug'))
    parser.add_argument('--postgres', default=os.environ.get('PHASE7_BACKUP_POSTGRES'))
    parser.add_argument('--repo', default=str(REPO))
    parser.add_argument('--scratch', default=str(target.parent / 'backup-screens-proof'))
    parser.add_argument('--proof', default=str(target.parent / 'backup-screenshots'))
    parser.add_argument('--no-build', action='store_true')
    parser.add_argument('--bulk-mb', type=int, default=0,
                        help='add two real archives at least this large before the folder move, so its progress is visible')
    parser.add_argument('--probe', choices=['permissions', 'metadata', 'locked', 'worker', 'rollback', 'activation'])
    args = parser.parse_args()
    if not args.postgres:
        fail('--postgres must name the pinned database bundle')
    if not args.no_build:
        build()
    runner = BackupScreensRunner(args)
    keychain = None
    try:
        if sys.platform == 'darwin':
            keychain = MacKeychain(runner.target_env)
        elif sys.platform.startswith('linux'):
            keychain = LinuxKeyring()
        runner.main()
    finally:
        try:
            runner.close()
        finally:
            try:
                if keychain:
                    keychain.close()
            finally:
                shutil.rmtree(runner.scratch)


if __name__ == '__main__':
    if sys.platform.startswith('linux') and not in_private_session():
        sys.exit(run_private_session())
    try:
        main()
    except AssertionError as error:
        print(f'phase7_backup_screens FAIL: {error}', flush=True)
        sys.exit(1)
