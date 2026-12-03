#!/usr/bin/env python3
"""Build the offline bundle for unsigned native previews using the existing publisher.

Signed release builders supply MOSS_COMPILED_BUNDLE directly instead. No registry is fetched.
"""
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parents[3]
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=False)
subprocess.run([sys.executable, str(root / 'rust-spike/module-publisher/tools/build_first_party.py'),
                str(out / 'packages')], cwd=root, check=True)
subprocess.run(['cargo', '+1.95.0', 'run', '--release', '--locked', '--manifest-path',
                str(root / 'rust-spike/module-publisher/Cargo.toml'), '--bin', 'moss', '--',
                'release', str(out / 'packages'), str(out / 'release'), '--dry-run'],
               cwd=root, check=True)
assert (out / 'release/compiled_bundle.rs').is_file()
print('Built signed offline bundle for this unsigned native preview', flush=True)
