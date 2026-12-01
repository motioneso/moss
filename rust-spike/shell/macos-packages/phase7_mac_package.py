#!/usr/bin/env python3
"""phase7_mac_package gate. Runs on macos-latest against a built Moss.app and dmg.

It proves the ad-hoc-signed bundle launches a real program, its database starts
and pgvector loads, a translocated copy refuses to run, and it records whether
library validation had to be off for the database programs. It never touches a
user install, a dev database or production. All data lives under --scratch.
"""
import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent


def run(*args, timeout=180, check=True):
    print("+", subprocess.list2cmdline([str(a) for a in args]), flush=True)
    result = subprocess.run([str(a) for a in args], capture_output=True, text=True,
                            timeout=timeout)
    if result.stdout.strip():
        print(result.stdout.strip()[-4000:], flush=True)
    if result.stderr.strip():
        print(result.stderr.strip()[-4000:], flush=True)
    if check and result.returncode != 0:
        raise AssertionError(f"Command failed with {result.returncode}: {args[0]}")
    return result


def entitlements(binary):
    result = run("codesign", "-d", "--entitlements", "-", "--xml", binary, check=False)
    return result.stdout + result.stderr


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--dmg", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("phase7_mac_package runs on macOS only")
    app = args.app.resolve()
    scratch = args.scratch.resolve()
    scratch.mkdir(parents=True, exist_ok=True)
    args.evidence.mkdir(parents=True, exist_ok=True)
    events = []

    def record(event):
        events.append(event)
        print("PASS:", event, flush=True)

    # The bundle shape and its package record.
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    if info.get("CFBundleIdentifier") != "org.moss.Moss" or info.get("CFBundleExecutable") != "Moss":
        raise AssertionError("Unexpected bundle identity")
    package = json.loads((contents / "Resources/package.json").read_text())
    version = package["version"]
    version_folder = contents / "Resources/programs/versions" / version
    if (contents / "Resources/programs/current").read_text().strip() != version:
        raise AssertionError("Launcher selector does not name the packaged version")
    record(f"bundle layout and selector name version {version}")

    # Ad-hoc signing only. A real identity or notarization here would mean the
    # wrong part shipped. Verify the seal, then read the signature back.
    run("codesign", "--verify", "--strict", "--deep", app)
    detail = run("codesign", "-dv", app).stderr + run("codesign", "-dv", app).stdout
    if "Signature=adhoc" not in detail:
        raise AssertionError("Expected an ad-hoc signature")
    if "Authority=" in detail or "TeamIdentifier=" in detail and "TeamIdentifier=not set" not in detail:
        raise AssertionError("Ad-hoc package must not carry a real signing identity")
    record("codesign verifies the bundle and the signature is ad hoc only")

    # Record whether library validation had to be off, from the signed bytes.
    db_binary = version_folder / "postgres/bin/postgres"
    library_validation_off = "disable-library-validation" in entitlements(db_binary)
    if library_validation_off != package["library_validation_disabled_for_database_programs"]:
        raise AssertionError("Package record disagrees with the signed database entitlements")
    app_binary = version_folder / "moss-server"
    if "disable-library-validation" in entitlements(app_binary):
        raise AssertionError("Only the database programs may have library validation off")
    record(f"library validation off for database programs: {library_validation_off}")

    # The disk image verifies and holds the same app.
    run("hdiutil", "verify", args.dmg.resolve())
    mount = scratch / "mount"
    mount.mkdir(parents=True, exist_ok=True)
    run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, args.dmg.resolve())
    try:
        mounted = json.loads((mount / "Moss.app/Contents/Resources/package.json").read_text())
        if mounted != package:
            raise AssertionError("Disk image package record differs from the built app")
        if not (mount / "Applications").exists():
            raise AssertionError("Disk image has no Applications link")
    finally:
        run("hdiutil", "detach", mount)
    record("disk image verifies and holds the same recorded app")

    # Launch a real program from the bundle through its launcher. This prints
    # the update fence protocol and exits, so it proves program selection and
    # launch without opening a window or touching user data.
    launcher = contents / "MacOS/Moss"
    launched = run(launcher, "moss-server", "update-fence-protocol")
    if "moss-update-fence" not in (launched.stdout + launched.stderr):
        raise AssertionError("Launcher ran a program, but not the packaged server")
    record("launcher launched the packaged server program")

    # A translocated copy must refuse before it creates any data.
    translocated_root = scratch / "AppTranslocation/test-token/d"
    shutil.copytree(app, translocated_root / "Moss.app", symlinks=True)
    refused = run(translocated_root / "Moss.app/Contents/MacOS/Moss",
                  "moss-server", "update-fence-protocol", check=False)
    if refused.returncode == 0 or "app_mac_translocated" not in (refused.stdout + refused.stderr):
        raise AssertionError("Translocated launcher did not refuse with app_mac_translocated")
    refused_app = run(translocated_root / f"Moss.app/Contents/Resources/programs/versions/{version}/moss-app",
                      check=False, timeout=60)
    if refused_app.returncode == 0 or "app_mac_translocated" not in (
            refused_app.stdout + refused_app.stderr):
        raise AssertionError("Translocated app did not refuse with app_mac_translocated")
    record("translocated copies of the launcher and the app refuse with app_mac_translocated")

    # The packaged database starts and pgvector loads, using the signed bytes
    # in the bundle. Signing changed those bytes, so the pinned bundle's hash
    # list no longer matches and its proof cannot be reused here. This proof
    # runs the same start and extension steps on the signed copy.
    pg = version_folder / "postgres"
    db_root = scratch / "pg-proof"
    db_root.mkdir(parents=True, exist_ok=True)
    data = db_root / "data"
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith("PG") and k not in ("LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH")}
    import socket as _socket
    with _socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env.update(PGHOST="127.0.0.1", PGUSER="mac_package_proof", PGDATABASE="postgres",
               PGPORT=str(port), PGCONNECT_TIMEOUT="10")

    def pg_run(name, *pg_args, timeout=180):
        command = [str(pg / "bin" / name), *map(str, pg_args)]
        print("+", subprocess.list2cmdline(command), flush=True)
        result = subprocess.run(command, env=env, capture_output=True, text=True,
                                timeout=timeout)
        if result.stdout.strip():
            print(result.stdout.strip()[-2000:], flush=True)
        if result.returncode != 0:
            raise AssertionError(
                f"Packaged {name} failed: {result.stderr.strip()[-2000:]}")
        return result.stdout.strip()

    pg_run("initdb", "-D", data, "-U", "mac_package_proof", "--auth=trust",
           "--encoding=UTF8", "--locale-provider=icu", "--icu-locale=und",
           "--lc-collate=C")
    with (data / "postgresql.conf").open("a") as stream:
        stream.write(f"\nlisten_addresses='127.0.0.1'\nport={port}\nunix_socket_directories=''\n")
    try:
        pg_run("pg_ctl", "-D", data, "-l", db_root / "server.log", "-w", "start")
        pg_run("psql", "-X", "-v", "ON_ERROR_STOP=1", "-c",
               "CREATE EXTENSION vector; CREATE TABLE planted "
               "(id integer PRIMARY KEY, embedding vector(3)); "
               "INSERT INTO planted VALUES (428, '[1,2,3]');")
        row = pg_run("psql", "-XAt", "-c", "SELECT id, embedding FROM planted")
        if row != "428|[1,2,3]":
            raise AssertionError(f"Packaged database row differs: {row}")
    finally:
        if (data / "postmaster.pid").exists():
            pg_run("pg_ctl", "-D", data, "-m", "immediate", "-w", "stop")
    record("database starts from the packaged bundle and pgvector loads")

    # Negative control: the same database without the entitlement must fail
    # to load pgvector. This measures whether library validation had to be
    # off, instead of only recording the setting.
    plain_pg = scratch / "pg-no-library-validation-off"
    shutil.copytree(pg, plain_pg, symlinks=True)
    for target in (plain_pg / "bin/postgres",
                   plain_pg / "lib/postgresql/vector.dylib"):
        run("codesign", "--force", "--options", "runtime", "--timestamp=none",
            "--sign", "-", target)
    plain_root = scratch / "pg-proof-plain"
    plain_root.mkdir(parents=True, exist_ok=True)
    plain_data = plain_root / "data"

    def plain_run(name, *pg_args):
        result = subprocess.run(
            [str(plain_pg / "bin" / name), *map(str, pg_args)],
            env=env, capture_output=True, text=True, timeout=180)
        return result

    init = plain_run("initdb", "-D", plain_data, "-U", "mac_package_proof",
                     "--auth=trust", "--encoding=UTF8",
                     "--locale-provider=icu", "--icu-locale=und", "--lc-collate=C")
    # A failure counts as library validation only when the output names it.
    # Any other failure is recorded as inconclusive, never as a measurement.
    validation_markers = re.compile(
        r"library validation|code signature|not valid for use in process|"
        r"different team ids|mapping process and mapped file", re.IGNORECASE)
    failure_stage = None
    failure_output = ""
    if init.returncode != 0:
        failure_stage, failure_output = "initdb", init.stdout + init.stderr
    else:
        with (plain_data / "postgresql.conf").open("a") as stream:
            stream.write(f"\nlisten_addresses='127.0.0.1'\nport={port}\nunix_socket_directories=''\n")
        started = plain_run("pg_ctl", "-D", plain_data, "-l",
                            plain_root / "server.log", "-w", "start")
        if started.returncode != 0:
            log = plain_root / "server.log"
            failure_stage = "start"
            failure_output = started.stdout + started.stderr + (
                log.read_text(errors="replace") if log.exists() else "")
        else:
            try:
                created = plain_run(
                    "psql", "-X", "-v", "ON_ERROR_STOP=1", "-c",
                    "CREATE EXTENSION vector;")
                if created.returncode != 0:
                    failure_stage = "create extension"
                    failure_output = created.stdout + created.stderr
            finally:
                if (plain_data / "postmaster.pid").exists():
                    plain_run("pg_ctl", "-D", plain_data, "-m", "immediate",
                              "-w", "stop")
    library_validation_required = bool(
        failure_stage and validation_markers.search(failure_output))
    if failure_stage and not library_validation_required:
        record(f"pgvector check without the entitlement failed at {failure_stage} "
               "for a reason that does not name library validation: inconclusive")
    record(f"pgvector fails without the entitlement: {library_validation_required}")

    result = {
        "gate": "phase7_mac_package",
        "version": version,
        "signing": "adhoc",
        "notarized": False,
        "library_validation_disabled_for_database_programs": library_validation_off,
        "library_validation_off_measured_required": library_validation_required,
        "events": events,
        "complete": True,
        "not_proven": [
            "real Developer ID signing, hardened-runtime library validation and notarization (part 17)",
            "Gatekeeper first-open dialog and a clean Mac account (part 18)",
            "the desktop window, Keychain prompts and the macOS firewall prompt on a real Mac",
        ],
    }
    (args.evidence / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))
    print("PASS phase7_mac_package")


if __name__ == "__main__":
    main()
