#!/usr/bin/env python3
"""Download one approved AppImage input; verify before it can become executable."""
import argparse
import hashlib
from pathlib import Path
import urllib.request

URL = 'https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64'
SHA256 = '617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46'


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--out', type=Path, required=True)
    a = p.parse_args()
    if a.out.exists():
        p.error('Choose a new output file')
    with urllib.request.urlopen(URL, timeout=90) as response:
        data = response.read(16 * 1024 * 1024 + 1)
    if len(data) > 16 * 1024 * 1024 or hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError('AppImage runtime did not match its qualified digest')
    a.out.write_bytes(data)
    print('AppImage runtime SHA-256 verified (unsigned input)')


if __name__ == '__main__':
    main()
