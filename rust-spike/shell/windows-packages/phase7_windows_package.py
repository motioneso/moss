#!/usr/bin/env python3
"""phase7_windows_package: install, use and uninstall the Windows package as a standard user.

Runs inside disposable Windows CI as a non-administrator account (see phase7-windows-package.ps1).
Steps:
  1. Refuse to run as an administrator.
  2. Install the per-user installer silently, with the user's profile path set to 60 characters.
  3. Check nothing machine-wide was written and the longest installed path stays under the limit.
  4. Start the installed app, press This computer, Stop and Open in its real window.
  5. Start the server through the installed launcher, plant a login autostart entry.
  6. Uninstall silently and check the install, the server, the scheduled task, the autostart entry
     and the shortcut are gone while the data folder, its database and a marker file remain.

`--installer` may name the admin-requiring control installer instead. The install step must then
fail with "install step failed", which proves the gate notices a step that needs elevation.

No real key, recovery phrase or user data is used. Evidence is written under --evidence.
"""
import argparse
import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import winreg

APP_ID = "A9C1F0D2-5B7E-4E1C-9F42-3D6B8A7E2C10"
UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{" + APP_ID + "}_is1"
RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
PATH_LIMIT = 259
USER_PATH_LENGTH = 60
INSTALL_FLAGS = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"]


class GateFailure(Exception):
    pass


def check(condition, message):
    if not condition:
        raise GateFailure(message)


def step(text):
    print(f"== {text}", flush=True)


def is_admin():
    return bool(ctypes.windll.shell32.IsUserAnAdmin())


def account_name():
    size = ctypes.c_uint32(257)
    buffer = ctypes.create_unicode_buffer(size.value)
    ctypes.windll.advapi32.GetUserNameW(buffer, ctypes.byref(size))
    return buffer.value


def sixty_character_home(scratch: Path) -> Path:
    """A folder under scratch whose full path is exactly 60 characters."""
    pad = USER_PATH_LENGTH - len(str(scratch)) - 1
    check(pad >= 1, f"Scratch folder {scratch} is too long for a {USER_PATH_LENGTH}-character profile path")
    home = scratch / ("u" * pad)
    check(len(str(home)) == USER_PATH_LENGTH, "Could not build a 60-character profile path")
    return home


def run(args, env, timeout, log_name=None, evidence=None):
    """Run a program to completion. A hang is a failure, and the process tree is killed.

    Output goes to a file, never a pipe. A program that starts a long-lived child (the server)
    hands that child its output handle, and a pipe reader would wait for the child to exit.
    """
    with tempfile.NamedTemporaryFile("wb", delete=False, suffix=".out") as sink:
        sink_path = Path(sink.name)
        process = subprocess.Popen(args, env=env, stdin=subprocess.DEVNULL, stdout=sink,
                                   stderr=subprocess.STDOUT)
        try:
            process.wait(timeout=timeout)
            code = process.returncode
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill.exe", "/PID", str(process.pid), "/T", "/F"], capture_output=True)
            process.wait(timeout=60)
            code = None
    output = sink_path.read_bytes().decode("utf-8", errors="replace")
    try:
        sink_path.unlink()
    except OSError:
        pass
    if code is not None and evidence and log_name:
        (evidence / log_name).write_text(output)
    return code, output


def processes_under(folder: Path):
    """Programs whose executable lives under `folder`, as (name, pid)."""
    script = ("Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath } | "
              "Select-Object Name, ProcessId, ExecutablePath | ConvertTo-Json -Compress")
    result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
                            capture_output=True, text=True)
    check(result.returncode == 0, "Could not list running programs")
    found = json.loads(result.stdout or "[]")
    if isinstance(found, dict):
        found = [found]
    prefix = str(folder).lower().rstrip("\\") + "\\"
    return [(p["Name"], p["ProcessId"]) for p in found if p["ExecutablePath"].lower().startswith(prefix)]


def moss_tasks():
    result = subprocess.run(["schtasks.exe", "/Query", "/FO", "CSV", "/NH"], capture_output=True, text=True)
    check(result.returncode == 0, "Could not list scheduled tasks")
    return [line.split(",")[0].strip('"') for line in result.stdout.splitlines()
            if "moss-server-" in line.split(",")[0]]


def registry_has(hive, key, view):
    try:
        winreg.CloseKey(winreg.OpenKey(hive, key, 0, winreg.KEY_READ | view))
        return True
    except FileNotFoundError:
        return False


def moss_run_values():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, winreg.KEY_READ) as key:
            names = []
            index = 0
            while True:
                try:
                    name, value, _ = winreg.EnumValue(key, index)
                except OSError:
                    return names
                if name.startswith("Moss-"):
                    names.append((name, value))
                index += 1
    except FileNotFoundError:
        return []


def longest_path(folder: Path):
    longest = ""
    for root, _, files in os.walk(folder):
        for name in files:
            candidate = os.path.join(root, name)
            if len(candidate) > len(longest):
                longest = candidate
    return longest


def wait_for(predicate, seconds, what):
    deadline = time.time() + seconds
    while time.time() < deadline:
        if predicate():
            return
        time.sleep(2)
    raise GateFailure(f"Timed out after {seconds}s waiting for {what}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--installer", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True, help="short folder the standard user may write")
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--buttons", type=Path, required=True, help="windows-buttons-inner.ps1")
    parser.add_argument("--version", default="7.0.0")
    args = parser.parse_args()
    if os.name != "nt":
        raise SystemExit("This gate runs on Windows only")
    if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_OS") != "Windows":
        raise SystemExit("This gate installs software and runs only on a disposable GitHub Windows runner")
    args.evidence.mkdir(parents=True, exist_ok=True)
    try:
        gate(args)
    except GateFailure as failure:
        for name in ("install.log", "uninstall.log"):
            log = args.evidence / name
            if log.is_file():
                print(f"--- last lines of {name}", flush=True)
                print("\n".join(log.read_text(errors="replace").splitlines()[-40:]), flush=True)
        print(f"GATE FAILED: {failure}", file=sys.stderr, flush=True)
        raise SystemExit(1)


EXPLORER_KEY = r"Software\Microsoft\Windows\CurrentVersion\Explorer"


def prepare_start_menu():
    """Give the throwaway account the Start Menu folder entries a first logon would create.

    A profile made by New-LocalUser has never logged on, so Windows has no Programs folder entry
    and the installer cannot expand its Start Menu location. A real user always has one.
    """
    programs = Path(os.environ["APPDATA"]) / "Microsoft" / "Windows" / "Start Menu" / "Programs"
    for name, value, kind in (("User Shell Folders", r"%APPDATA%\Microsoft\Windows\Start Menu\Programs", winreg.REG_EXPAND_SZ),
                              ("Shell Folders", str(programs), winreg.REG_SZ)):
        with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, EXPLORER_KEY + "\\" + name, 0,
                                winreg.KEY_READ | winreg.KEY_SET_VALUE) as key:
            try:
                print(f"{name} Programs was {winreg.QueryValueEx(key, 'Programs')[0]}", flush=True)
            except FileNotFoundError:
                print(f"{name} Programs was not set; setting it", flush=True)
                winreg.SetValueEx(key, "Programs", 0, kind, value)
    programs.mkdir(parents=True, exist_ok=True)


def gate(args):
    step("running as a standard user")
    check(not is_admin(), "The gate is running as an administrator, so it proves nothing about elevation")
    print("not an administrator", flush=True)

    name = account_name()
    for variable in ("USERPROFILE", "APPDATA"):
        check(Path(os.environ[variable]).parts[2:3] == (name,),
              f"{variable} is {os.environ[variable]}, which is not the profile of account {name}")
    print(f"account {name}, profile {os.environ['USERPROFILE']}", flush=True)

    home = sixty_character_home(args.scratch)
    local = home / "AppData" / "Local"
    local.mkdir(parents=True)
    data = local / "Moss"
    install = local / "Programs" / "Moss"
    env = dict(os.environ, LOCALAPPDATA=str(local))
    print(f"profile path ({len(str(home))} characters): {home}", flush=True)

    step("install, with no administrator rights")
    prepare_start_menu()
    for place in (r"C:\Program Files\Moss", r"C:\Program Files (x86)\Moss"):
        check(not Path(place).exists(), f"{place} exists before the install")
    code, output = run([str(args.installer), *INSTALL_FLAGS, f"/LOG={args.evidence / 'install.log'}"],
                       env, 300, "install.out", args.evidence)
    if code != 0:
        print((output or "")[-1500:], flush=True)
        temp = Path(os.environ.get("TEMP", ""))
        print(f"installer: {args.installer} exists={args.installer.is_file()} "
              f"size={args.installer.stat().st_size if args.installer.is_file() else 0}", flush=True)
        print(f"TEMP={temp} exists={temp.is_dir()} LOCALAPPDATA={local} exists={local.is_dir()}", flush=True)
        try:
            (temp / "gate-probe.txt").write_text("x")
            print("TEMP is writable", flush=True)
        except OSError as problem:
            print(f"TEMP is not writable: {problem}", flush=True)
        for log in sorted(temp.glob("Setup Log*.txt"))[-2:]:
            print(f"--- {log.name}", flush=True)
            print("\n".join(log.read_text(errors="replace").splitlines()[-40:]), flush=True)
        raise GateFailure(f"install step failed (exit {code if code is not None else 'timeout'})")

    step("nothing machine-wide, longest path under the limit")
    check(registry_has(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY, 0), "No uninstall entry for this user")
    for view, label in ((winreg.KEY_WOW64_64KEY, "64-bit"), (winreg.KEY_WOW64_32KEY, "32-bit")):
        check(not registry_has(winreg.HKEY_LOCAL_MACHINE, UNINSTALL_KEY, view),
              f"A machine-wide ({label}) uninstall entry was written")
    for place in (r"C:\Program Files\Moss", r"C:\Program Files (x86)\Moss"):
        check(not Path(place).exists(), f"The install wrote {place}")
    launcher = install / "moss-launcher.exe"
    check(launcher.is_file(), "The installed launcher is missing")
    version = (install / "current").read_text().strip()
    check(version == args.version, f"current names {version!r}, expected {args.version!r}")
    check((install / "versions" / version / "moss-app.exe").is_file(), "The installed app is missing")
    check((install / "versions" / version / "openssl" / "openssl.exe").is_file(), "The bundled OpenSSL is missing")
    check((install / "versions" / version / "openssl" / "LICENSE.txt").is_file(), "The OpenSSL licence is missing")
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft" / "Windows" / "Start Menu" / "Programs" / "Moss.lnk"
    check(shortcut.is_file(), "The Start Menu shortcut is missing")
    longest = longest_path(install)
    print(f"longest installed path is {len(longest)} characters: {longest}", flush=True)
    check(len(longest) <= PATH_LIMIT, f"An installed path is {len(longest)} characters, over the {PATH_LIMIT} limit")

    step("no installed program needs the Visual C++ runtime installed on the machine")
    code, output = run([sys.executable, "-I", str(Path(__file__).resolve().with_name("runtime_imports.py")), str(install)],
                       env, 300, "runtime-imports.out", args.evidence)
    print((output or "")[-3000:], flush=True)
    check(code == 0, "An installed program needs the Visual C++ runtime, which a clean Windows lacks")

    step("start the installed app and press the buttons")
    buttons_work = args.scratch / "buttons"
    buttons_work.mkdir()
    code, output = run(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(args.buttons),
                        "-Launcher", str(launcher), "-Data", str(data), "-Work", str(buttons_work), "-Strict"],
                       env, 1200, "buttons.out", args.evidence)
    print((output or "")[-6000:], flush=True)
    check(code == 0 and "WINDOWS APP BUTTONS PROOF" in (output or ""),
          f"The installed app's buttons did not work (exit {code if code is not None else 'timeout'})")
    driver = [line for line in output.splitlines() if "BUTTON DRIVER" in line]
    print(driver[-1] if driver else "BUTTON DRIVER: unknown", flush=True)

    step("start the server through the installed launcher, plant a login entry and a marker")
    instance = data / "servers" / "default"
    check(instance.is_dir(), "The app did not create its server folder")
    marker = data / "gate-marker.txt"
    marker.write_text("kept across uninstall\n")
    code, output = run([str(launcher), "service-start", str(instance)], env, 300)
    check(code == 0, f"service-start failed (exit {code if code is not None else 'timeout'}): {(output or '')[-500:]}")
    wait_for(lambda: any(name.lower() == "moss-server.exe" for name, _ in processes_under(install)),
             180, "the installed server to run")
    check(moss_tasks(), "The server's login task was not registered")
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as key:
        winreg.SetValueEx(key, "Moss-0123456789abcdef", 0, winreg.REG_SZ,
                          f'"{launcher}" moss-app --data "{data}"')
    check(any(name == "Moss-0123456789abcdef" for name, _ in moss_run_values()), "Could not plant the autostart entry")

    step("uninstall, keeping data")
    uninstaller = install / "unins000.exe"
    check(uninstaller.is_file(), "The uninstaller is missing")
    code, output = run([str(uninstaller), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
                        f"/LOG={args.evidence / 'uninstall.log'}"], env, 300, "uninstall.out", args.evidence)
    check(code == 0, f"uninstall step failed (exit {code if code is not None else 'timeout'})")
    # The uninstaller hands off to a temporary copy of itself, so its own exit is not the end.
    wait_for(lambda: not install.exists() or not any(install.iterdir()), 180,
             "the uninstaller to remove the programs")

    step("everything removed, data kept")
    check(not processes_under(install), f"Programs still running from the install folder: {processes_under(install)}")
    check(not moss_tasks(), f"Server login tasks remain: {moss_tasks()}")
    check(not moss_run_values(), f"Autostart entries remain: {moss_run_values()}")
    check(not registry_has(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY, 0), "The uninstall entry remains")
    check(not shortcut.exists(), "The Start Menu shortcut remains")
    check(not install.exists() or not any(install.iterdir()), "The install folder still holds files")
    check(instance.is_dir() and any(instance.iterdir()), "The server folder was removed or emptied")
    check(marker.is_file() and marker.read_text() == "kept across uninstall\n", "The data marker file changed")

    result = {"installer": args.installer.name, "profile_path_length": len(str(home)),
              "longest_installed_path": len(longest), "version": version,
              "button_driver": driver[-1].split(":", 1)[-1].strip() if driver else None, "passed": True}
    (args.evidence / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print("WINDOWS PACKAGE GATE PASSED: standard-user install, start, Stop, Open and uninstall kept data", flush=True)


if __name__ == "__main__":
    main()
