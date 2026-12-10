#!/usr/bin/env python3
"""phase8_rollback_before_writes: roll an import back to the old app before Rust accepted any write.

Drives a task-owned Ubuntu VM (created for this task, never shared) over SSH. Inside it a throwaway
published-image Docker stack is exported, imported twice, and activated. Then:
  - a Rust write makes retire refuse, and release refuses without a retired mark
  - a clean instance retires; every way of starting it again fails; its service is gone
  - a changed old vault makes release refuse and leaves the old side stopped
  - release then starts the old app on data equal to the pre-export digest
  - after a VM reboot exactly one side runs; a sampler saw no moment with both
  - the old TypeScript migration runner ignores the real Rust ledger rows
Each guard is then cut out of the source in turn; the matching case must wrongly succeed.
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
SHELL_TARGET = Path(os.environ.get("PHASE8_SHELL_TARGET", str(TARGET) + "-shell"))
ROLLBACK_RS = HERE.parent / "src/rollback.rs"
FENCE_RS = REPO / "rust-spike/portability/src/update_fence.rs"
GUEST_TOOLS = "/var/tmp/p8r/x/rust-spike/backup/tools"
GUEST = f"{GUEST_TOOLS}/phase8_rollback_guest.py"

CUTS = {
    # name: (file, old, new)
    "launcher": (FENCE_RS,
                 "    if fs::symlink_metadata(instance.join(RETIRED)).is_ok() {\n        return Err(io::Error::other(RETIRED_ERROR));\n    }\n", ""),
    "release-retired": (ROLLBACK_RS, "    require_retired(instance)?;\n    // 2.", "    // 2."),
    "writes": (ROLLBACK_RS, "    let wrote = changed(&baseline, &now);\n",
               "    let wrote: Vec<String> = Vec::new();\n    let _ = changed(&baseline, &now);\n"),
    "digest": (ROLLBACK_RS, '    if now? != original["rowDigests"] {', '    if false && now? != original["rowDigests"] {'),
    "digest-files": (ROLLBACK_RS, '        if now != m["digest"] {', '        if false && now != m["digest"] {'),
}


def say(msg):
    print(msg, flush=True)


def expect(cond, msg):
    if not cond:
        raise AssertionError(msg)
    say("ok: " + msg)


class Vm:
    def __init__(self, folder):
        self.port = (folder / "ssh-port").read_text().strip()
        self.opts = ["-i", str(folder / "key"), "-p", self.port, "-o", "StrictHostKeyChecking=no",
                     "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "-o", "ConnectTimeout=5"]

    def run(self, *cmd, check=True, timeout=1800):
        r = subprocess.run(["ssh", *self.opts, "tester@127.0.0.1", " ".join(shlex.quote(c) for c in cmd)],
                           capture_output=True, timeout=timeout)
        if check and r.returncode:
            raise RuntimeError(f"VM command failed ({r.returncode}): {' '.join(cmd)[:140]}\n{r.stderr.decode()[-700:]}\n{r.stdout.decode()[-300:]}")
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
                time.sleep(15)
                return
            time.sleep(5)
        raise RuntimeError("the VM did not come back after the reboot")

    def guest(self, *args, check=True):
        return self.run("python3", "-I", GUEST, *args, check=check)

    def say(self, *args, check=True):
        r = self.guest(*args, check=check)
        out = r.stdout.decode().strip().splitlines()
        return r.returncode, (out[-1] if out else ""), r.stderr.decode()

    def js(self, *args):
        rc, line, err = self.say(*args)
        return json.loads(line)


def cargo(manifest, target, *args):
    env = {**os.environ, "CARGO_BUILD_JOBS": "4", "CARGO_INCREMENTAL": "0", "CARGO_TARGET_DIR": str(target)}
    subprocess.run(["nice", "-n", "10", "cargo", "+1.95.0", *args, "--locked", "--manifest-path", str(manifest)],
                   check=True, env=env, capture_output=True)


def build_main():
    cargo(REPO / "rust-spike/Cargo.toml", TARGET, "build", "-p", "moss-backup", "--bins")


def build_cut(name, scratch):
    path, old, new = CUTS[name]
    original = path.read_text()
    expect(old in original, f"control {name} cuts exactly one guard")
    try:
        path.write_text(original.replace(old, new, 1))
        if name == "launcher":
            cargo(REPO / "rust-spike/shell/Cargo.toml", SHELL_TARGET, "build", "-p", "moss-launcher")
            out = scratch / "moss-launcher-cut"
            out.write_bytes((SHELL_TARGET / "debug/moss-launcher").read_bytes())
        else:
            cargo(REPO / "rust-spike/Cargo.toml", TARGET, "build", "-p", "moss-backup", "--bin", "moss-docker-export")
            out = scratch / f"moss-docker-export-{name}"
            out.write_bytes((TARGET / "debug/moss-docker-export").read_bytes())
    finally:
        path.write_text(original)
    out.chmod(0o755)
    return out


def build_all(scratch):
    scratch.mkdir(parents=True, exist_ok=True)
    build_main()
    files = {"docker-import-fixture": TARGET / "debug/docker-import-fixture", "moss-docker-export": TARGET / "debug/moss-docker-export"}
    for name, local in files.items():
        (scratch / name).write_bytes(local.read_bytes())
    cargo(REPO / "rust-spike/shell/Cargo.toml", SHELL_TARGET, "build", "-p", "moss-launcher")
    (scratch / "moss-launcher").write_bytes((SHELL_TARGET / "debug/moss-launcher").read_bytes())
    cargo(REPO / "rust-spike/Cargo.toml", TARGET, "build", "-p", "bundled-db", "--bin", "moss-db")
    (scratch / "moss-db").write_bytes((TARGET / "debug/moss-db").read_bytes())
    for name in ("launcher", "release-retired", "writes", "digest", "digest-files"):
        build_cut(name, scratch)
    # moss-docker-export of the good source again, last, so the control builds never leak into it.
    build_main()
    (scratch / "moss-docker-export").write_bytes((TARGET / "debug/moss-docker-export").read_bytes())
    for p in scratch.iterdir():
        p.chmod(0o755)


def ship(vm, scratch):
    vm.run("sudo", "sh", "-c", "mkdir -p /var/tmp/p8r/bin /var/tmp/p8r/target/debug && chown -R tester /var/tmp/p8r "
           "&& printf '#!/bin/sh\\n[ \"$1\" = claim ] && echo 5250\\nexit 0\\n' > /usr/local/bin/devports && chmod +x /usr/local/bin/devports")
    for p in sorted(scratch.iterdir()):
        vm.put(p, f"/var/tmp/p8r/bin/{p.name}")
    vm.run("sh", "-c", "chmod +x /var/tmp/p8r/bin/*; cp /var/tmp/p8r/bin/moss-docker-export /var/tmp/p8r/target/debug/moss-docker-export")
    for name in ("phase7_docker_export.py", "phase8_rollback_guest.py"):
        vm.put(HERE / name, f"{GUEST_TOOLS}/{name}")
    archive = scratch.parent / "repo-subset.tar"
    subprocess.run(["git", "-C", str(REPO), "archive", "-o", str(archive), "HEAD", "infra", "packages", "modules"], check=True)
    vm.put(archive, "/var/tmp/p8r/repo-subset.tar")
    vm.run("sh", "-c", "rm -rf /var/tmp/p8r/repo && mkdir -p /var/tmp/p8r/repo && tar xf /var/tmp/p8r/repo-subset.tar -C /var/tmp/p8r/repo")
    # Key store for the import, and a user manager that runs without a login.
    vm.run("sudo", "sh", "-c", "DEBIAN_FRONTEND=noninteractive apt-get install -y -q gnome-keyring dbus-x11 >/dev/null 2>&1; loginctl enable-linger tester")


def use_launcher(vm, name):
    vm.run("sh", "-c", f"cp /var/tmp/p8r/bin/{name} /var/tmp/p8r/install/moss-launcher")


def refused(vm, label, code, *args):
    rc, line, err = vm.say(*args, check=False)
    say(f"  {label}: {line[:200]}")
    expect(rc != 0 and code in line, f"{label} refuses with {code}")


def succeeded(vm, label, *args):
    rc, line, err = vm.say(*args, check=False)
    say(f"  {label}: {line[:200]}")
    expect(rc == 0 and '"ok":true' in line.replace(" ", ""), f"{label} succeeds")
    return line


def guard(vm):
    say("== guard run: every protection in place")
    vm.guest("source")
    vm.guest("install")
    vm.guest("sampler-on")
    good = "/var/tmp/p8r/bin/moss-docker-export"
    # A Rust write: retire refuses and release refuses without a retired mark.
    vm.guest("import", "a")
    vm.guest("activate", "a")
    vm.guest("stop-service", "a")
    vm.guest("rust-write", "a")
    refused(vm, "retire after a Rust write", "rollback_rust_wrote", "retire", "a", "--bin", good)
    refused(vm, "release of an instance that was not retired", "release_not_retired", "release", "a", "--bin", good)
    vm.guest("remove-service", "a")
    # A clean instance retires.
    vm.guest("import", "b")
    vm.guest("activate", "b")
    vm.guest("stop-service", "b")
    vm.guest("ledger", "b")
    succeeded(vm, "retire of a clean instance", "retire", "b", "--bin", good)
    st = vm.js("status", "b")
    expect(st["retired"] and st["units"] == 0 and not st["rustRunning"], f"Rust is retired, stopped and unregistered: {st}")
    attempts = vm.js("start-attempts", "b")
    say(f"  start attempts: {attempts}")
    expect(not attempts["rustRunning"] and attempts["serverStarts"] == 0 and attempts["service-start"] != 0
           and "app_import_rolled_back" in attempts["service-run-says"],
           "service-start, service-run and the unit all fail; the server program is never started and the run names the rollback")
    # Changed old rows or vault: release refuses and the old side stays stopped.
    vm.guest("tamper-row")
    refused(vm, "release over changed old rows", "release_data_changed", "release", "b", "--bin", good)
    expect(vm.js("status", "b")["oldWritersRunning"] == 0, "after the refusal the old app and worker are still stopped")
    vm.guest("untamper-row")
    vm.guest("tamper")
    refused(vm, "release over a changed old vault", "release_data_changed", "release", "b", "--bin", good)
    st = vm.js("status", "b")
    expect(st["oldWritersRunning"] == 0, f"after the refusal the old app and worker are still stopped: {st}")
    vm.guest("untamper")
    dq = vm.js("digest-quiet")
    expect(dq["equal"], f"with the old side still stopped, an independent digest of every table, the users and the vault equals the pre-export digest: {dq}")
    succeeded(vm, "release of a retired instance", "release", "b", "--bin", good)
    st = vm.js("status", "b")
    expect(st["oldWritersRunning"] == 2 and not st["rustRunning"], f"old app and worker run, Rust does not: {st}")
    dg = vm.js("digest-after-stop")
    expect(dg["equal"], f"after release the users table and the vault still equal the pre-export digest: {dg}")
    # Reboot: still one writer.
    vm.reboot()
    st = vm.js("status", "b")
    expect(st["oldWritersRunning"] == 2 and not st["rustRunning"] and st["units"] == 0, f"after reboot only the old side runs: {st}")
    attempts = vm.js("start-attempts", "b")
    expect(not attempts["rustRunning"] and attempts["serverStarts"] == 0, "after reboot the retired instance still cannot start")
    rep = vm.js("sampler-report")
    expect(rep["violations"] == 0 and rep["rustSeen"] and rep["oldSeen"], f"the sampler saw each side alone and never both: {rep}")
    # Old TypeScript runner on a copy holding the real Rust ledger rows.
    good_run = vm.js("oldrunner")
    expect(good_run["exit"] == 0 and good_run["coreRows"] > 0, f"old runner accepts the Rust ledger rows: {good_run}")
    bad_run = vm.js("oldrunner", "--mismatch")
    expect(bad_run["exit"] != 0 and bad_run["changedMessage"], f"old runner objects when a ledger row has a changed checksum: {bad_run}")


def fresh(vm):
    """Rebuilds the source from nothing so a control starts on data the old app has not touched."""
    vm.guest("teardown")
    vm.guest("source")
    vm.guest("install")
    vm.guest("sampler-on")


def controls(vm):
    say("== control runs: one protection cut each; the matching case must wrongly succeed")
    bin_ = "/var/tmp/p8r/bin/"
    vm.guest("refence")

    # A: launcher start check cut. A retired instance starts.
    vm.guest("import", "c")
    vm.guest("activate", "c")
    vm.guest("stop-service", "c")
    succeeded(vm, "retire of a clean instance", "retire", "c", "--bin", bin_ + "moss-docker-export")
    use_launcher(vm, "moss-launcher-cut")
    attempts = vm.js("start-attempts", "c")
    expect(attempts["rustRunning"] or attempts["serverStarts"] > 0, f"control A (launcher check cut): the retired instance starts again: {attempts}")
    vm.guest("stop-service", "c")
    vm.guest("remove-service", "c")
    use_launcher(vm, "moss-launcher")
    # D1: row digest compare cut. Release starts the old app over changed old rows.
    vm.guest("tamper-row")
    succeeded(vm, "release over changed old rows, row digest check cut", "release", "c", "--bin", bin_ + "moss-docker-export-digest")
    st = vm.js("status", "c")
    expect(st["oldWritersRunning"] == 2, f"control D (row digest check cut): the old app starts on changed rows: {st}")
    vm.guest("untamper-row")
    fresh(vm)

    # D2: file digest compare cut, changed vault.
    vm.guest("import", "d")
    vm.guest("activate", "d")
    vm.guest("stop-service", "d")
    succeeded(vm, "retire", "retire", "d", "--bin", bin_ + "moss-docker-export")
    vm.guest("tamper")
    succeeded(vm, "release over a changed old vault, file digest check cut", "release", "d", "--bin", bin_ + "moss-docker-export-digest-files")
    st = vm.js("status", "d")
    expect(st["oldWritersRunning"] == 2, f"control D (vault file check cut): the old app starts on a changed vault: {st}")
    vm.guest("untamper")
    fresh(vm)

    # C: write detection cut. A Rust write goes unnoticed and the instance retires.
    vm.guest("import", "e")
    vm.guest("activate", "e")
    vm.guest("stop-service", "e")
    vm.guest("rust-write", "e")
    succeeded(vm, "retire after a Rust write, write detection cut", "retire", "e", "--bin", bin_ + "moss-docker-export-writes")
    say("ok: control C (write detection cut): retire wrongly accepts an instance that took a write")

    # B: release without the retired check. Old and new both run.
    vm.guest("import", "f")
    vm.guest("activate", "f")
    before = vm.js("sampler-report")["violations"]
    succeeded(vm, "release while Rust still runs, retired check cut", "release", "f", "--bin", bin_ + "moss-docker-export-release-retired")
    time.sleep(5)
    after = vm.js("sampler-report")["violations"]
    expect(after > before, f"control B (retired check cut): the sampler saw both sides running ({before} -> {after})")
    vm.guest("refence")
    vm.guest("stop-service", "f")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--vm", type=Path, required=True, help="folder holding the task-owned VM files")
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--only", choices=["guard", "controls"], help="run just one half (controls need a guard run's source)")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if sys.platform != "linux":
        raise RuntimeError("Linux only")
    scratch = args.vm / "bin"
    if not args.no_build:
        build_all(scratch)
    vm = Vm(args.vm)
    expect(vm.run("true", check=False, timeout=20).returncode == 0, "the task-owned VM answers")
    if not args.no_build:
        ship(vm, scratch)
    try:
        if args.only != "controls":
            guard(vm)
        if args.only != "guard":
            controls(vm)
    finally:
        if not args.keep:
            vm.guest("teardown", check=False)
    say("phase8_rollback_before_writes: PASS; rollback worked with every protection in, and each cut protection wrongly allowed its case")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"phase8_rollback_before_writes: FAIL: {error}", file=sys.stderr)
        sys.exit(1)
