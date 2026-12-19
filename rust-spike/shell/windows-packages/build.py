#!/usr/bin/env python3
"""Build the unsigned per-user Moss installer for Windows from an already staged release.

No downloads, no tool installation and no signing identity. Real signing belongs to
phase 7 part 17b. The installer needs no elevation and writes only under the signed-in
person's own folders. Programs go to %LOCALAPPDATA%\\Programs\\Moss and data stays in
%LOCALAPPDATA%\\Moss, so removing the programs never touches the data.

The payload mirrors the folder the launcher expects: a stable launcher and a `current`
file at the root, and each program version under versions/<version>. Inno Setup (preinstalled
on GitHub's Windows runners) turns the payload and moss.iss.in into the installer.

Usage: build.py --staged STAGE --version 7.0.0 --out OUT [--iscc PATH | --no-compile]
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
APP_ID = "A9C1F0D2-5B7E-4E1C-9F42-3D6B8A7E2C10"
PROGRAMS = ("moss-app.exe", "moss-server.exe", "moss-db.exe", "moss-launcher.exe", "moss-update.exe",
            "moss-runner.exe", "moss-tool-gateway.exe")
DB_PROGRAMS = ("postgres.exe", "initdb.exe", "pg_ctl.exe", "pg_dump.exe", "pg_restore.exe")
OPENSSL_FILES = ("openssl.exe", "openssl.cnf", "LICENSE.txt", "SOURCE.txt")
# Windows rejects ordinary paths of 260 characters or more (the limit counts the closing NUL).
PATH_LIMIT = 259
USER_PATH_LENGTH = 60
INSTALL_SUFFIX = "\\AppData\\Local\\Programs\\Moss"
ISCC_LOCATIONS = (r"C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
                  r"C:\Program Files\Inno Setup 6\ISCC.exe")


def validate(staged):
    manifest = json.loads((staged / "install-manifest.json").read_text())
    if manifest.get("format") != 1 or manifest.get("signed") is not False \
            or not isinstance(manifest.get("files"), dict):
        raise ValueError("Expected an unsigned staged install manifest")
    files = manifest["files"]
    required = list(PROGRAMS)
    required += [f"postgres/bin/{name}" for name in DB_PROGRAMS]
    required += ["postgres/lib/vector.dll", "postgres/share/extension/vector.control"]
    required += [f"openssl/{name}" for name in OPENSSL_FILES]
    required += ["web/index.html"]
    for name in required:
        if name not in files or not (staged / name).is_file():
            raise ValueError(f"Missing staged file: {name}")
    # The bundled OpenSSL travels with its licence and its source note, or not at all.
    licence = (staged / "openssl/LICENSE.txt").read_text(errors="replace")
    if "Apache License" not in licence:
        raise ValueError("The bundled OpenSSL licence text is missing")
    for name, digest in files.items():
        file = staged / name
        if Path(name).is_absolute() or ".." in Path(name).parts \
                or not file.resolve().is_relative_to(staged.resolve()):
            raise ValueError("Stage inventory leaves its program folder")
        if hashlib.sha256(file.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Stage digest mismatch: {name}")
    return manifest


def layout(root, staged, version):
    """Write the installer payload under root without compiling. Returns the payload path."""
    manifest = validate(staged)
    payload = root / "payload"
    version_folder = payload / "versions" / version
    version_folder.mkdir(parents=True)
    for name in manifest["files"]:
        target = version_folder / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(staged / name, target)
    shutil.copy2(staged / "install-manifest.json", version_folder / "install-manifest.json")
    # The stable launcher sits at the root beside `current`. An update adds a version beside
    # this one and moves `current`; the launcher itself is never replaced while it runs.
    shutil.copy2(staged / "moss-launcher.exe", payload / "moss-launcher.exe")
    # The launcher imports the Visual C++ runtime, which a clean Windows lacks, so the redistributable
    # copies the stage holds beside the programs also sit beside the launcher.
    for library in sorted(staged.glob("*.dll")):
        shutil.copy2(library, payload / library.name)
    (payload / "current").write_text(version + "\n")
    shutil.copy2(HERE / "uninstall-cleanup.ps1", payload / "uninstall-cleanup.ps1")
    record = {
        "format": 1,
        "version": version,
        "signed": False,
        "per_user": True,
        "elevation_required": False,
        "install_folder": "%LOCALAPPDATA%\\Programs\\Moss",
        "data_folder": "%LOCALAPPDATA%\\Moss",
        "openssl": (staged / "openssl/SOURCE.txt").read_text().splitlines()[0],
    }
    (payload / "package.json").write_text(json.dumps(record, indent=2) + "\n")
    return payload


def longest_relative_path(payload):
    """The longest path below the install folder, counted with Windows separators."""
    return max(len(file.relative_to(payload).as_posix().replace("/", "\\"))
               for file in payload.rglob("*") if file.is_file())


def path_budget(payload, user_path_length=USER_PATH_LENGTH):
    """Longest full path an install under a user path of this length would hold."""
    return user_path_length + len(INSTALL_SUFFIX) + 1 + longest_relative_path(payload)


def check_path_budget(payload, user_path_length=USER_PATH_LENGTH):
    longest = path_budget(payload, user_path_length)
    if longest > PATH_LIMIT:
        raise ValueError(f"An install under a {user_path_length}-character user path reaches "
                         f"{longest} characters; Windows allows {PATH_LIMIT}")
    return longest


def script(payload, out, version, privileges="lowest"):
    """Fill moss.iss.in. `admin` exists only to build the negative control."""
    if privileges not in ("lowest", "admin"):
        raise ValueError("Unknown privilege level")
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){2}(?:[a-z0-9.+-]*)", version):
        raise ValueError("Use a package version beginning with three numbers")
    text = (HERE / "moss.iss.in").read_text()
    values = {"@APP_ID@": APP_ID, "@VERSION@": version, "@PRIVILEGES@": privileges,
              "@OUT@": str(out), "@PAYLOAD@": str(payload)}
    for key, value in values.items():
        text = text.replace(key, value)
    return text


def control_script(root, out):
    """A tiny installer that asks for administrator rights, for the negative control only."""
    folder = root / "control-payload"
    folder.mkdir()
    (folder / "current").write_text("0.0.0\n")
    text = script(folder, out, "0.0.0", "admin")
    text = text.replace("OutputBaseFilename=Moss-0.0.0-setup", "OutputBaseFilename=Moss-admin-control")
    # Keep only the one small file; the control never needs the real payload.
    text = re.sub(r"\[Files\].*?\n\n", '[Files]\nSource: "current"; DestDir: "{app}"\n\n', text, flags=re.S)
    text = re.sub(r"\[Icons\].*?\n\n", "", text, flags=re.S)
    text = re.sub(r"\[Run\].*?\n\n", "", text, flags=re.S)
    return text


def find_iscc(explicit=None):
    candidates = [explicit] if explicit else []
    candidates += [Path(p) for p in ISCC_LOCATIONS]
    for candidate in candidates:
        if candidate and Path(candidate).is_file():
            return Path(candidate)
    raise ValueError("Inno Setup compiler (ISCC.exe) not found; the runner image should ship it")


def compile_script(iss, iscc):
    result = subprocess.run([str(iscc), "/Q", str(iss)], capture_output=True, text=True)
    if result.returncode != 0:
        detail = (result.stdout + result.stderr).strip()[-4000:]
        raise ValueError(f"Inno Setup failed with {result.returncode}: {detail}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--iscc", type=Path)
    parser.add_argument("--no-compile", action="store_true",
                        help="Layout and script only, for contract tests off Windows")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="moss-win-package-") as temporary:
        root = Path(temporary)
        payload = layout(root, args.staged.resolve(), args.version)
        longest = check_path_budget(payload)
        print(f"Longest install path under a {USER_PATH_LENGTH}-character user path: {longest}")
        iss = script(payload, out, args.version)
        (out / "moss.iss").write_text(iss)
        if args.no_compile:
            return
        iscc = find_iscc(args.iscc)
        compile_script(out / "moss.iss", iscc)
        control = root / "control.iss"
        control.write_text(control_script(root, out))
        compile_script(control, iscc)
    for name in (f"Moss-{args.version}-setup.exe", "Moss-admin-control.exe"):
        if not (out / name).is_file():
            raise ValueError(f"Installer was not produced: {name}")
    print(f"Built {out / f'Moss-{args.version}-setup.exe'}")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        sys.exit(f"build.py: {error}")
