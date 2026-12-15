#!/usr/bin/env python3
"""Build an ad-hoc-signed Moss.app and disk image from an already staged release.

No downloads, no tool installation and no real signing identity. Real Developer ID
signing and notarization belong to phase 7 part 17b. The bundle holds a small
launcher as its main program. The launcher selects the current program version
inside the bundle, apart from user data.

Library validation: the phase 1 Mac proof found pgvector would not load
under library validation with ad-hoc signatures, so the bundled Postgres
server program carries the disable-library-validation entitlement. The
macOS 26.5 parity run (JS-538) found initdb refusing to load the bundled
libpq for the same reason (different Team IDs), so every program in the
bundled Postgres bin folder carries it. The package record says so plainly.
No other bundled program gets it.
"""
import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
BUNDLE_ID = "org.moss.Moss"
# moss-update runs the server's scheduled update check, so a package without it
# can never report a new release.
PROGRAMS = ("moss-app", "moss-server", "moss-db", "moss-launcher", "moss-update")
DB_PROGRAMS = ("postgres", "initdb", "pg_ctl", "pg_dump", "pg_restore", "psql", "pg_config")
# The server program runs wasm modules through wasmtime, which writes machine
# code at run time. Under the hardened runtime macOS kills it ("Code Signature
# Invalid") unless it carries allow-jit and allow-unsigned-executable-memory.
# wasmtime does not map its code with MAP_JIT, so allow-jit alone is not enough.
JIT_PROGRAMS = ("moss-server",)
MACHO_MAGICS = (b"\xfe\xed\xfa\xce", b"\xce\xfa\xed\xfe", b"\xfe\xed\xfa\xcf",
                b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca",
                b"\xca\xfe\xba\xbf", b"\xbf\xba\xfe\xca")
JIT_ENTITLEMENTS = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.cs.allow-jit</key><true/>
<key>com.apple.security.cs.allow-unsigned-executable-memory</key><true/></dict></plist>
"""
DB_ENTITLEMENTS = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.cs.disable-library-validation</key><true/></dict></plist>
"""


def validate(staged):
    manifest = json.loads((staged / "install-manifest.json").read_text())
    if manifest.get("format") != 1 or manifest.get("signed") is not False \
            or not isinstance(manifest.get("files"), dict):
        raise ValueError("Expected an unsigned staged install manifest")
    for name in PROGRAMS:
        if name not in manifest["files"] or not (staged / name).is_file():
            raise ValueError(f"Missing staged program: {name}")
    for name in DB_PROGRAMS:
        key = f"postgres/bin/{name}"
        if key not in manifest["files"] or not (staged / key).is_file():
            raise ValueError(f"Missing staged database program: {name}")
    if not any(f"postgres/lib/postgresql/vector{suffix}" in manifest["files"]
               for suffix in (".so", ".dylib")):
        raise ValueError("Missing staged pgvector library")
    if "moss-confine" in manifest["files"] or (staged / "moss-confine").exists():
        raise ValueError("macOS packages must not ship Linux-only moss-confine")
    for name, digest in manifest["files"].items():
        file = staged / name
        if Path(name).is_absolute() or ".." in Path(name).parts \
                or not file.resolve().is_relative_to(staged.resolve()):
            raise ValueError("Stage inventory leaves its program folder")
        if hashlib.sha256(file.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Stage digest mismatch: {name}")
    return manifest


def info_plist(version):
    return {
        "CFBundleName": "Moss",
        "CFBundleDisplayName": "Moss",
        "CFBundleIdentifier": BUNDLE_ID,
        "CFBundleVersion": version,
        "CFBundleShortVersionString": version,
        "CFBundlePackageType": "APPL",
        "CFBundleExecutable": "Moss",
        "LSMinimumSystemVersion": "13.0",
        "NSHighResolutionCapable": True,
    }


def layout(root, staged, version):
    """Write Moss.app under root without signing. Returns the app path."""
    manifest = validate(staged)
    app = root / "Moss.app"
    contents = app / "Contents"
    macos = contents / "MacOS"
    programs = contents / "Resources/programs"
    version_folder = programs / "versions" / version
    version_folder.mkdir(parents=True)
    for name in manifest["files"]:
        target = version_folder / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(staged / name, target, follow_symlinks=True)
    shutil.copy2(staged / "install-manifest.json", version_folder / "install-manifest.json")
    # The stable launcher is the bundle's main program. Program versions live
    # in Resources, apart from the main program.
    # The launcher reads Resources/programs/current and runs the version named
    # there, so an update can add a version beside this one.
    macos.mkdir(parents=True, exist_ok=True)
    shutil.copy2(staged / "moss-launcher", macos / "Moss")
    (macos / "Moss").chmod(0o755)
    # The background service finds its launcher at programs/moss-launcher,
    # the same place the Linux package puts it.
    shutil.copy2(staged / "moss-launcher", programs / "moss-launcher")
    (programs / "moss-launcher").chmod(0o755)
    (programs / "current").write_text(version + "\n")
    with (contents / "Info.plist").open("wb") as stream:
        plistlib.dump(info_plist(version), stream)
    record = {
        "format": 1,
        "version": version,
        "bundle_id": BUNDLE_ID,
        "signing": "adhoc",
        "signed": False,
        "notarized": False,
        "library_validation_disabled_for_database_programs": True,
        "database_programs": sorted(DB_PROGRAMS),
        "jit_programs": sorted(JIT_PROGRAMS),
    }
    resources = contents / "Resources"
    resources.mkdir(parents=True, exist_ok=True)
    (resources / "package.json").write_text(json.dumps(record, indent=2) + "\n")
    return app


def macho_files(app):
    found = []
    for file in sorted(app.rglob("*")):
        if file.is_file() and not file.is_symlink():
            with file.open("rb") as stream:
                if stream.read(4) in MACHO_MAGICS:
                    found.append(file)
    return found


def is_database_program(app, file):
    parts = file.relative_to(app).parts
    return "postgres" in parts and parts[-2] == "bin"


def is_jit_program(app, file):
    parts = file.relative_to(app).parts
    return file.name in JIT_PROGRAMS and "postgres" not in parts


def sign(app):
    """Ad-hoc sign every Mach-O, libraries first, then the bundle. macOS only."""
    if sys.platform != "darwin":
        raise ValueError("Ad-hoc signing needs macOS codesign")
    files = macho_files(app)
    main_program = app / "Contents/MacOS/Moss"
    # The bundle signing below signs the main program. Signing it on its own
    # fails because codesign treats it as the bundle's executable.
    nested = [f for f in files if f != main_program]
    libraries = [f for f in nested if "/bin/" not in f"/{f.relative_to(app).as_posix()}/"]
    binaries = [f for f in nested if f not in libraries]
    with tempfile.TemporaryDirectory(prefix="moss-mac-sign-") as temporary:
        entitlements = Path(temporary) / "db-entitlements.plist"
        entitlements.write_text(DB_ENTITLEMENTS)
        jit_entitlements = Path(temporary) / "jit-entitlements.plist"
        jit_entitlements.write_text(JIT_ENTITLEMENTS)
        for file in libraries + binaries:
            command = ["codesign", "--force", "--options", "runtime",
                       "--timestamp=none", "--sign", "-"]
            if is_database_program(app, file):
                command += ["--entitlements", str(entitlements)]
            elif is_jit_program(app, file):
                command += ["--entitlements", str(jit_entitlements)]
            command.append(str(file))
            signed = subprocess.run(command, capture_output=True, text=True)
            if signed.returncode != 0:
                raise ValueError(
                    f"Signing failed for {file.name}: {signed.stderr.strip()}")
    for command in (["codesign", "--force", "--options", "runtime", "--timestamp=none",
                     "--sign", "-", str(app)],
                    ["codesign", "--verify", "--strict", "--deep", str(app)]):
        result = subprocess.run(command, capture_output=True, text=True)
        if result.returncode != 0:
            detail = (result.stdout + result.stderr).strip()
            raise ValueError(f"Signing the bundle failed: {detail}")


def dmg(app, out, version):
    if sys.platform != "darwin":
        raise ValueError("Disk image creation needs macOS hdiutil")
    out.mkdir(parents=True, exist_ok=True)
    target = out / f"Moss-{version}.dmg"
    with tempfile.TemporaryDirectory(prefix="moss-dmg-") as temporary:
        stage = Path(temporary) / "image"
        stage.mkdir()
        shutil.copytree(app, stage / "Moss.app", symlinks=True)
        (stage / "Applications").symlink_to("/Applications")
        subprocess.run(["hdiutil", "create", "-volname", "Moss", "-srcfolder", str(stage),
                        "-ov", "-format", "UDZO", str(target)],
                       check=True, capture_output=True, text=True)
    subprocess.run(["hdiutil", "verify", str(target)], check=True, capture_output=True, text=True)
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--no-sign", action="store_true",
                        help="Layout only, for contract tests off macOS")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){2}(?:[a-z0-9.+-]*)", args.version):
        parser.error("Use a package version beginning with three numbers")
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="moss-mac-package-") as temporary:
        app = layout(Path(temporary), args.staged.resolve(), args.version)
        if not args.no_sign:
            sign(app)
            image = dmg(app, args.out.resolve(), args.version)
            kept = args.out.resolve() / "Moss.app"
            shutil.copytree(app, kept, symlinks=True)
            print(f"Built ad-hoc-signed Moss.app and {image.name}; "
                  "library validation is off for the database programs only")
        else:
            kept = args.out.resolve() / "Moss.app"
            shutil.copytree(app, kept, symlinks=True)
            print("Built unsigned Moss.app layout; signing was skipped by --no-sign")


if __name__ == "__main__":
    main()
