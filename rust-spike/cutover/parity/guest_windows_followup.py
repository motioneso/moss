"""F19: remaining release fixture rows on an already installed disposable Windows VM.

Run as the standard owner, after guest_windows_jobs fixtures. The seal helper belongs in
~/p. Model and speech fixtures run inside this guest; no debug-only service is enabled.
The pack must include cutover/fixtures/fixtures.py as well as the parity folder.
"""
import argparse
import contextlib
import json
import sys
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_jobs
import guest_setup_writes
import guest_windows
import guest_windows_jobs
import parity_core as core
import proof_fixtures


def setup_rows(negative=None):
    """Notes and the read-only Web row. Mail needs its own test server."""
    c = guest_setup_writes.client()
    guest_jobs.sign_in(c, json.loads(guest_setup_writes.ACCOUNT.read_text()))
    status, listing = c.call('GET', '/api/m/notes/notes-source/directories')
    assert status == 200 and listing.get('directories'), 'no notes root offered'
    folder = Path(listing['directories'][0]['path']) / 'f19-notes'
    if negative == 'no-notes-folder':
        if folder.exists():
            folder.rmdir()
    else:
        folder.mkdir(exist_ok=True)
    rows = [core.Row('module:notes:write', 'modules', 'notes folder choice'),
            core.Row('module:web:write', 'modules', 'public page read')]
    core.run_setup_writes(c, rows, {'notes_dir': str(folder),
                          'web_url': guest_setup_writes.PRIVATE_PAGE if negative == 'private-address' else core.WEB_PAGE})
    return [r.as_json() for r in rows]


@contextlib.contextmanager
def fixtures():
    """Each invocation has new fixtures, including after a stop-model control."""
    model = proof_fixtures.Model()
    speech = proof_fixtures.Speech()
    control = proof_fixtures.Control(speech, SimpleNamespace(up=True, hits=0), model)
    try:
        yield {'modelPort': model.port, 'speechPort': speech.port, 'speechMarker': speech.marker, 'controlPort': control.port}
    finally:
        model.up = False
        for server in (speech.server, control.server):
            server.shutdown()
            server.server_close()


def jobs(args):
    """Use the existing row checkers and Windows database seams; retain their receipts."""
    with fixtures() as fx:
        # guest_jobs reads this description; it contains only loopback fixture ports.
        (guest_windows.HOME / 'fixtures.json').write_text(json.dumps(fx))
        return guest_jobs.rows(SimpleNamespace(out=args.out, negative=args.negative, only=args.only,
                                               fixtures=True, mail=False))


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument('kind', choices=('setup', 'jobs'))
    ap.add_argument('--out', required=True)
    ap.add_argument('--only')
    ap.add_argument('--negative')
    args = ap.parse_args(argv)
    guest_windows_jobs.bind()
    if args.kind == 'jobs':
        if not args.only:
            ap.error('jobs requires --only so unrelated rows are not rerun')
        return jobs(args)
    rows = setup_rows(args.negative)
    Path(args.out).write_text(json.dumps({'rows': rows}, indent=1))
    for row in rows:
        print(row['id'], row['status'], row['reason'])
    return int(any(r['status'] != core.PASS for r in rows))


if __name__ == '__main__':
    sys.exit(main())
