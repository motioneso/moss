#!/usr/bin/env python3
"""phase8_one_writer: activation refuses while a second writer could still write to the source.

Drives a task-owned Ubuntu VM (a cloud image, created by this task's folder; never a shared VM)
over SSH. Inside it, a throwaway published-image Docker stack is exported, then every second-writer
case is planted and the real `import::activate` is run against the saved fence receipt:
  - a replacement container in the source Compose project
  - a container mounting a source volume, a bind-mounted folder, and a restartable stopped one
  - a host process holding a file in a bind-mounted vault
  - a cron entry and enabled systemd units that start the project or the host writer
  - the same units after a real reboot of the VM
Every case is then repeated with the new checks cut out of the source; each must wrongly activate.
All data is synthetic. Nothing outside the VM is touched.
"""
import argparse
import json
import os
import shlex
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
TARGET = Path(os.environ["CARGO_TARGET_DIR"])
TEST = "import::tests::phase8_activation_uses_the_live_one_writer_check"
CUT = ("    check_receipt_containers(receipt)?;\n    crate::one_writer::check(receipt)\n",
       "    check_receipt_containers(receipt)?;\n    Ok(())\n")
DOCKER_RS = HERE.parent / "src/docker.rs"


def say(msg):
    print(msg, flush=True)


def expect(cond, msg):
    if not cond:
        raise AssertionError(msg)
    say("ok: " + msg)


class Vm:
    def __init__(self, folder):
        self.folder = folder
        self.port = (folder / "ssh-port").read_text().strip()
        self.opts = ["-i", str(folder / "key"), "-p", self.port, "-o", "StrictHostKeyChecking=no",
                     "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "-o", "ConnectTimeout=5"]

    def run(self, *cmd, check=True, timeout=1800):
        r = subprocess.run(["ssh", *self.opts, "tester@127.0.0.1", " ".join(shlex.quote(c) for c in cmd)], capture_output=True, timeout=timeout)
        if check and r.returncode:
            raise RuntimeError(f"VM command failed ({r.returncode}): {' '.join(cmd)[:120]}\n{r.stderr.decode()[-600:]}")
        return r

    def put(self, local, remote):
        self.run("mkdir", "-p", str(Path(remote).parent))
        subprocess.run(["scp", *[("-P" if o == "-p" else o) for o in self.opts], str(local), f"tester@127.0.0.1:{remote}"],
                       check=True, capture_output=True)

    def boot_id(self):
        return self.run("cat", "/proc/sys/kernel/random/boot_id", check=False, timeout=15).stdout.decode().strip()

    def reboot(self):
        before = self.boot_id()
        self.run("sudo", "systemctl", "reboot", check=False, timeout=30)
        time.sleep(15)
        for _ in range(120):
            now = self.boot_id()
            if now and now != before and self.run("docker", "info", check=False, timeout=30).returncode == 0:
                time.sleep(10)  # let boot-time units finish
                return
            time.sleep(5)
        raise RuntimeError("the VM did not come back after the reboot")

    def guest(self, *args, check=True):
        return self.run("python3", "-I", "/home/tester/repo/rust-spike/backup/tools/phase8_one_writer_guest.py", *args, check=check)


def cargo(*args):
    env = {**os.environ, "CARGO_BUILD_JOBS": "4", "CARGO_INCREMENTAL": "0"}
    return subprocess.run(["cargo", "+1.95.0", *args, "--locked", "--manifest-path", str(REPO / "rust-spike/Cargo.toml"), "-p", "moss-backup"],
                          check=True, env=env, capture_output=True)


def test_binary():
    out = cargo("test", "--no-run", "--lib", "--message-format=json").stdout.decode()
    exe = [json.loads(l).get("executable") for l in out.splitlines() if l.startswith("{")]
    return next(e for e in exe if e)


def build(scratch):
    cargo("build", "--bins")
    good = scratch / "test-guard"
    good.write_bytes(Path(test_binary()).read_bytes())
    original = DOCKER_RS.read_text()
    expect(CUT[0] in original, "the control cuts exactly the one-writer call in check_fence")
    try:
        DOCKER_RS.write_text(original.replace(*CUT))
        control = scratch / "test-control"
        control.write_bytes(Path(test_binary()).read_bytes())
    finally:
        DOCKER_RS.write_text(original)
    for p in (good, control):
        p.chmod(0o755)
    return good, control


CASES = ["replacement", "volume-mount", "folder-mount", "restartable", "host-writer", "cron", "unit-project", "unit-writer"]


def sequence(vm, binary, mode):
    want = "refuse" if mode == "guard" else "activate"
    g = vm.guest

    def check(label, expect_):
        r = g("check", "--bin", binary, "--expect", expect_, check=False)
        say(f"[{mode}] {label}: " + r.stdout.decode().strip())
        if r.returncode:
            raise AssertionError(f"[{mode}] {label}: activation did not {expect_}\n{r.stderr.decode()[-500:]}")

    check("baseline, source fenced and nothing else running", "activate")
    for name in CASES:
        g("plant", name)
        check(f"with {name}, activation {'refuses' if mode == 'guard' else 'wrongly passes (checks removed)'}", want)
        g("unplant", name)
        check(f"after removing {name}, activation passes", "activate")
    # Reboot case 1: an enabled unit starts the project at boot.
    g("plant", "unit-project")
    vm.reboot()
    running = vm.run("docker", "ps", "-q", check=False).stdout.decode().split()
    say(f"[{mode}] after reboot the unit started {len(running)} containers")
    check("after reboot the unit has restarted the source; the old identity check refuses either way", "refuse")
    g("refence")
    check(f"unit still enabled, containers stopped again, activation {'refuses' if mode == 'guard' else 'wrongly passes (checks removed)'}", want)
    g("unplant", "unit-project")
    g("refence")
    check("unit disabled and source stopped again, activation passes", "activate")
    # Reboot case 2: an enabled unit starts a host writer in the vault folder at boot.
    g("plant", "unit-writer")
    vm.reboot()
    check(f"after reboot a host writer holds a vault file, activation {'refuses' if mode == 'guard' else 'wrongly passes (checks removed)'}", want)
    vm.run("sudo", "systemctl", "stop", "moss-p8-unit-writer.service")
    check(f"writer stopped but unit still enabled, activation {'refuses' if mode == 'guard' else 'wrongly passes (checks removed)'}", want)
    g("unplant", "unit-writer")
    check("unit disabled, activation passes", "activate")
    # Reboot case 3: nothing planted; the fenced source stays fenced across a reboot.
    vm.reboot()
    check("plain reboot, the fenced source stays fenced and activation passes", "activate")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--vm", type=Path, required=True, help="folder holding the task-owned VM files")
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--keep", action="store_true", help="leave the stack in the VM")
    args = parser.parse_args()
    if sys.platform != "linux":
        raise RuntimeError("Linux only")
    scratch = args.vm / "bin"
    scratch.mkdir(exist_ok=True)
    good, control = (scratch / "test-guard", scratch / "test-control") if args.no_build else build(scratch)
    vm = Vm(args.vm)
    expect(vm.run("true", check=False, timeout=20).returncode == 0, "the task-owned VM answers")
    tools = REPO / "rust-spike/backup/tools"
    for name in ("phase7_docker_export.py", "phase8_one_writer_guest.py"):
        vm.put(tools / name, f"/home/tester/repo/rust-spike/backup/tools/{name}")
    for local, remote in [(TARGET / "debug/moss-docker-export", "/var/tmp/p8/target/debug/moss-docker-export"),
                          (good, "/var/tmp/p8/test-guard"), (control, "/var/tmp/p8/test-control")]:
        vm.put(local, remote)
    vm.run("sudo", "sh", "-c", "mkdir -p /var/tmp/p8 && chown tester /var/tmp/p8 && chmod +x /var/tmp/p8/test-* /var/tmp/p8/target/debug/moss-docker-export "
           "&& printf '#!/bin/sh\\n[ \"$1\" = claim ] && echo 5250\\nexit 0\\n' > /usr/local/bin/devports && chmod +x /usr/local/bin/devports")
    try:
        r = vm.guest("setup")
        say(r.stdout.decode()[-600:])
        sequence(vm, "/var/tmp/p8/test-guard", "guard")
        sequence(vm, "/var/tmp/p8/test-control", "control")
    finally:
        if not args.keep:
            vm.guest("teardown", check=False)
    say("phase8_one_writer: PASS; every second-writer case refused activation with the checks in, and wrongly passed with them cut out")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"phase8_one_writer: FAIL: {error}", file=sys.stderr)
        sys.exit(1)
