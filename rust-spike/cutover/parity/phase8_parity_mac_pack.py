#!/usr/bin/env python3
"""Packs the parity runner for a Mac into one zip: the runner files, the module manifests
and the classification list, in the folder layout parity_core expects.

  phase8_parity_mac_pack.py --out DIR      writes DIR/moss-parity-mac.zip

The disk image and the fixture are not in it. They come from the CI job `mac_package`
(artifact phase8-mac-parity-inputs) because they can only be built on a Mac.
"""
import argparse
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TOP = 'moss-parity'


def files():
    for f in sorted([*HERE.glob('*.py'), *HERE.glob('*.json'), *HERE.glob('*.mjs')]):
        yield f, f'rust-spike/cutover/parity/{f.name}'
    yield ROOT / 'rust-spike/backup/data/phase8-classification.json', 'rust-spike/backup/data/phase8-classification.json'
    for m in sorted((ROOT / 'modules').glob('*/moss.module.json')):
        yield m, f'modules/{m.parent.name}/{m.name}'


def pack(out):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    target = out / 'moss-parity-mac.zip'
    with zipfile.ZipFile(target, 'w', zipfile.ZIP_DEFLATED) as z:
        for src, name in files():
            z.write(src, f'{TOP}/{name}')
    return target


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', required=True)
    print(pack(ap.parse_args().out))
