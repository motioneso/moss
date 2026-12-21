#!/usr/bin/env python3
"""Stage an unsigned, relocatable Moss install from built programs and a Phase 1 PG bundle.

Usage: stage-install.py --dist DIST --postgres PG --out NEW_DIRECTORY
No system changes, downloads, signing, or database creation. The app provisions on first use.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

from linux_runtime import stage_runtime


CHAT_PROGRAMS = ("moss-runner", "moss-tool-gateway", "moss-confine")
# Windows and macOS have no file confinement yet, so they ship the runner and tool gateway only.
CHAT_PROGRAMS_WINDOWS = ("moss-runner", "moss-tool-gateway")
CHAT_PROGRAMS_MACOS = ("moss-runner", "moss-tool-gateway")


def stage(dist: Path, postgres: Path, out: Path, server_runtime: bool = False,
          openssl: Path = Path("/usr/bin/openssl"),
          ca_bundle: Path = Path("/etc/ssl/certs/ca-certificates.crt"),
          desktop_runtime: bool = False, windows: bool = False,
          windows_openssl: Path | None = None, windows_runtime: Path | None = None,
          updater: Path | None = None, macos: bool = False) -> None:
    repo = Path(__file__).resolve().parents[3]
    exe = ".exe" if windows else ""
    programs = ("moss-app", "moss-server", "moss-db", "moss-launcher")
    if windows:
        programs += ("moss-update",)
    # The chat runner and the programs it launches.
    wanted = CHAT_PROGRAMS_WINDOWS if windows else CHAT_PROGRAMS_MACOS if macos else CHAT_PROGRAMS
    chat = tuple(name for name in wanted if (dist / (name + exe)).is_file())
    if chat and len(chat) != len(wanted):
        raise ValueError("A chat runner stage needs all of: " + ", ".join(wanted))
    for name in chat:
        if not windows and not os.access(dist / name, os.X_OK):
            raise ValueError(f"Missing executable: {name}")
    if out.exists():
        raise ValueError("Output already exists; choose a new folder")
    # These paths are owned by the Phase 1 migration runner. Do not maintain a second list.
    source = (repo / "rust-spike/bundled-db/src/migrate.rs").read_text()
    folders = re.search(r"pub const FOLDERS:.*?= \[(.*?)\];", source, re.S)
    bootstrap = re.search(r'const BOOTSTRAP: &str = "([^"]+)";', source)
    if not folders or not bootstrap:
        raise ValueError("Cannot read the database supervisor's schema layout")
    schema = re.findall(r'"([^"]+)"', folders[1]) + [bootstrap[1]]
    for name in programs:
        program = dist / (name + exe)
        # Windows has no execute bit, so the suffix is the whole check there.
        if not program.is_file() or not (windows or os.access(program, os.X_OK)):
            raise ValueError(f"Missing executable: {name}")
    if updater is not None and (not updater.is_file() or not (windows or os.access(updater, os.X_OK))):
        raise ValueError("Missing executable: moss-update")
    if windows:
        # The Windows bundle has no postgresql/ folder level and no core-dump guard module.
        needed = [f"bin/{name}.exe" for name in ("postgres", "initdb", "pg_ctl", "pg_dump", "pg_restore")]
        needed += ["share/extension/vector.control", "lib/vector.dll"]
        if windows_openssl is None:
            raise ValueError("A Windows stage needs the bundled OpenSSL folder")
        if windows_runtime is None:
            raise ValueError("A Windows stage needs the Visual C++ runtime folder")
        if not (windows_runtime / "vcruntime140.dll").is_file():
            raise ValueError("Incomplete Visual C++ runtime folder: vcruntime140.dll")
        for name in ("bin/openssl.exe", "LICENSE.txt", "SOURCE.txt"):
            if not (windows_openssl / name).is_file():
                raise ValueError(f"Incomplete bundled OpenSSL: {name}")
    else:
        needed = ["bin/postgres", "bin/initdb", "bin/pg_ctl", "bin/pg_dump", "bin/pg_restore",
                  "share/postgresql/extension/vector.control"]
    for name in needed:
        if not (postgres / name).is_file():
            raise ValueError(f"Incomplete Phase 1 PostgreSQL bundle: {name}")
    if not windows:
        # Loadable modules use .so on Linux and .dylib on macOS.
        for module in ("vector", "moss_nodump"):
            if not any((postgres / f"lib/postgresql/{module}{suffix}").is_file()
                       for suffix in (".so", ".dylib")):
                raise ValueError(f"Incomplete Phase 1 PostgreSQL bundle: lib/postgresql/{module}")
    if not (dist / "web/index.html").is_file():
        raise ValueError("Missing built web assets")
    for folder in schema:
        if not (repo / folder).is_dir():
            raise ValueError(f"Missing schema folder: {folder}")
    out.parent.mkdir(parents=True, exist_ok=True)
    temporary = Path(tempfile.mkdtemp(prefix=".moss-stage-", dir=out.parent))
    try:
        for name in programs:
            shutil.copy2(dist / (name + exe), temporary / (name + exe))
        for name in chat:
            shutil.copy2(dist / (name + exe), temporary / (name + exe))
        if updater is not None:
            shutil.copy2(updater, temporary / ("moss-update" + exe))
        if (dist / "source.pack").is_file():
            shutil.copy2(dist / "source.pack", temporary / "source.pack")
        else:
            pack_spec = importlib.util.spec_from_file_location(
                "build_source_pack", Path(__file__).with_name("build-source-pack.py")
            )
            pack_mod = importlib.util.module_from_spec(pack_spec)
            pack_spec.loader.exec_module(pack_mod)
            pack_mod.build_pack(repo, temporary / "source.pack")
        shutil.copytree(dist / "web", temporary / "web")
        shutil.copytree(postgres, temporary / "postgres", symlinks=True)
        for file in (temporary / "postgres").rglob("*"):
            if file.is_symlink() and not file.resolve().is_relative_to(temporary.resolve()):
                raise ValueError("PostgreSQL bundle has a link outside its install folder")
        for folder in schema:
            target = temporary / "schema" / folder
            target.mkdir(parents=True)
            for file in sorted((repo / folder).iterdir()):
                if file.is_file() and file.name.endswith((".sql", ".mjs")):
                    shutil.copy2(file, target / file.name)
        if windows:
            # The Windows uninstaller is the installer's own; uninstall.py is POSIX-only.
            stage_windows_openssl(temporary, windows_openssl)
            stage_windows_runtime(temporary, windows_runtime)
            # PostgreSQL's extension build kit ships regression-test programs that Moss never
            # runs. They import the Visual C++ runtime with no copy beside them.
            for program in (temporary / "postgres/lib/pgxs/src/test").rglob("*.exe"):
                program.unlink()
        else:
            shutil.copy2(Path(__file__).with_name("uninstall.py"), temporary / "uninstall.py")
        if server_runtime or desktop_runtime:
            stage_runtime(temporary, openssl, ca_bundle, desktop_runtime)
        # No source folders, instance data, credentials or toolchain caches are copied.
        entries = {}
        for file in sorted(temporary.rglob("*")):
            if file.is_symlink():
                resolved = file.resolve()
                if not resolved.is_relative_to(temporary.resolve()):
                    raise ValueError("PostgreSQL bundle has a link outside its install folder")
            if file.is_file():
                entries[file.relative_to(temporary).as_posix()] = hashlib.sha256(file.read_bytes()).hexdigest()
        (temporary / "install-manifest.json").write_text(json.dumps({"format": 1, "signed": False, "files": entries}, indent=2) + "\n")
        temporary.rename(out)
    finally:
        if temporary.exists():
            shutil.rmtree(temporary)


def stage_windows_openssl(stage: Path, source: Path) -> None:
    """Place the bundled OpenSSL, its Apache licence and its provenance note in <stage>/openssl.

    `source` is the folder build-openssl.py produced. Only the program, its runtime
    libraries, the licence and the source note are copied. The config file is Moss's own, so
    the host's OpenSSL configuration and any OpenSSL on the search path play no part.
    """
    target = stage / "openssl"
    target.mkdir()
    shutil.copy2(source / "bin/openssl.exe", target / "openssl.exe")
    for name in ("LICENSE.txt", "SOURCE.txt"):
        shutil.copy2(source / name, target / name)
    # Runtime libraries the program needs beside it (the Visual C++ runtime).
    for library in sorted((source / "bin").glob("*.dll")):
        shutil.copy2(library, target / library.name)
    (target / "openssl.cnf").write_text("# Moss local certificate generation uses the default provider.\n")


def stage_windows_runtime(stage: Path, source: Path) -> None:
    """Place Microsoft's redistributable Visual C++ runtime DLLs beside the Moss programs.

    A fresh Windows has no Visual C++ runtime, and the programs import it. The copy sits in the
    same folder as moss-app, moss-server, moss-db and moss-launcher, so Windows loads it from
    there. `source` is the x64 Microsoft.VC*.CRT folder of the Visual Studio build tools.
    """
    for library in sorted(source.glob("*.dll")):
        shutil.copy2(library, stage / library.name)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("dist", "postgres", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--linux-server-runtime", action="store_true",
                        help="Include linked app/server ELF libraries and OpenSSL/CA files (not WebKit helpers/resources)")
    parser.add_argument("--linux-desktop-runtime", action="store_true",
                        help="Also stage WebKit fixed-path target-root payload, GIO TLS, schemas, MIME and fonts; not an installer")
    parser.add_argument("--windows", action="store_true", default=os.name == "nt",
                        help="Stage Windows programs (.exe) and the bundled OpenSSL; the default on Windows")
    parser.add_argument("--macos", action="store_true", default=sys.platform == "darwin",
                        help="Stage macOS programs (omitting Linux-only moss-confine); the default on macOS")
    parser.add_argument("--windows-openssl", type=Path,
                        help="Folder built by windows-packages/build-openssl.py")
    parser.add_argument("--windows-runtime", type=Path,
                        help="x64 Microsoft.VC*.CRT folder of the Visual Studio redistributable runtime")
    parser.add_argument("--openssl", type=Path, default=Path("/usr/bin/openssl"))
    parser.add_argument("--ca-bundle", type=Path, default=Path("/etc/ssl/certs/ca-certificates.crt"))
    parser.add_argument("--updater", type=Path, help="Include the built moss-update executable")
    args = parser.parse_args()
    stage(args.dist.resolve(), args.postgres.resolve(), args.out.resolve(),
          args.linux_server_runtime, args.openssl.resolve(), args.ca_bundle.resolve(),
          desktop_runtime=args.linux_desktop_runtime, windows=args.windows,
          windows_openssl=args.windows_openssl.resolve() if args.windows_openssl else None,
          windows_runtime=args.windows_runtime.resolve() if args.windows_runtime else None,
          updater=args.updater.resolve() if args.updater else None,
          macos=args.macos and not args.windows)
    print("Staged unsigned Moss app, server, database supervisor, PostgreSQL and schema")


if __name__ == "__main__":
    main()
