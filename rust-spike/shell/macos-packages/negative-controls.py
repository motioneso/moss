#!/usr/bin/env python3
"""Guard-removal controls for the macOS package builder.

Each control copies build.py into a scratch folder, removes one guard from the
copy, and requires the matching contract check to stop failing. A control that
still passes with its guard removed proves the check does not test the guard.
"""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent

CONTROLS = [
    ("digest", "if hashlib.sha256(file.read_bytes()).hexdigest() != digest:",
     "test_changed_staged_file_is_refused"),
    ("inventory", 'if Path(name).is_absolute() or ".." in Path(name).parts \\\n'
     '                or not file.resolve().is_relative_to(staged.resolve()):',
     "test_inventory_escape_is_refused"),
    ("mac-confine", 'if "moss-confine" in manifest["files"] or (staged / "moss-confine").exists():',
     "test_linux_only_confine_helper_is_refused"),
]


def load(path):
    spec = importlib.util.spec_from_file_location("control_build", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main():
    failures = []
    for name, anchor, test in CONTROLS:
        with tempfile.TemporaryDirectory(prefix="moss-mac-control-") as temporary:
            work = Path(temporary)
            source = (HERE / "build.py").read_text()
            if anchor not in source:
                failures.append(f"{name}: guard anchor not found in build.py")
                continue
            (work / "build.py").write_text(source.replace(anchor, "if False:", 1))
            (work / "test_macos_packages.py").write_text(
                (HERE / "test_macos_packages.py").read_text())
            result = subprocess.run(
                [sys.executable, "-m", "unittest", f"test_macos_packages.MacPackageTests.{test}", "-v"],
                cwd=work, capture_output=True, text=True, timeout=120)
            # With the guard removed the test must fail. A pass means the test
            # never exercised the guard.
            if result.returncode == 0:
                failures.append(f"{name}: test passed with its guard removed")
            else:
                print(f"PASS negative control: {name} guard removal makes {test} fail")
    if failures:
        for failure in failures:
            print(f"FAIL negative control: {failure}")
        return 1
    print("PASS phase7_mac_package negative controls")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
