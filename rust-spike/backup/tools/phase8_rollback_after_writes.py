#!/usr/bin/env python3
"""phase8_rollback_after_writes: freeze a Rust instance that took writes, pin a backup of it and list the writes.

Drives a task-owned Ubuntu VM (created for this task, never shared) over SSH. Inside it a throwaway
published-image Docker stack is exported, imported and activated. Then Rust takes writes in three
modules (plus one edited row), and:
  - an instance with no writes is not frozen
  - freeze pins a verified backup, lists every written record, and stops all starts
  - the pinned backup restores on its own and shows the same list
  - the list reaches the import report; printed output carries counts, never record IDs
  - a write made after the freeze is refused, and so is every way of starting Rust
Guards are then cut out in turn; the matching case must wrongly succeed or the proof must flag it.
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

PLANTED = {"rw_notes.items": {"note-1", "note-2"}, "rw_tasks.items": {"task-1"}, "rw_goals.items": {"goal-1", "goal-2", "goal-3"}}
LIST_RS = HERE.parent / "src/branch.rs"
CUTS = {
    # name: (file, [(old, new), ...])
    "launcher": (FENCE_RS, [("    if fs::symlink_metadata(instance.join(RETIRED)).is_ok() {\n        return Err(io::Error::other(RETIRED_ERROR));\n    }\n", "")]),
    "readonly": (LIST_RS, [("SET default_transaction_read_only = on", "SET default_transaction_read_only = off")]),
    # Bug injection: the list silently skips one module. Cross-check should catch it.
    "list-miss-guarded": (LIST_RS, [("    for key in now.union(&was) {\n", "    for key in now.union(&was) {\n        if key.starts_with(\"rw_goals.\") {\n            continue;\n        }\n")]),
    # The same bug with the cross-check also removed. Only the proof's own planted-record check is left.
    "list-miss": (LIST_RS, [("    for key in now.union(&was) {\n", "    for key in now.union(&was) {\n        if key.starts_with(\"rw_goals.\") {\n            continue;\n        }\n"),
                            ("        cross_check(client, &baseline, &list)?;\n", "")]),
}
CUT_NAMES = list(CUTS)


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
    path, edits = CUTS[name]
    original = path.read_text()
    text = original
    for old, new in edits:
        expect(old in text, f"control {name} cuts exactly the intended text")
        text = text.replace(old, new, 1)
    try:
        path.write_text(text)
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
    for name in CUT_NAMES:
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


def recorded(vm, name):
    """Record IDs the saved branch lists, by table."""
    record = vm.js("branch-record", name)
    ids = {}
    for module in record["list"]["modules"]:
        for table, t in module["tables"].items():
            ids[table] = set(t["added"]) | set(t["changed"])
    return record, ids


def missing_planted(ids):
    return {t: sorted(want - ids.get(t, set())) for t, want in PLANTED.items() if want - ids.get(t, set())}


def planted_instance(vm, name):
    vm.guest("import", name)
    vm.guest("activate", name)
    vm.guest("stop-service", name)
    vm.guest("rust-write", name)


def guard(vm):
    say("== guard run: every protection in place")
    vm.guest("source")
    vm.guest("install")
    good = "/var/tmp/p8r/bin/moss-docker-export"
    # No writes: nothing to freeze.
    vm.guest("import", "a")
    vm.guest("activate", "a")
    vm.guest("stop-service", "a")
    refused(vm, "freeze of an instance with no writes", "rollback_no_writes", "freeze", "a", "--bin", good)
    expect(not vm.js("status", "a")["retired"], "a refused freeze leaves the instance unfrozen")
    vm.guest("remove-service", "a")
    # Injected bug: the list skips a module. The freeze must refuse.
    planted_instance(vm, "b")
    expect(vm.js("report", "b")["rollbackBranch"] is None, "before the freeze the import report has no rollback list")
    refused(vm, "freeze with a list that misses a module", "rollback_list_mismatch", "freeze", "b", "--bin", "/var/tmp/p8r/bin/moss-docker-export-list-miss-guarded")
    expect(not vm.js("status", "b")["retired"], "that refused freeze leaves the instance unfrozen")
    # The real freeze.
    line = succeeded(vm, "freeze after writes in three modules", "freeze", "b", "--bin", good)
    for ids in ("note-1", "task-1", "goal-1", "late-1"):
        expect(ids not in line, f"the freeze output carries counts only, not record {ids}")
    record, ids = recorded(vm, "b")
    say(f"  recorded tables: { {t: sorted(v) for t, v in ids.items()} }")
    expect(not missing_planted(ids), f"the list holds every planted record in three modules: missing {missing_planted(ids)}")
    expect(record["backup"]["pinned"] and record["backup"]["restoreShowsList"] and record["backup"]["id"],
           f"the branch backup is pinned and restored with the same list: {record['backup']['id']}")
    mods = {m["module"]: m for m in record["list"]["modules"]}
    expect({"rw_notes", "rw_tasks", "rw_goals"} <= set(mods) and mods["rw_goals"]["added"] == 3 and mods["rw_notes"]["added"] == 2
           and (mods["import_proof"]["added"], mods["import_proof"]["removed"]) == (1, 1),
           f"counts per module are exact (an edited row of a table with no key shows as one removed and one added): { {k: (v['added'], v['changed'], v['removed']) for k, v in mods.items()} }")
    report = vm.js("report", "b")["rollbackBranch"]
    expect(report and report["backup"]["pinned"] and report["list"]["total"]["added"] >= 6, "the import report carries the rollback list")
    succeeded(vm, "restoring the pinned branch on its own", "verify-branch", "b", "--bin", good)
    # After the freeze.
    st = vm.js("status", "b")
    expect(st["retired"] and st["units"] == 0 and not st["rustRunning"], f"Rust is frozen, stopped and unregistered: {st}")
    attempts = vm.js("start-attempts", "b")
    expect(not attempts["rustRunning"] and attempts["serverStarts"] == 0 and attempts["service-start"] != 0, f"every start attempt fails: {attempts}")
    late = vm.js("late-write", "b")
    expect(not late["ok"], f"a write made after the freeze is refused: {late}")
    refused(vm, "release of a frozen instance that took writes", "release_rust_wrote", "release", "b", "--bin", good)
    succeeded(vm, "freeze again is idempotent", "freeze", "b", "--bin", good)
    # A table Rust dropped is listed as removed rows and does not block the freeze.
    planted_instance(vm, "g")
    vm.guest("drop-table", "g")
    succeeded(vm, "freeze after Rust dropped an imported table", "freeze", "g", "--bin", good)
    record, ids = recorded(vm, "g")
    expect(any(t["tableDropped"] for m in record["list"]["modules"] for t in m["tables"].values()),
           "the dropped table is listed with its rows as removed")
    # A freeze that died after the database turned read-only can be run again.
    planted_instance(vm, "h")
    vm.guest("half-freeze", "h")
    succeeded(vm, "freeze retried over a database already read-only", "freeze", "h", "--bin", good)


def controls(vm):
    say("== control runs: one protection cut each; the matching case must wrongly succeed")
    bin_ = "/var/tmp/p8r/bin/"
    # A: list misses a module and the cross-check is gone. The proof's own check must see the gap.
    planted_instance(vm, "c")
    succeeded(vm, "freeze with the list and cross-check cut", "freeze", "c", "--bin", bin_ + "moss-docker-export-list-miss")
    record, ids = recorded(vm, "c")
    gap = missing_planted(ids)
    expect(gap == {"rw_goals.items": ["goal-1", "goal-2", "goal-3"]}, f"control A (list cut): the planted-record check flags the missing module: {gap}")
    # B: read-only setting cut. A late write lands.
    planted_instance(vm, "d")
    succeeded(vm, "freeze with the read-only setting cut", "freeze", "d", "--bin", bin_ + "moss-docker-export-readonly")
    late = vm.js("late-write", "d")
    expect(late["ok"], f"control B (read-only setting cut): a write after the freeze lands: {late}")
    # C: launcher marker check cut. The frozen instance starts again.
    planted_instance(vm, "e")
    # The read-only database also stops a start, so this control freezes without it and cuts the launcher check alone.
    succeeded(vm, "freeze without the read-only setting", "freeze", "e", "--bin", bin_ + "moss-docker-export-readonly")
    use_launcher(vm, "moss-launcher-cut")
    attempts = vm.js("start-attempts", "e")
    expect(attempts["rustRunning"] or attempts["serverStarts"] > 0, f"control C (launcher check cut): the frozen instance starts again: {attempts}")
    vm.guest("stop-service", "e")
    vm.guest("remove-service", "e")
    use_launcher(vm, "moss-launcher")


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
    say("phase8_rollback_after_writes: PASS; rollback worked with every protection in, and each cut protection wrongly allowed its case")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"phase8_rollback_after_writes: FAIL: {error}", file=sys.stderr)
        sys.exit(1)
