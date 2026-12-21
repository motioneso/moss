#!/usr/bin/env python3
"""Compile each moss-signing-keys leak guard removal in an isolated copy; require its test to fail."""
import argparse
import pathlib
import shutil
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument(
    '--guard',
    choices=['stdout-leak', 'gh-argv-leak', 'stderr-redaction-removed'],
)
args = parser.parse_args()

root = pathlib.Path(__file__).resolve().parents[3]
source = root / 'rust-spike/app-update'

mutations = {
    'stdout-leak': (
        'print!("{summary}");',
        'print!("{summary}\\nLEAK={registry_b64}\\n");',
        'command_generates_keys_sets_secrets_via_stdin_verifies_feeds_and_never_leaks_private_material',
        'full base64 private key leaked into stdout',
    ),
    'gh-argv-leak': (
        '.stdin(Stdio::from(file))',
        '.args(["--body", &fs::read_to_string(file_path)?]).stdin(Stdio::from(file))',
        'command_generates_keys_sets_secrets_via_stdin_verifies_feeds_and_never_leaks_private_material',
        'full base64 private key leaked into fake gh argv',
    ),
    'stderr-redaction-removed': (
        'let detail = scrub_secrets(&String::from_utf8_lossy(&output.stderr), redact);',
        'let detail = String::from_utf8_lossy(&output.stderr).into_owned();',
        'failed_gh_exits_nonzero_and_redacts_echoed_private_key',
        'full base64 private key leaked into error stderr',
    ),
}

for guard, (old, new, test_fn, marker) in mutations.items():
    if args.guard and args.guard != guard:
        continue
    with tempfile.TemporaryDirectory(prefix=f'f93-signing-keys-neg-{guard}-') as temp:
        scratch = pathlib.Path(temp) / 'rust-spike'
        shutil.copytree(
            source,
            scratch / 'app-update',
            ignore=shutil.ignore_patterns('target', '__pycache__'),
        )
        (scratch / 'module-host/src').mkdir(parents=True)
        shutil.copyfile(
            root / 'rust-spike/module-host/src/trust_crypto.rs',
            scratch / 'module-host/src/trust_crypto.rs',
        )
        path = scratch / 'app-update/src/bin/moss-signing-keys.rs'
        text = path.read_text()
        if old not in text:
            raise SystemExit(f'{guard}: guard anchor changed; update signing-keys-negative-controls.py')
        path.write_text(text.replace(old, new, 1))
        cmd = [
            'cargo',
            '+1.95.0',
            'test',
            '--locked',
            '--offline',
            '--manifest-path',
            str(scratch / 'app-update/Cargo.toml'),
            '--test',
            'signing_keys_command',
            test_fn,
            '--',
            '--exact',
            '--nocapture',
            '--test-threads=1',
        ]
        result = subprocess.run(cmd, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        print(f'control: {guard}; command: {" ".join(cmd)}; exit={result.returncode}', flush=True)
        if result.returncode != 101 or marker not in result.stdout:
            print(result.stdout[-8000:])
            raise SystemExit(f'{guard}: did not fail at {marker!r}')
        print(f'Observed expected failing assertion: {marker}', flush=True)
