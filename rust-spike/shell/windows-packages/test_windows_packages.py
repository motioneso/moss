#!/usr/bin/env python3
"""Contract tests for the Windows package builder. They run on any OS.

They use a fake staged release and prove the payload layout, the version selector, the
installer script's privilege and uninstall rules, the path budget and the refusal rules.
They do not prove that Inno Setup compiles the script, that the installer runs or that a
standard user can use it. The phase7_windows_package gate proves those on windows-latest.
"""
import hashlib
import importlib.util
import json
import re
from pathlib import Path
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("moss_win_build", HERE / "build.py")
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)

LICENCE = b"Apache License\nVersion 2.0, January 2004\n"


def fake_stage(root):
    stage = root / "staged"
    files = {}

    def put(name, data=b"MZ" + b"\0" * 64):
        target = stage / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        files[name] = hashlib.sha256(data).hexdigest()

    for name in BUILD.PROGRAMS:
        put(name)
    for name in BUILD.DB_PROGRAMS:
        put(f"postgres/bin/{name}")
    put("postgres/lib/vector.dll")
    put("postgres/share/extension/vector.control", b"comment = 'fake'\n")
    put("openssl/openssl.exe")
    put("openssl/openssl.cnf", b"# default provider\n")
    put("openssl/LICENSE.txt", LICENCE)
    put("openssl/SOURCE.txt", b"OpenSSL 3.5.10 built from the pinned archive\nsha256 0\n")
    put("web/index.html", b"<title>Moss</title>\n")
    (stage / "install-manifest.json").write_text(
        json.dumps({"format": 1, "signed": False, "files": files}) + "\n")
    return stage


class WindowsPackageTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="moss-win-test-")
        self.root = Path(self.temporary.name)
        self.stage = fake_stage(self.root)

    def tearDown(self):
        self.temporary.cleanup()

    def payload(self, version="7.0.0"):
        return BUILD.layout(self.root / "out", self.stage, version)

    def test_layout_holds_launcher_selector_and_one_version(self):
        payload = self.payload()
        self.assertEqual((payload / "current").read_text(encoding="utf-8"), "7.0.0\n")
        self.assertTrue((payload / "moss-launcher.exe").is_file())
        version = payload / "versions/7.0.0"
        for name in BUILD.PROGRAMS:
            self.assertTrue((version / name).is_file())
        self.assertTrue((version / "install-manifest.json").is_file())
        self.assertEqual([p.name for p in (payload / "versions").iterdir()], ["7.0.0"])

    def test_bundled_openssl_ships_with_licence_and_source_note(self):
        version = self.payload() / "versions/7.0.0/openssl"
        for name in BUILD.OPENSSL_FILES:
            self.assertTrue((version / name).is_file(), name)

    def test_package_record_says_unsigned_per_user_no_elevation(self):
        record = json.loads((self.payload() / "package.json").read_text(encoding="utf-8"))
        self.assertIs(record["signed"], False)
        self.assertIs(record["per_user"], True)
        self.assertIs(record["elevation_required"], False)
        self.assertEqual(record["data_folder"], "%LOCALAPPDATA%\\Moss")

    def test_stage_without_openssl_licence_is_refused(self):
        self.refuse("openssl/LICENSE.txt")

    def test_stage_without_openssl_program_is_refused(self):
        self.refuse("openssl/openssl.exe")

    def test_stage_without_pgvector_is_refused(self):
        self.refuse("postgres/lib/vector.dll")

    def test_stage_without_launcher_is_refused(self):
        self.refuse("moss-launcher.exe")

    def refuse(self, name):
        manifest_path = self.stage / "install-manifest.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        del manifest["files"][name]
        manifest_path.write_text(json.dumps(manifest))
        with self.assertRaisesRegex(ValueError, "Missing staged file"):
            BUILD.validate(self.stage)

    def test_licence_without_apache_text_is_refused(self):
        file = self.stage / "openssl/LICENSE.txt"
        file.write_bytes(b"not a licence\n")
        manifest_path = self.stage / "install-manifest.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest["files"]["openssl/LICENSE.txt"] = hashlib.sha256(b"not a licence\n").hexdigest()
        manifest_path.write_text(json.dumps(manifest))
        with self.assertRaisesRegex(ValueError, "licence"):
            BUILD.validate(self.stage)

    def test_tampered_file_and_signed_manifest_are_refused(self):
        (self.stage / "web/index.html").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            BUILD.validate(self.stage)
        manifest_path = self.stage / "install-manifest.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest["signed"] = True
        manifest_path.write_text(json.dumps(manifest))
        with self.assertRaisesRegex(ValueError, "unsigned"):
            BUILD.validate(self.stage)

    def test_manifest_cannot_name_a_file_outside_the_stage(self):
        manifest_path = self.stage / "install-manifest.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest["files"]["../outside.exe"] = "0" * 64
        manifest_path.write_text(json.dumps(manifest))
        with self.assertRaises(ValueError):
            BUILD.validate(self.stage)

    def test_script_installs_per_user_with_no_elevation_escape(self):
        text = BUILD.script(self.payload(), self.root / "out", "7.0.0")
        self.assertIn("PrivilegesRequired=lowest", text)
        # A wizard switch to all-users mode would let a person trigger an elevation prompt.
        self.assertNotIn("PrivilegesRequiredOverridesAllowed", text)
        self.assertNotRegex(text, r"(?i)\{(?:commonpf|pf|autopf|commonappdata|sys)\b[^}]*\}\\Moss")
        self.assertNotIn("HKLM", text)
        self.assertNotIn("HKEY_LOCAL_MACHINE", text)
        self.assertNotIn("{commonpf", text)
        self.assertIn("DefaultDirName={code:InstallFolder}", text)
        self.assertIn("\\Programs\\Moss", text)

    def test_script_never_deletes_the_data_folder_or_the_whole_install_folder(self):
        text = BUILD.script(self.payload(), self.root / "out", "7.0.0")
        section = text.split("[UninstallDelete]")[1].split("[Code]")[0]
        for line in section.splitlines():
            if line.startswith("Type: filesandordirs"):
                self.assertNotRegex(line, r'Name: "\{app\}"\s*$')
        self.assertNotIn("filesandordirs; Name: \"{app}\"", section)
        self.assertNotIn("{localappdata}\\Moss", section)
        self.assertIn("service-remove", text)
        self.assertIn("uninstall-cleanup.ps1", text)

    def test_script_refuses_a_folder_holding_or_inside_the_data_folder(self):
        text = BUILD.script(self.payload(), self.root / "out", "7.0.0")
        self.assertIn("function PrepareToInstall(var NeedsRestart: Boolean): String;", text)
        self.assertIn("not Moss''s data folder", text)

    def test_admin_script_only_for_the_control(self):
        payload = self.payload()
        admin = BUILD.script(payload, self.root / "out", "7.0.0", "admin")
        self.assertIn("PrivilegesRequired=admin", admin)
        with self.assertRaises(ValueError):
            BUILD.script(payload, self.root / "out", "7.0.0", "poweruser")
        control = BUILD.control_script(self.root, self.root / "out")
        self.assertIn("PrivilegesRequired=admin", control)
        self.assertIn("OutputBaseFilename=Moss-admin-control", control)
        files = control.split("[Files]")[1].split("[UninstallDelete]")[0]
        self.assertNotIn("versions", files)

    def test_bad_version_is_refused(self):
        payload = self.payload()
        for version in ("7", "../7.0.0", "7.0", "latest"):
            with self.assertRaises(ValueError):
                BUILD.script(payload, self.root / "out", version)

    def test_cleanup_script_scopes_every_action_to_the_install_folder(self):
        text = (HERE / "uninstall-cleanup.ps1").read_text(encoding="utf-8")
        self.assertIn("StartsWith($prefix", text)
        self.assertNotRegex(text, r"Remove-Item(?!Property)")
        self.assertNotIn("HKLM", text)
        self.assertIn("unins*", text)

    def test_path_budget_for_a_sixty_character_user_path(self):
        payload = self.payload()
        longest = BUILD.check_path_budget(payload)
        relative = BUILD.longest_relative_path(payload)
        self.assertEqual(longest, 60 + len(BUILD.INSTALL_SUFFIX) + 1 + relative)
        self.assertLess(longest, 260)

    def test_path_budget_fails_when_a_file_is_too_deep(self):
        payload = self.payload()
        deep = payload / "versions/7.0.0/" / "/".join(["d" * 40] * 5) / "file.txt"
        deep.parent.mkdir(parents=True)
        deep.write_text("x")
        with self.assertRaisesRegex(ValueError, "Windows allows"):
            BUILD.check_path_budget(payload)

    def test_iscc_missing_gives_a_clear_refusal(self):
        if BUILD.os.name != "nt":
            with self.assertRaisesRegex(ValueError, "ISCC.exe"):
                BUILD.find_iscc()


    def test_gate_refuses_administrator_and_checks_the_machine_wide_places(self):
        gate = (HERE / "phase7_windows_package.py").read_text(encoding="utf-8")
        self.assertIn('check(not is_admin(),', gate)
        self.assertIn("KEY_WOW64_64KEY", gate)
        self.assertIn("KEY_WOW64_32KEY", gate)
        self.assertIn("Program Files", gate)
        self.assertIn('raise GateFailure(f"install step failed', gate)
        self.assertIn("prepare_start_menu()", gate)
        self.assertIn("which is not the profile of account", gate)
        self.assertIn("USERPROFILE = $home_dir", (HERE / "phase7-windows-package.ps1").read_text(encoding="utf-8"))
        self.assertIn('"Programs"', gate)

    def test_buttons_driver_stays_non_fatal_for_the_supervisor_and_fatal_when_strict(self):
        script = (HERE.parent / "tools" / "windows-buttons-inner.ps1").read_text(encoding="utf-8")
        self.assertIn("$undriveable -and -not $Strict", script)
        self.assertIn("-and -not $script:sawPage", script)
        self.assertIn("$script:exitCode = 3", script)

    def test_buttons_driver_only_names_buttons_and_screens_the_app_has(self):
        script = (HERE.parent / "tools" / "windows-buttons-inner.ps1").read_text(encoding="utf-8")
        assets = HERE.parent / "connect" / "assets"
        page = (assets / "connect.js").read_text(encoding="utf-8") + (assets / "app.js").read_text(encoding="utf-8")
        labels = set(re.findall(r"\bClick '([^']+)'", script)) | {"Start", "Open"}
        for label in labels:
            self.assertRegex(page, r'(button\(|choice\(|strong", \{\}, )"%s"' % re.escape(label), f"the app has no button {label!r}")
        for screen in set(re.findall(r"Wait-Screen '([^']+)'", script)) | {"recovery-key", "disk"}:
            self.assertRegex(page, r'(^|\n)\s*"?%s"?: ' % re.escape(screen), f"the app has no screen {screen!r}")
        self.assertIn("Pass-RecoveryCheck", script)
        self.assertLess(script.index("Wait-Screen 'disk'"), script.index("Pass-RecoveryCheck\n    $first"))

    def test_wrapper_requires_the_control_to_fail_at_the_install_step(self):
        wrapper = (HERE / "phase7-windows-package.ps1").read_text(encoding="utf-8")
        self.assertIn("Moss-admin-control.exe", wrapper)
        self.assertRegex(wrapper, r"\$expected = if \(\$negative\) \{ 1 \} else \{ 0 \}")
        self.assertIn("-SimpleMatch 'install step failed'", wrapper)
        self.assertIn("Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545')", wrapper)
        self.assertIn("GITHUB_ACTIONS", wrapper)


if __name__ == "__main__":
    unittest.main()
