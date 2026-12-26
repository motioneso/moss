"""Windows guest driver for the job rows (JS-547 F1). Reuses guest_jobs and swaps in this OS's
instance folder, account file and database access, so the rows and results file match Linux.

owner  signs up the first account (only needed when the main run has not).
rows   runs the plain job rows, called by phase8_parity_windows. Standard library only.
"""
import argparse
import contextlib
import json
import secrets
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs  # noqa: E402
import guest_setup_writes  # noqa: E402
import guest_windows  # noqa: E402
import job_rows_fixtures  # noqa: E402
import job_rows_model  # noqa: E402
from guest_tcp_relay import Relay  # noqa: E402


def bind():
    """Points the shared job driver at the Windows instance."""
    guest_setup_writes.FOLDER = guest_windows.FOLDER
    guest_jobs.psql = guest_windows.psql
    guest_jobs.open_admin = guest_windows.open_admin
    guest_jobs.FOLDER_DB = guest_windows.FOLDER / 'database/run'
    job_rows_fixtures._restart_server = restart_server
    job_rows_model.AGENT_INSTALLER = guest_windows.install_agent


def restart_server(client):
    """Use the Windows login service for restart rows, retaining the client's signed-in session."""
    launcher = guest_windows.program_dir() / 'moss-launcher.exe'
    guest_windows.sh(launcher, 'service-stop', guest_windows.FOLDER)
    guest_windows.sh(launcher, 'service-start', guest_windows.FOLDER)
    end = time.monotonic() + 1200
    while True:
        try:
            fresh = guest_setup_writes.client()
            fresh.wait('/api/modules/catalog-view', ok=(200, 401, 403), deadline=5)
            break
        except Exception:
            assert time.monotonic() < end, 'the Windows service did not answer within 1200s of restart'
            time.sleep(3)
    client.origin = fresh.origin


def restart_service():
    """Stops and starts the login service, then waits for a fresh address file and an answering catalog."""
    launcher = guest_windows.program_dir() / 'moss-launcher.exe'
    guest_windows.sh(launcher, 'service-stop', guest_windows.FOLDER)
    (guest_windows.FOLDER / 'running.json').unlink(missing_ok=True)
    guest_windows.sh(launcher, 'service-start', guest_windows.FOLDER)
    end = time.monotonic() + 1200
    while not (guest_windows.FOLDER / 'running.json').is_file():
        assert time.monotonic() < end, 'the server never wrote running.json after the restart'
        time.sleep(2)
    guest_setup_writes.client().wait('/api/modules/catalog-view', ok=(200, 401, 403), deadline=1200)
    time.sleep(5)


def fixtures(args):
    """Test VM only. Gives the server an AI key so the model route can be planted, then restarts it.
    Safe to run twice: an existing key is kept."""
    key_file = guest_windows.HOME / '.moss-proof-ai-key'
    if not key_file.is_file():
        key_file.write_text(secrets.token_hex(24) + '\n')
    settings = guest_windows.FOLDER / 'modules.json'
    data = json.loads(settings.read_text())
    data['ai_key'] = key_file.read_text().strip()
    settings.write_text(json.dumps(data))
    restart_service()
    print('fixtures ready')
    return 0


@contextlib.contextmanager
def model_relay(enabled, home=None):
    """Exposes the host model fixture on the guest loopback port the rows expect, for the whole run."""
    if not enabled:
        yield None
        return
    fx = json.loads(((home or guest_windows.HOME) / 'fixtures.json').read_text())
    with Relay(fx['hostModel'], port=fx['modelPort']) as relay:
        yield relay


def main(argv=None):
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative')
    p.add_argument('--only')
    p.add_argument('--fixtures', action='store_true')
    sub.add_parser('fixtures')
    a = ap.parse_args(argv)
    a.mail = False
    a.fixtures = getattr(a, 'fixtures', False)
    bind()
    if a.cmd == 'fixtures':
        return fixtures(a)
    with model_relay(a.cmd == 'rows' and a.fixtures):
        return {'owner': guest_setup_writes.owner, 'rows': guest_jobs.rows}[a.cmd](a)


if __name__ == '__main__':
    sys.exit(main())
