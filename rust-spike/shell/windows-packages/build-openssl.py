#!/usr/bin/env python3
"""Build the OpenSSL program Moss bundles on Windows, from the pinned source archive.

Moss runs one command, `openssl req -x509 -newkey rsa:3072 ...`, to make its local
certificate. The program is built static, with no assembly and no tests, so one
openssl.exe plus the Visual C++ runtime is the whole payload. The Apache-2.0 licence from
the source archive and a source note ship beside it.

Needs the Visual Studio developer shell and Perl (nmake, cl and perl on PATH). The only
download is the pinned archive, which is checked against its sha256 before use.

Usage: build-openssl.py --scratch DIR --out NEW_DIRECTORY
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import urllib.request

HERE = Path(__file__).resolve().parent
PIN = json.loads((HERE / "sources.json").read_text())["openssl"]
CONFIGURE = ["VC-WIN64A", "no-shared", "no-asm", "no-tests", "no-docs"]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def fetch(cache):
    """Return the pinned archive, downloading it once. A wrong hash never leaves the cache."""
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / PIN["sha256"]
    if not archive.exists():
        partial = archive.with_suffix(".partial")
        try:
            urllib.request.urlretrieve(PIN["url"], partial)
            if digest(partial) != PIN["sha256"]:
                raise ValueError("OpenSSL source hash mismatch")
            partial.replace(archive)
        finally:
            partial.unlink(missing_ok=True)
    if digest(archive) != PIN["sha256"]:
        raise ValueError("Cached OpenSSL source hash mismatch")
    return archive


def unpack(archive, target):
    target.mkdir(parents=True)
    with tarfile.open(archive) as stream:
        stream.extractall(target, filter="data")
    roots = [entry for entry in target.iterdir() if entry.is_dir()]
    if len(roots) != 1:
        raise ValueError("Expected one OpenSSL source folder")
    return roots[0]


def source_note():
    return (f"OpenSSL {PIN['version']} built from {PIN['url']}\n"
            f"sha256 {PIN['sha256']}\n"
            f"Licence: {PIN['licence']} (LICENSE.txt in this folder)\n"
            "Configured: " + " ".join(CONFIGURE) + "\n")


def run(*args, cwd):
    command = [str(arg) for arg in args]
    print("+", subprocess.list2cmdline(command), flush=True)
    subprocess.run(command, cwd=cwd, check=True)


def runtime_libraries():
    redist = Path(os.environ["VCToolsRedistDir"]) / "x64"
    crt = list(redist.glob("Microsoft.VC*.CRT"))
    if len(crt) != 1 or not (crt[0] / "vcruntime140.dll").is_file():
        raise ValueError("Expected one x64 Visual C++ runtime in VCToolsRedistDir")
    return sorted(crt[0].glob("*.dll"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("The bundled OpenSSL is built on Windows only")
    if args.out.exists():
        parser.error("Output already exists; choose a new folder")
    archive = fetch(args.scratch / "downloads")
    build = args.scratch / "build"
    if build.exists():
        shutil.rmtree(build)
    root = unpack(archive, build)
    run("perl", "Configure", *CONFIGURE, cwd=root)
    run("nmake", "/NOLOGO", cwd=root)
    program = root / "apps" / "openssl.exe"
    licence = root / PIN["licence_file"]
    if not program.is_file() or not licence.is_file():
        raise ValueError("The OpenSSL build did not produce its program or licence")
    staging = args.scratch / "openssl-out"
    if staging.exists():
        shutil.rmtree(staging)
    (staging / "bin").mkdir(parents=True)
    shutil.copy2(program, staging / "bin" / "openssl.exe")
    for library in runtime_libraries():
        shutil.copy2(library, staging / "bin" / library.name)
    shutil.copy2(licence, staging / "LICENSE.txt")
    (staging / "SOURCE.txt").write_text(source_note())
    # The program must run on its own, with no OpenSSL files from the machine.
    version = subprocess.run([str(staging / "bin" / "openssl.exe"), "version"],
                             capture_output=True, text=True, check=True).stdout
    if PIN["version"] not in version:
        raise ValueError(f"Unexpected OpenSSL version: {version.strip()}")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(staging, args.out)
    print(version.strip())


if __name__ == "__main__":
    main()
