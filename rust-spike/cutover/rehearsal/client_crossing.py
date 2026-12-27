"""Fixture-only preparation shared by the clean rerun and host tests."""
from contextlib import contextmanager
from pathlib import Path
import tempfile
import re


def document_agent_account(runner, owner, program):
    """Synthetic agent setup that also works when the installed instance is in HOME."""
    if not re.fullmatch(r'[a-z0-9_-]{1,64}', owner):
        raise ValueError('invalid document fixture account')
    # The real runner refuses a sibling under the person's home, even without
    # confinement. Never bypass that guard with person_home for a proof fixture.
    signin = Path(runner) / 'accounts' / owner / 'signin'
    signin.mkdir(parents=True, exist_ok=True, mode=0o700)
    return dict(kind='claude', program=str(program), sign_in_home=str(signin),
                person_home=False, model=None)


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


def installed(observed):
    required = ('installed_before', 'launched_before', 'standalone_before',
                'standalone_after', 'same_profile', 'same_origin', 'launched_after',
                'rust_dom', 'authenticated_read', 'worker_replaced', 'app_visible')
    control = observed.get('control', {})
    return (isinstance(control, dict)
            and all(observed.get(key) is True for key in required)
            and control.get('rust_dom') is False
            and control.get('authenticated_read') is False)


def draft(observed):
    required = ('typed_before', 'saved_before', 'same_profile', 'same_origin',
                'visible_after', 'restored_visible')
    return (all(observed.get(key) is True for key in required)
            and observed.get('control_visible') is False)


def upload(observed):
    count, total = observed.get('bytes_in_flight'), observed.get('total_bytes')
    digest = observed.get('expected_digest')
    return (type(count) is int and type(total) is int and 0 < count < total
            and all(observed.get(key) is True for key in
                    ('interrupted', 'failure_visible', 'retry_ui', 'retry_success', 'control_failed'))
            and isinstance(digest, str) and len(digest) == 64
            and all(char in '0123456789abcdef' for char in digest)
            and digest == observed.get('stored_digest'))


def judge(observed):
    return {name: check(observed.get(name, {})) for name, check in
            (('installed', installed), ('draft', draft), ('upload', upload))}


def main():
    import argparse
    import json
    parser = argparse.ArgumentParser(description='Judge synthetic client crossings and their controls')
    parser.add_argument('--observations', type=Path, required=True)
    args = parser.parse_args()
    result = judge(json.loads(args.observations.read_text()))
    print(json.dumps(result, sort_keys=True))
    return 0 if all(result.values()) else 1


if __name__ == '__main__':
    raise SystemExit(main())
