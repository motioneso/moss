#!/usr/bin/env python3
"""Guard-removal controls for the Windows package builder.

Each control copies the builder and its installer template into a scratch folder, removes
one protection from the copy, and requires the matching contract test to fail. A test that
still passes with its protection removed does not test that protection.
"""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
FILES = ("build.py", "moss.iss.in", "uninstall-cleanup.ps1", "test_windows_packages.py",
         "phase7_windows_package.py", "phase7-windows-package.ps1", "ci-build.ps1", "runtime_imports.py")

# (name, file, text to find, text to put in its place, test that must then fail)
CONTROLS = [
    ("digest check", "build.py",
     "if hashlib.sha256(file.read_bytes()).hexdigest() != digest:", "if False:",
     "test_tampered_file_and_signed_manifest_are_refused"),
    ("stage inventory escape", "build.py",
     'if Path(name).is_absolute() or ".." in Path(name).parts \\\n'
     "                or not file.resolve().is_relative_to(staged.resolve()):",
     "if False:", "test_manifest_cannot_name_a_file_outside_the_stage"),
    ("openssl licence check", "build.py",
     'if "Apache License" not in licence:', "if False:",
     "test_licence_without_apache_text_is_refused"),
    ("path budget", "build.py", "if longest > PATH_LIMIT:", "if False:",
     "test_path_budget_fails_when_a_file_is_too_deep"),
    ("installer asks for no elevation", "moss.iss.in",
     "PrivilegesRequired=@PRIVILEGES@", "PrivilegesRequired=admin",
     "test_script_installs_per_user_with_no_elevation_escape"),
    ("no all-users switch", "moss.iss.in",
     "UninstallDisplayName=Moss", "PrivilegesRequiredOverridesAllowed=dialog\nUninstallDisplayName=Moss",
     "test_script_installs_per_user_with_no_elevation_escape"),
    ("uninstall leaves the folder alone", "moss.iss.in",
     'Type: dirifempty; Name: "{app}"', 'Type: filesandordirs; Name: "{app}"',
     "test_script_never_deletes_the_data_folder_or_the_whole_install_folder"),
    ("data folder overlap guard", "moss.iss.in",
     "function PrepareToInstall", "function PrepareToInstallUnused",
     "test_script_refuses_a_folder_holding_or_inside_the_data_folder"),
    ("cleanup scoped to the install folder", "uninstall-cleanup.ps1",
     ".StartsWith($prefix,", ".StartsWith('',",
     "test_cleanup_script_scopes_every_action_to_the_install_folder"),
    ("cleanup sees extended-form task paths", "uninstall-cleanup.ps1",
     "$_.Execute.Replace('\\\\?\\', '').StartsWith", "$_.Execute.StartsWith",
     "test_cleanup_script_matches_paths_the_launcher_registers_in_extended_form"),
    ("uninstall removes the instance registry", "moss.iss.in",
     'Type: filesandordirs; Name: "{app}\\instances"\n', "",
     "test_uninstall_removes_the_instance_registry_beside_the_programs"),
    ("gate output goes to a file", "phase7_windows_package.py",
     'stdout=sink,', 'stdout=subprocess.PIPE,',
     "test_gate_run_returns_when_the_program_exits_even_if_a_child_keeps_its_output_open"),
    ("gate refuses an administrator", "phase7_windows_package.py",
     "check(not is_admin(),", "check(True,",
     "test_gate_refuses_administrator_and_checks_the_machine_wide_places"),
    ("gate notices a failed install", "phase7_windows_package.py",
     'raise GateFailure(f"install step failed', 'raise GateFailure(f"install step ok',
     "test_gate_refuses_administrator_and_checks_the_machine_wide_places"),
    ("runtime import check", "runtime_imports.py",
     "if RUNTIME.match(name) and name.casefold() not in shipped:", "if False:",
     "test_program_needing_the_installed_runtime_is_reported"),
    ("runtime copy must sit beside the program", "runtime_imports.py",
     "for folder in (file.parent, file.parent.parent / \"bin\"):", "for folder in (file.parent.parent.parent,):",
     "test_runtime_shipped_beside_the_program_or_in_its_sibling_bin_is_allowed"),
    ("launcher runtime copy", "build.py",
     'shutil.copy2(library, payload / library.name)', 'shutil.copy2(library, payload / "unused" / library.name)',
     "test_the_root_launcher_gets_the_runtime_beside_it_and_the_installer_installs_it"),
    ("installer lists the launcher runtime", "moss.iss.in",
     'Source: "*.dll"; DestDir: "{app}"', 'Source: "*.dllx"; DestDir: "{app}"',
     "test_the_root_launcher_gets_the_runtime_beside_it_and_the_installer_installs_it"),
    ("uninstaller skip", "runtime_imports.py",
     "if file.parent == Path(root) and INSTALLER_UNINSTALLER.match(file.name):", "if False:",
     "test_the_installers_own_uninstaller_is_skipped_but_other_unreadable_files_fail"),
    ("runtime ships beside the programs", "../tools/stage-install.py",
     "shutil.copy2(library, stage / library.name)", "shutil.copy2(library, stage / 'unused' / library.name)",
     "test_windows_staging_puts_the_runtime_beside_the_programs_and_the_check_then_passes"),
    ("build hands staging the runtime folder", "ci-build.ps1",
     "--windows-runtime $runtime", "--windows-runtime-unused $runtime",
     "test_programs_ship_the_redistributable_runtime_and_the_gate_reads_the_imports"),
    ("gate reads the installed imports", "phase7_windows_package.py",
     "runtime_imports.py", "runtime_imports_unused.py",
     "test_programs_ship_the_redistributable_runtime_and_the_gate_reads_the_imports"),
    ("driver answers the password prompt", "phase7-windows-package.ps1",
     "MOSS_PROOF_PASSWORD", "MOSS_PROOF_UNUSED",
     "test_gate_hands_the_throwaway_account_password_to_the_driver"),
    ("control must fail the install", "phase7-windows-package.ps1",
     "-SimpleMatch 'install step failed'", "-SimpleMatch ''",
     "test_wrapper_requires_the_control_to_fail_at_the_install_step"),
]


def main():
    failures = []
    for name, file, anchor, replacement, test in CONTROLS:
        with tempfile.TemporaryDirectory(prefix="moss-win-control-") as temporary:
            # The tests find the staging script at ../tools, so the copy keeps that layout.
            work = Path(temporary) / "windows-packages"
            work.mkdir()
            (Path(temporary) / "tools").mkdir()
            for item in FILES:
                shutil.copy2(HERE / item, work / item)
            for item in ("stage-install.py", "linux_runtime.py"):
                shutil.copy2(HERE.parent / "tools" / item, Path(temporary) / "tools" / item)
            shutil.copy2(HERE.parent.parent / "bundled-db" / "tools" / "bundle_libraries.py", work / "bundle_libraries.py")
            text = (work / file).read_text()
            if anchor not in text:
                failures.append(f"{name}: protection anchor not found in {file}")
                continue
            (work / file).write_text(text.replace(anchor, replacement))
            result = subprocess.run(
                [sys.executable, "-B", "-m", "unittest",
                 f"test_windows_packages.WindowsPackageTests.{test}"],
                cwd=work, capture_output=True, text=True, timeout=120)
            if result.returncode == 0:
                failures.append(f"{name}: {test} passed with the protection removed")
            else:
                print(f"PASS negative control: removing {name} makes {test} fail")
    if failures:
        for failure in failures:
            print(f"FAIL negative control: {failure}")
        return 1
    print("PASS phase7_windows_package negative controls")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
