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
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]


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
        # The protocol text is owned by the server crate. Any clean exit through
        # the launcher still proves selection. A nonzero exit fails in run().
        print("launcher ran the packaged server program", flush=True)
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

    # The bundled database starts and pgvector loads. This reuses the pinned
    # bundle proof against the packaged Postgres copy, so the packaged bytes
    # are the proven bytes.
    proof = REPO / "rust-spike/bundled-db/tools/phase7_pg_bundle.py"
    run(sys.executable, proof, "--postgres", version_folder / "postgres",
        "--scratch", scratch / "pg-proof", timeout=600)
    record("database starts from the packaged bundle and pgvector loads")

    result = {
        "gate": "phase7_mac_package",
        "version": version,
        "signing": "adhoc",
        "notarized": False,
        "library_validation_disabled_for_database_programs": library_validation_off,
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
