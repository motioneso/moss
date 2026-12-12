"""Fixture-only preparation shared by the clean rerun and host tests."""
from contextlib import contextmanager
from pathlib import Path
import tempfile


def fresh_import_data(work):
    # The real certificate helper refuses a folder that already exists. Every UI
    # attempt gets a fresh data directory, including retries on the same archive.
    return Path(tempfile.mkdtemp(prefix='import-ui-', dir=work))


@contextmanager
def retained_source(stack, failed_marker):
    try:
        yield stack
    except Exception:
        Path(failed_marker).touch()
        raise
    else:
        # Activation checks the LIVE Docker fence. Deleting containers on a failed
        # import makes recovery on the saved archive impossible.
        stack.close()


def prepare_desktop(adapter):
    adapter.keyring_start()
    adapter.allow_test_prompts()


def claim_front(work, claim):
    # devports reservations live in /tmp and disappear at guest reboot. A port
    # saved beside the disk is evidence from a previous boot, not a reservation.
    port = int(claim())
    if not 5180 <= port <= 5299:
        raise ValueError('front port outside reserved range')
    (Path(work) / 'front-port').write_text(str(port))
    return port


def fixture_projects(run):
    # Docker --quiet overrides --format, returning IDs instead of project labels.
    raw = run(['docker', 'ps', '-a', '--filter', 'label=com.docker.compose.project',
               '--format', '{{.Label "com.docker.compose.project"}}'], text=True)
    projects = set(raw.split())
    if any(not project.startswith('js440-export-') for project in projects):
        raise RuntimeError('unexpected guest stack; refusing cleanup')
    return projects


"""Judge measured crossing evidence; never treats a fresh profile or title as continuity."""
def installed(o):
 return all(o.get(k) is True for k in ('installed_before','launched_before','standalone_before','same_profile','same_origin','launched_after','rust_dom','authenticated_read','worker_replaced'))
def draft(o):
 return all(o.get(k) is True for k in ('typed_before','saved_before','same_profile','same_origin','visible_after'))
def upload(o):
 return (0 < o.get('bytes_in_flight',0) < o.get('total_bytes',0) and o.get('interrupted') is True
         and o.get('failure_visible') is True and o.get('retry_success') is True
         and bool(o.get('expected_digest')) and o['expected_digest']==o.get('stored_digest'))
