#!/usr/bin/env python3
"""Contract tests for the macOS package builder. They run on any OS.

They use a fake staged release with Mach-O magic bytes. They prove the layout,
the version selector, the package record and the refusal rules. They do not
prove signing, launching or a database start. Those need a Mac and are proven
by the phase7_mac_package gate on macos-latest.
"""
import hashlib
import os
import importlib.util
import json
from unittest import mock
from pathlib import Path
import plistlib
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("moss_mac_build", HERE / "build.py")
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)

MACHO = b"\xcf\xfa\xed\xfe" + b"\x00" * 64


def fake_stage(root):
    stage = root / "staged"
    files = {}
    def put(name, data=MACHO):
        target = stage / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        files[name] = hashlib.sha256(data).hexdigest()
    for name in BUILD.PROGRAMS:
        put(name)
    for name in BUILD.DB_PROGRAMS:
        put(f"postgres/bin/{name}")
    put("postgres/lib/postgresql/vector.dylib")
    put("postgres/share/postgresql/extension/vector.control", b"comment = 'fake'\n")
    put("web/index.html", b"<title>Moss</title>\n")
    (stage / "install-manifest.json").write_text(
        json.dumps({"format": 1, "signed": False, "files": files}) + "\n")
    return stage


class MacPackageTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="moss-mac-test-")
        self.root = Path(self.temporary.name)
        self.stage = fake_stage(self.root)

    def tearDown(self):
        self.temporary.cleanup()

    def build(self, version="7.0.0"):
        out = self.root / "out"
        app = BUILD.layout(out, self.stage, version)
        return out, app

    def test_layout_holds_launcher_selector_and_one_version(self):
        _, app = self.build()
        contents = app / "Contents"
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        self.assertEqual(info["CFBundleExecutable"], "Moss")
        self.assertEqual(info["CFBundleIdentifier"], "org.moss.Moss")
        self.assertEqual(info["CFBundleShortVersionString"], "7.0.0")
        macos = contents / "MacOS"
        self.assertEqual((macos / "Moss").read_bytes(), MACHO)
        programs = contents / "Resources/programs"
        self.assertEqual((programs / "current").read_text().strip(), "7.0.0")
        # The service looks for its launcher beside the versions folder.
        self.assertEqual((programs / "moss-launcher").read_bytes(), MACHO)
        self.assertTrue(os.access(programs / "moss-launcher", os.X_OK))
        version = programs / "versions/7.0.0"
        for name in BUILD.PROGRAMS:
            self.assertTrue((version / name).is_file(), name)
        for name in BUILD.DB_PROGRAMS:
            self.assertTrue((version / f"postgres/bin/{name}").is_file(), name)
        self.assertTrue((version / "web/index.html").is_file())
        record = json.loads((contents / "Resources/package.json").read_text())
        self.assertEqual(record["signing"], "adhoc")
        self.assertFalse(record["signed"])
        self.assertFalse(record["notarized"])
        self.assertTrue(record["library_validation_disabled_for_database_programs"])
        self.assertEqual(record["database_programs"], sorted(BUILD.DB_PROGRAMS))

    def test_sign_gives_each_program_its_entitlements(self):
        _, app = self.build()
        calls = []

        def fake_run(command, **kwargs):
            calls.append(command)
            return mock.Mock(returncode=0, stdout="", stderr="")

        with mock.patch.object(BUILD.sys, "platform", "darwin"), \
                mock.patch.object(BUILD, "macho_files", lambda root: [
                    app / "Contents/MacOS/Moss",
                    app / "Contents/Resources/programs/versions/7.0.0/moss-server",
                    app / "Contents/Resources/programs/versions/7.0.0/moss-app",
                    app / "Contents/Resources/programs/versions/7.0.0/postgres/bin/initdb"]), \
                mock.patch.object(BUILD.subprocess, "run", fake_run):
            BUILD.sign(app)
        server = next(c for c in calls if c[-1].endswith("moss-server"))
        initdb = next(c for c in calls if c[-1].endswith("initdb"))
        plain = next(c for c in calls if c[-1].endswith("moss-app"))
        self.assertIn("--entitlements", server)
        self.assertIn("--entitlements", initdb)
        self.assertNotIn("--entitlements", plain)
        self.assertNotEqual(server[server.index("--entitlements") + 1], initdb[initdb.index("--entitlements") + 1])

    def test_jit_entitlements_name_both_permissions(self):
        self.assertIn("com.apple.security.cs.allow-jit", BUILD.JIT_ENTITLEMENTS)
        self.assertIn("com.apple.security.cs.allow-unsigned-executable-memory", BUILD.JIT_ENTITLEMENTS)

    def test_database_program_detection_is_scoped_to_postgres_bin(self):
        _, app = self.build()
        macos = app / "Contents/Resources/programs/versions/7.0.0"
        self.assertTrue(BUILD.is_database_program(app, macos / "postgres/bin/postgres"))
        # initdb loads the bundled libpq and is refused under library validation on macOS 26.5.
        self.assertTrue(BUILD.is_database_program(app, macos / "postgres/bin/initdb"))
        self.assertTrue(BUILD.is_database_program(app, macos / "postgres/bin/pg_ctl"))
        self.assertFalse(BUILD.is_database_program(app, macos / "moss-server"))
        # wasmtime generates code at run time, so only the server program gets allow-jit.
        self.assertTrue(BUILD.is_jit_program(app, macos / "moss-server"))
        self.assertFalse(BUILD.is_jit_program(app, macos / "moss-app"))
        self.assertFalse(BUILD.is_jit_program(app, macos / "postgres/bin/postgres"))
        self.assertFalse(BUILD.is_database_program(app, macos / "postgres/lib/postgresql/vector.dylib"))

    def test_macho_listing_finds_programs_and_skips_web_files(self):
        _, app = self.build()
        names = {f.name for f in BUILD.macho_files(app)}
        self.assertIn("moss-app", names)
        self.assertIn("postgres", names)
        self.assertNotIn("index.html", names)

    def test_changed_staged_file_is_refused(self):
        target = self.stage / "moss-server"
        target.write_bytes(MACHO + b"changed")
        with self.assertRaisesRegex(ValueError, "Stage digest mismatch"):
            BUILD.layout(self.root / "out2", self.stage, "7.0.0")

    def test_missing_database_tool_is_refused(self):
        (self.stage / "postgres/bin/pg_dump").unlink()
        with self.assertRaisesRegex(ValueError, "Missing staged database program"):
            BUILD.layout(self.root / "out3", self.stage, "7.0.0")

    def test_inventory_escape_is_refused(self):
        manifest = json.loads((self.stage / "install-manifest.json").read_text())
        manifest["files"]["../escape"] = hashlib.sha256(MACHO).hexdigest()
        (self.stage / "install-manifest.json").write_text(json.dumps(manifest) + "\n")
        with self.assertRaisesRegex(ValueError, "leaves its program folder"):
            BUILD.layout(self.root / "out4", self.stage, "7.0.0")

    def test_stage_without_the_updater_is_refused(self):
        (self.stage / "moss-update").unlink()
        manifest = json.loads((self.stage / "install-manifest.json").read_text())
        del manifest["files"]["moss-update"]
        (self.stage / "install-manifest.json").write_text(json.dumps(manifest) + "\n")
        with self.assertRaisesRegex(ValueError, "Missing staged program: moss-update"):
            BUILD.layout(self.root / "out6", self.stage, "7.0.0")

    def test_linux_only_confine_helper_is_refused(self):
        target = self.stage / "moss-confine"
        target.write_bytes(MACHO)
        manifest = json.loads((self.stage / "install-manifest.json").read_text())
        manifest["files"]["moss-confine"] = hashlib.sha256(MACHO).hexdigest()
        (self.stage / "install-manifest.json").write_text(json.dumps(manifest) + "\n")
        with self.assertRaisesRegex(ValueError, "Linux-only moss-confine"):
            BUILD.layout(self.root / "out5", self.stage, "7.0.0")


if __name__ == "__main__":
    unittest.main()
