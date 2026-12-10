"""Windows guest driver for the job rows (JS-547 F1). Reuses guest_jobs and swaps in this OS's
instance folder, account file and database access, so the rows and results file match Linux.

owner  signs up the first account (only needed when the main run has not).
rows   runs the plain job rows, called by phase8_parity_windows. Standard library only.
"""
import argparse
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs  # noqa: E402
import guest_setup_writes  # noqa: E402
import guest_windows  # noqa: E402
import job_rows_fixtures  # noqa: E402


def bind():
    """Points the shared job driver at the Windows instance."""
    guest_setup_writes.FOLDER = guest_windows.FOLDER
    guest_jobs.psql = guest_windows.psql
    guest_jobs.open_admin = guest_windows.open_admin
    guest_jobs.FOLDER_DB = guest_windows.FOLDER / 'database/run'
    job_rows_fixtures._restart_server = restart_server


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


def main(argv=None):
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative')
    p.add_argument('--only')
    a = ap.parse_args(argv)
    a.mail = a.fixtures = False  # job stand-ins also need the server proof environment; still deferred
    bind()
    return {'owner': guest_setup_writes.owner, 'rows': guest_jobs.rows}[a.cmd](a)


if __name__ == '__main__':
    sys.exit(main())
