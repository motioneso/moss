#!/usr/bin/env python3
"""Fail when a shipped Windows program needs the Visual C++ runtime installed on the machine.

A fresh Windows has no VCRUNTIME140.dll, MSVCP140.dll and friends, while CI runners do, so a
program that imports them runs in CI and fails on a clean machine. This reads each program's import
table instead of running it. A runtime DLL is allowed only when a copy ships beside the program
(or in the `bin` folder next to its folder, where a database extension is loaded from). The Rust
programs link the C runtime in, so they import none. PostgreSQL and OpenSSL are source builds that
ship their own copies.

Usage: runtime_imports.py <folder>   (exit 1 and a list when anything is missing)
"""
import importlib.util
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
RUNTIME = re.compile(r"^(vcruntime|msvcp|msvcr|concrt|vcomp|vccorlib)\d+(_\d+)?d?\.dll$", re.I)


def _pe_imports():
    path = next(p for p in (HERE / "bundle_libraries.py",
                            HERE.parent.parent / "bundled-db" / "tools" / "bundle_libraries.py") if p.is_file())
    spec = importlib.util.spec_from_file_location("moss_bundle_libraries", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.pe_imports


def missing_runtime(root: Path):
    """(path relative to root, runtime DLL name) for each import with no copy shipped nearby."""
    pe_imports = _pe_imports()
    found = []
    for file in sorted(Path(root).rglob("*")):
        if not file.is_file() or file.suffix.lower() not in (".exe", ".dll"):
            continue
        shipped = set()
        for folder in (file.parent, file.parent.parent / "bin"):
            if folder.is_dir():
                shipped |= {p.name.casefold() for p in folder.iterdir() if p.is_file()}
        for name in pe_imports(file):
            if RUNTIME.match(name) and name.casefold() not in shipped:
                found.append((str(file.relative_to(root)), name))
    return found


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 2
    root = Path(argv[1])
    scanned = sum(1 for p in root.rglob("*") if p.is_file() and p.suffix.lower() in (".exe", ".dll"))
    missing = missing_runtime(root)
    for path, name in missing:
        print(f"NEEDS THE INSTALLED RUNTIME: {path} imports {name}", flush=True)
    if missing:
        return 1
    print(f"no program or library in {root} needs the Visual C++ runtime installed ({scanned} files read)", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
