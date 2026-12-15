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
import shutil
import struct
import sys
from pathlib import Path
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("moss_win_build", HERE / "build.py")
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)

RSPEC = importlib.util.spec_from_file_location("moss_runtime_imports", HERE / "runtime_imports.py")
RUNTIME = importlib.util.module_from_spec(RSPEC)
RSPEC.loader.exec_module(RUNTIME)


def pe_with_imports(names):
    """A minimal 64-bit PE file whose import table names the given DLLs."""
    data = bytearray(2048)
    data[:2] = b"MZ"
    put = lambda fmt, offset, *values: struct.pack_into("<" + fmt, data, offset, *values)
    put("I", 0x3c, 0x80)
    data[0x80:0x84] = b"PE\0\0"
    put("H", 0x86, 1)
    put("H", 0x94, 240)
    optional = 0x98
    put("H", optional, 0x20b)
    put("Q", optional + 24, 0x400000)
    put("I", optional + 60, 512)
    directories = optional + 112
    put("I", directories - 4, 16)
    put("II", directories + 8, 0x1000, (len(names) + 1) * 20)
    put("IIII", optional + 240 + 8, 1536, 0x1000, 1536, 512)
    for i, name in enumerate(names):
        name_at = 1024 + i * 128
        put("IIIII", 512 + i * 20, 0, 0, 0, 0x1000 + name_at - 512, 0)
        data[name_at:name_at + len(name) + 1] = name.encode("ascii") + b"\0"
    return bytes(data)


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
    put("vcruntime140.dll")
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

    def test_windows_build_embeds_the_offline_first_party_bundle(self):
        build = (HERE / "ci-build.ps1").read_text(encoding="utf-8")
        workflow = (HERE.parents[2] / ".github/workflows/rust-phase7-windows-package.yml").read_text()
        self.assertIn("wasm32-wasip2", workflow)
        self.assertLess(build.index("build-native-bundle.py"), build.index("Step 'programs'"))
        self.assertLess(build.index("$env:MOSS_COMPILED_BUNDLE ="), build.index("Step 'programs'"))
        self.assertIn("release/compiled_bundle.rs", build)
        self.assertIn("Get-Item $env:MOSS_COMPILED_BUNDLE", build)

    def test_windows_release_requires_and_installs_the_desktop_updater(self):
        self.assertTrue((self.payload() / "versions/7.0.0/moss-update.exe").is_file())
        self.refuse("moss-update.exe")

    def test_windows_stage_copies_the_updater_and_refuses_its_absence(self):
        spec = importlib.util.spec_from_file_location("moss_stage_install", HERE.parent / "tools" / "stage-install.py")
        module = importlib.util.module_from_spec(spec)
        sys.path.insert(0, str(HERE.parent / "tools"))
        try:
            spec.loader.exec_module(module)
        finally:
            sys.path.remove(str(HERE.parent / "tools"))
        dist, pg, openssl, crt = [self.root / name for name in ("dist", "pg", "openssl", "crt")]
        for folder in (dist, pg, openssl, crt):
            folder.mkdir()
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher", "moss-update", "moss-runner", "moss-tool-gateway"):
            (dist / (name + ".exe")).write_bytes(b"program")
        (dist / "web").mkdir()
        (dist / "web/index.html").write_text("page")
        for name in (*[f"bin/{n}" for n in BUILD.DB_PROGRAMS],
                     "lib/vector.dll", "share/extension/vector.control"):
            target = pg / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(b"database fixture")
        (openssl / "bin").mkdir()
        (openssl / "bin/openssl.exe").write_bytes(b"program")
        (openssl / "LICENSE.txt").write_bytes(LICENCE)
        (openssl / "SOURCE.txt").write_text("OpenSSL test fixture")
        (crt / "vcruntime140.dll").write_bytes(b"runtime fixture")
        staged = self.root / "complete-stage"
        module.stage(dist, pg, staged, windows=True, windows_openssl=openssl, windows_runtime=crt)
        self.assertEqual((staged / "moss-update.exe").read_bytes(), b"program")
        BUILD.validate(staged)
        (dist / "moss-update.exe").unlink()
        refused = self.root / "incomplete-stage"
        with self.assertRaisesRegex(ValueError, "Missing executable: moss-update"):
            module.stage(dist, pg, refused, windows=True, windows_openssl=openssl, windows_runtime=crt)
        self.assertFalse(refused.exists())

    def test_the_root_launcher_gets_the_runtime_beside_it_and_the_installer_installs_it(self):
        payload = self.payload()
        self.assertTrue((payload / "vcruntime140.dll").is_file())
        self.assertTrue((payload / "versions/7.0.0/vcruntime140.dll").is_file())
        script = (HERE / "moss.iss.in").read_text(encoding="utf-8")
        self.assertIn('Source: "*.dll"; DestDir: "{app}"; Flags: ignoreversion', script)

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

    def test_stage_without_the_chat_runner_is_refused(self):
        self.refuse("moss-runner.exe")

    def test_stage_without_the_tool_gateway_is_refused(self):
        self.refuse("moss-tool-gateway.exe")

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

    def test_cleanup_script_matches_paths_the_launcher_registers_in_extended_form(self):
        text = (HERE / "uninstall-cleanup.ps1").read_text(encoding="utf-8")
        self.assertEqual(text.count(".Replace('\\\\?\\', '')"), 2)

    def test_uninstall_removes_the_instance_registry_beside_the_programs(self):
        text = BUILD.script(self.payload(), self.root / "out", "7.0.0")
        section = text.split("[UninstallDelete]")[1].split("[Code]")[0]
        self.assertIn('Name: "{app}\\instances"', section)
        self.assertIn('Name: "{app}\\instances.lock"', section)

    def test_gate_run_returns_when_the_program_exits_even_if_a_child_keeps_its_output_open(self):
        import os
        import signal
        import time
        import types
        sys.modules.setdefault("winreg", types.ModuleType("winreg"))
        spec = importlib.util.spec_from_file_location("moss_gate", HERE / "phase7_windows_package.py")
        gate = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gate)
        scratch = Path(tempfile.mkdtemp(prefix="moss-gate-run-"))
        pid_file = scratch / "child.pid"
        # The long-lived child records its pid and runs from outside the source tree, so nothing
        # it holds can block removing the tree this test runs from.
        child = ("import os, subprocess, sys; "
                 f"p = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)'], cwd={str(scratch)!r}); "
                 f"open({str(pid_file)!r}, 'w').write(str(p.pid)); print('started')")
        here = os.getcwd()
        os.chdir(scratch)
        try:
            began = time.monotonic()
            code, output = gate.run([sys.executable, "-c", child], dict(os.environ), 60)
            self.assertLess(time.monotonic() - began, 15)
            self.assertEqual(code, 0)
            self.assertIn("started", output)
            code, _ = gate.run([sys.executable, "-c", "import sys; sys.exit(3)"], dict(os.environ), 60)
            self.assertEqual(code, 3)
        finally:
            os.chdir(here)
            if pid_file.exists():
                pid = int(pid_file.read_text())
                if os.name == "nt":
                    import subprocess
                    subprocess.run(["taskkill.exe", "/PID", str(pid), "/T", "/F"], capture_output=True)
                else:
                    try:
                        os.kill(pid, signal.SIGKILL)
                    except OSError:
                        pass
                # Wait until the child is gone so it holds nothing when the scratch folder goes.
                deadline = time.monotonic() + 15
                while time.monotonic() < deadline and self.process_alive(pid):
                    time.sleep(0.1)
            shutil.rmtree(scratch, ignore_errors=True)

    @staticmethod
    def process_alive(pid):
        import os
        if os.name == "nt":
            import ctypes
            handle = ctypes.windll.kernel32.OpenProcess(0x1000, 0, pid)
            if not handle:
                return False
            code = ctypes.c_ulong()
            ctypes.windll.kernel32.GetExitCodeProcess(handle, ctypes.byref(code))
            ctypes.windll.kernel32.CloseHandle(handle)
            return code.value == 259
        try:
            os.kill(pid, 0)
        except OSError:
            return False
        return True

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

    def write_pe(self, name, imports):
        target = self.root / "tree" / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(pe_with_imports(imports))
        return target

    def test_program_needing_the_installed_runtime_is_reported(self):
        self.write_pe("moss-app.exe", ["KERNEL32.dll", "VCRUNTIME140.dll", "api-ms-win-crt-runtime-l1-1-0.dll"])
        self.write_pe("moss-db.exe", ["MSVCP140.dll"])
        found = RUNTIME.missing_runtime(self.root / "tree")
        self.assertEqual(found, [("moss-app.exe", "VCRUNTIME140.dll"), ("moss-db.exe", "MSVCP140.dll")])

    def test_runtime_shipped_beside_the_program_or_in_its_sibling_bin_is_allowed(self):
        self.write_pe("openssl/openssl.exe", ["VCRUNTIME140.dll", "VCRUNTIME140_1.dll"])
        self.write_pe("openssl/vcruntime140.dll", ["KERNEL32.dll"])
        self.write_pe("openssl/vcruntime140_1.dll", ["KERNEL32.dll"])
        self.write_pe("postgres/bin/postgres.exe", ["MSVCP140.dll"])
        self.write_pe("postgres/bin/msvcp140.dll", ["KERNEL32.dll"])
        self.write_pe("postgres/lib/vector.dll", ["MSVCP140.dll"])
        self.assertEqual(RUNTIME.missing_runtime(self.root / "tree"), [])

    def test_a_runtime_copy_elsewhere_does_not_cover_a_program(self):
        self.write_pe("moss-app.exe", ["VCRUNTIME140.dll"])
        self.write_pe("openssl/vcruntime140.dll", ["KERNEL32.dll"])
        self.assertEqual(RUNTIME.missing_runtime(self.root / "tree"), [("moss-app.exe", "VCRUNTIME140.dll")])

    def test_the_installers_own_uninstaller_is_skipped_but_other_unreadable_files_fail(self):
        self.write_pe("moss-launcher.exe", ["KERNEL32.dll"])
        (self.root / "tree" / "unins000.exe").write_bytes(b"MZ" + b"\0" * 200)
        self.write_pe("tool.exe", ["KERNEL32.dll"])
        (self.root / "tree" / "tool.exe").write_bytes(b"MZ" + b"\0" * 200)
        with self.assertRaises(ValueError):
            RUNTIME.missing_runtime(self.root / "tree")
        (self.root / "tree" / "tool.exe").unlink()
        self.assertEqual(RUNTIME.missing_runtime(self.root / "tree"), [])
        # Only the installer's own uninstaller at the install folder is skipped.
        (self.root / "tree" / "versions").mkdir()
        (self.root / "tree" / "versions" / "unins000.exe").write_bytes(b"MZ" + b"\0" * 200)
        with self.assertRaises(ValueError):
            RUNTIME.missing_runtime(self.root / "tree")

    def test_windows_own_libraries_are_not_runtime_imports(self):
        self.write_pe("moss-app.exe", ["KERNEL32.dll", "ucrtbase.dll", "api-ms-win-crt-stdio-l1-1-0.dll", "ws2_32.dll"])
        self.assertEqual(RUNTIME.missing_runtime(self.root / "tree"), [])

    def test_programs_ship_the_redistributable_runtime_and_the_gate_reads_the_imports(self):
        build = (HERE / "ci-build.ps1").read_text(encoding="utf-8")
        self.assertNotIn("crt-static", build)
        self.assertLess(build.index("Microsoft.VCRedistVersion.default.txt"), build.index("Step 'programs'"))
        self.assertLess(build.index("Step 'stage and package'"), build.index("--windows-runtime $runtime"))
        self.assertLess(build.index("--windows-runtime $runtime"), build.index("runtime_imports.py"))
        gate = (HERE / "phase7_windows_package.py").read_text(encoding="utf-8")
        self.assertIn("runtime_imports.py", gate)
        self.assertLess(gate.index("runtime_imports.py"), gate.index("start the installed app and press the buttons"))

    def test_windows_staging_puts_the_runtime_beside_the_programs_and_the_check_then_passes(self):
        spec = importlib.util.spec_from_file_location("moss_stage_install", HERE.parent / "tools" / "stage-install.py")
        module = importlib.util.module_from_spec(spec)
        sys.path.insert(0, str(HERE.parent / "tools"))
        try:
            spec.loader.exec_module(module)
        finally:
            sys.path.remove(str(HERE.parent / "tools"))
        crt = self.root / "crt"
        crt.mkdir()
        for name in ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "readme.txt"):
            (crt / name).write_bytes(pe_with_imports(["KERNEL32.dll"]))
        stage = self.root / "stage"
        stage.mkdir()
        module.stage_windows_runtime(stage, crt)
        self.assertEqual(sorted(p.name for p in stage.iterdir()),
                         ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"])
        (stage / "moss-server.exe").write_bytes(pe_with_imports(["MSVCP140.dll", "VCRUNTIME140_1.dll"]))
        self.assertEqual(RUNTIME.missing_runtime(stage), [])
        (stage / "msvcp140.dll").unlink()
        self.assertEqual(RUNTIME.missing_runtime(stage), [("moss-server.exe", "MSVCP140.dll")])

    def test_windows_stage_without_the_runtime_folder_is_refused(self):
        stage = (HERE.parent / "tools" / "stage-install.py").read_text(encoding="utf-8")
        self.assertIn('raise ValueError("A Windows stage needs the Visual C++ runtime folder")', stage)
        self.assertLess(stage.index("stage_windows_openssl(temporary, windows_openssl)"),
                        stage.index("stage_windows_runtime(temporary, windows_runtime)"))
        self.assertLess(stage.index("stage_windows_runtime(temporary, windows_runtime)"), stage.index("install-manifest.json"))

    def test_windows_staging_drops_postgres_regression_test_programs(self):
        stage = (HERE.parent / "tools" / "stage-install.py").read_text(encoding="utf-8")
        windows = stage.index("stage_windows_openssl(temporary, windows_openssl)")
        drop = stage.index('postgres/lib/pgxs/src/test").rglob("*.exe")')
        self.assertLess(windows, drop)
        self.assertLess(drop, stage.index("install-manifest.json"))

    def test_buttons_driver_answers_the_windows_password_prompt_without_logging_it(self):
        script = (HERE.parent / "tools" / "windows-buttons-inner.ps1").read_text(encoding="utf-8")
        self.assertIn("function Answer-PasswordPrompt", script)
        self.assertIn("Answer-PasswordPrompt", script[script.index("function Wait-Screen"):])
        self.assertEqual(re.findall(r"(?i)(?:Log|Write-Host|Write-Output)[^\n]*MOSS_PROOF_PASSWORD", script), [])
        self.assertIn("0x00F5", script)  # presses OK by window message; the prompt exposes no accessibility patterns
        lifecycle = (HERE.parent / "tools" / "windows-lifecycle.ps1").read_text(encoding="utf-8")
        self.assertIn("MOSS_PROOF_PASSWORD", lifecycle)

    def test_gate_hands_the_throwaway_account_password_to_the_driver(self):
        wrapper = (HERE / "phase7-windows-package.ps1").read_text(encoding="utf-8")
        self.assertIn("MOSS_PROOF_PASSWORD = $credential.GetNetworkCredential().Password", wrapper)
        self.assertNotRegex(wrapper, r"(?i)(Write-Host|Write-Output)[^\n]*MOSS_PROOF_PASSWORD")

    def test_wrapper_requires_the_control_to_fail_at_the_install_step(self):
        wrapper = (HERE / "phase7-windows-package.ps1").read_text(encoding="utf-8")
        self.assertIn("Moss-admin-control.exe", wrapper)
        self.assertRegex(wrapper, r"\$expected = if \(\$negative\) \{ 1 \} else \{ 0 \}")
        self.assertIn("-SimpleMatch 'install step failed'", wrapper)
        self.assertIn("Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545')", wrapper)
        self.assertIn("GITHUB_ACTIONS", wrapper)


if __name__ == "__main__":
    unittest.main()
