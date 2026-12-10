"""Windows guest driver for the job rows (JS-547 F1). Reuses guest_jobs and swaps in this OS's
instance folder, account file and database access, so the rows and results file match Linux.

owner  signs up the first account (only needed when the main run has not).
rows   runs the plain job rows. Not yet called by phase8_parity_windows. Standard library only.
"""
import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs  # noqa: E402
import guest_setup_writes  # noqa: E402
import guest_windows  # noqa: E402


def bind():
    """Points the shared job driver at the Windows instance."""
    guest_setup_writes.FOLDER = guest_windows.FOLDER
    guest_jobs.psql = guest_windows.psql
    guest_jobs.open_admin = guest_windows.open_admin
    guest_jobs.FOLDER_DB = guest_windows.FOLDER / 'database/run'


def main(argv=None):
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('owner')
    p = sub.add_parser('rows')
    p.add_argument('--out', required=True)
    p.add_argument('--negative')
    p.add_argument('--only')
    a = ap.parse_args(argv)
    a.mail = a.fixtures = False  # stand-in rows need a guest relay and server environment, not built yet
    bind()
    return {'owner': guest_setup_writes.owner, 'rows': guest_jobs.rows}[a.cmd](a)


if __name__ == '__main__':
    sys.exit(main())
