#!/usr/bin/env python3
"""phase8_address_takeover: the takeover refuses an unfenced source and serves the old port over https only.

Runs in this task's own VM (see phase8_one_writer.py for the VM and stack). Cases, each repeated
with its guard cut out of the source and required to fail:
  (a) a host process still writes to the source, so the live fence refuses and nothing changes
  (b) a fenced source: Rust binds the old port, serves https, and plain http gets only a redirect
All data is synthetic. Nothing outside the VM is touched.
"""
import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from phase8_one_writer import CUT, DOCKER_RS, REPO, TARGET, Vm, expect, say  # noqa: E402

CONNECT_RS = REPO / "rust-spike/shell/connect/src/docker_import.rs"
REDIRECT_CUT = ("        redirect_plain_http: true,\n        ..current", "        redirect_plain_http: false,\n        ..current")


class TakeoverVm(Vm):
    def guest(self, *args, check=True):
        return self.run("python3", "-I", "/home/tester/repo/rust-spike/backup/tools/phase8_address_takeover_guest.py", *args, check=check)


def test_binary():
    env = {**os.environ, "CARGO_BUILD_JOBS": "4", "CARGO_INCREMENTAL": "0"}
    out = subprocess.run(["cargo", "+1.95.0", "test", "--no-run", "--lib", "--message-format=json", "--locked", "--manifest-path",
                          str(REPO / "rust-spike/shell/Cargo.toml"), "-p", "moss-app"], check=True, env=env, capture_output=True).stdout.decode()
    exe = [json.loads(l).get("executable") for l in out.splitlines() if l.startswith("{")]
    return Path(next(e for e in exe if e))


def variant(scratch, name, path, cut):
    original = path.read_text()
    expect(cut[0] in original, f"control {name} cuts exactly one guarded line")
    try:
        path.write_text(original.replace(*cut))
        target = scratch / name
        target.write_bytes(test_binary().read_bytes())
    finally:
        path.write_text(original)
    target.chmod(0o755)
    return target


def build(scratch):
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path", str(REPO / "rust-spike/Cargo.toml"), "-p", "moss-backup", "--bins"],
                   check=True, env={**os.environ, "CARGO_BUILD_JOBS": "4"}, capture_output=True)
    good = scratch / "take-good"
    good.write_bytes(test_binary().read_bytes())
    good.chmod(0o755)
    return good, variant(scratch, "take-no-fence", DOCKER_RS, CUT), variant(scratch, "take-no-redirect", CONNECT_RS, REDIRECT_CUT)


def run(vm, binary, want, must_pass, needle=None):
    r = vm.guest("take", "--bin", binary, "--expect", want, check=False)
    text = (r.stdout.decode() + r.stderr.decode()).strip()
    say(f"  {Path(binary).name} expect={want}: {text.splitlines()[0] if text else ''}")
    expect((r.returncode == 0) == must_pass, f"{Path(binary).name} {'passes' if must_pass else 'fails (the guard is what stops it)'}")
    if needle:
        expect(needle in text, f"{Path(binary).name} failed for the expected reason ({needle!r})")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--vm", type=Path, required=True)
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    scratch = args.vm / "bin"
    scratch.mkdir(exist_ok=True)
    if args.no_build:
        good, nofence, noredirect = (scratch / n for n in ("take-good", "take-no-fence", "take-no-redirect"))
    else:
        good, nofence, noredirect = build(scratch)
    vm = TakeoverVm(args.vm)
    expect(vm.run("true", check=False, timeout=20).returncode == 0, "the task-owned VM answers")
    tools = REPO / "rust-spike/backup/tools"
    for name in ("phase7_docker_export.py", "phase8_one_writer_guest.py", "phase8_address_takeover_guest.py"):
        vm.put(tools / name, f"/home/tester/repo/rust-spike/backup/tools/{name}")
    vm.put(TARGET / "debug/moss-docker-export", "/var/tmp/p8/target/debug/moss-docker-export")
    for b in (good, nofence, noredirect):
        vm.put(b, f"/var/tmp/p8/{b.name}")
    vm.run("sudo", "sh", "-c", "mkdir -p /var/tmp/p8 && chown tester /var/tmp/p8 && chmod +x /var/tmp/p8/take-* /var/tmp/p8/target/debug/moss-docker-export "
           "&& printf '#!/bin/sh\\n[ \"$1\" = claim ] && echo 5250\\nexit 0\\n' > /usr/local/bin/devports && chmod +x /usr/local/bin/devports")
    p = "/var/tmp/p8/"
    try:
        say(vm.guest("setup").stdout.decode()[-300:])
        say("(a) a host process still writes to the source")
        vm.guest("plant", "host-writer")
        run(vm, p + good.name, "refuse", True)
        run(vm, p + nofence.name, "refuse", False, "an unfenced source must refuse")
        vm.guest("unplant", "host-writer")
        say("(b) the source is fenced")
        run(vm, p + noredirect.name, "take", False, "plain http was not redirected")
        run(vm, p + good.name, "take", True)
    finally:
        if not args.keep:
            vm.guest("teardown", check=False)
    say("phase8_address_takeover (a)(b): PASS; the takeover refused with the fence in, took the old port over https with a redirect, and each guard failed when cut out")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"phase8_address_takeover: FAIL: {error}", file=sys.stderr)
        sys.exit(1)
