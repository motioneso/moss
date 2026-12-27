#!/usr/bin/env python3
"""Reject an empty developer bundle before a live Chat gate starts its server."""
import argparse
import os
from pathlib import Path
import re
import sys


def bundle_digests(path):
    if not path or not Path(path).is_file():
        raise ValueError(
            'Set MOSS_COMPILED_BUNDLE to a generated compiled_bundle.rs. Build it with '
            'rust-spike/shell/tools/build-native-bundle.py under your run folder, then '
            'keep MOSS_COMPILED_BUNDLE set while running rust-spike/shell/build.sh.'
        )
    digests = set(re.findall(r'packages/([0-9a-f]{64})\.mosspkg', Path(path).read_text()))
    if not digests:
        raise ValueError('MOSS_COMPILED_BUNDLE contains no packages; Chat module workers need a nonempty native bundle.')
    return digests


def check_server(path, digests):
    if not Path(path).is_file():
        raise ValueError('CHAT_SAVED_DIST must contain moss-server, or set CHAT_SAVED_SERVER to the native server built with MOSS_COMPILED_BUNDLE.')
    binary = Path(path).read_bytes()
    if any(digest.encode() not in binary for digest in digests):
        raise ValueError('Chat server lacks packages from MOSS_COMPILED_BUNDLE; rebuild CHAT_SAVED_DIST with rust-spike/shell/build.sh and that bundle set. A direct developer build has an empty bundle.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--server')
    parser.add_argument('--web')
    args = parser.parse_args()
    digests = bundle_digests(os.environ.get('MOSS_COMPILED_BUNDLE'))
    if args.server:
        check_server(args.server, digests)
    if args.web and not (Path(args.web) / 'index.html').is_file():
        raise ValueError('CHAT_SAVED_DIST must contain the native web build; run rust-spike/shell/build.sh with MOSS_COMPILED_BUNDLE set.')
    print(f'PASS: Chat native bundle preflight ({len(digests)} package digests)')


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError) as error:
        print(f'Chat setup: {error}', file=sys.stderr)
        sys.exit(4)
