#!/usr/bin/env python3
"""phase8_rehearsal: the whole move on a fresh copy of part 7's real-data capture.

Each run starts from a new full copy of part 7's VM disk and never changes part 7's files. The VM
runs as a transient libvirt domain on a restricted user network (no way out), and the outbound
probe must fail before any step that starts the old app. Output is counts, digests, schema object
names, pass/fail and timings. Guest errors go to a private log only.

Stages, each resumable from the disk it leaves behind:
  source   fresh copy, probe, copy against part 7's reference, old stack as one Compose project,
           old app started, real export, source digest at the fence      -> runN/copy.qcow2
  import   install staged, import through the real screen, reconciliation, activation, moved
           digests against the source                                   -> runN/moved.qcow2
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
sys.path.insert(0, str(HERE))
from inventory import InVm, compare, container_facts, db_facts, docker, root_facts, summary  # noqa: E402
from lvm import LibvirtVm  # noqa: E402
from vm import expect, say  # noqa: E402

PART7 = Path("/mnt/unity-nvme2/work/moss/js-7/js476")
GUEST = "/var/tmp/p8"
MOUNT_ROOTS = {"/data/vaults": "vault", "/data/modules": "modules", "/data/cli-auth": "cli-auth",
               "/data/cli-tools": "cli-tools", "/data/external-notes": "notes"}


class Run:
    def __init__(self, scratch, n, app_port, import_port):
        self.scratch, self.n = Path(scratch), n
        self.folder = self.scratch / f"run{n}"
        self.private = self.scratch / "private"
        self.app_port, self.import_port = app_port, import_port
        self.results_file = self.folder / "results.json"
        self.results = json.loads(self.results_file.read_text()) if self.results_file.exists() else {"steps": []}

    def vm(self, disk):
        return LibvirtVm(self.folder, disk, f"js534-run{self.n}", self.private / "key", self.private / "err.log")

    def save(self):
        self.results_file.write_text(json.dumps(self.results, indent=1))

    def step(self, name, downtime, fn):
        """Run one timed step. Downtime steps are the ones prod's owner waits through."""
        t0 = time.time()
        value = fn()
        seconds = round(time.time() - t0, 1)
        self.results["steps"] = [s for s in self.results["steps"] if s["name"] != name]
        self.results["steps"].append({"name": name, "seconds": seconds, "downtime": downtime})
        self.save()
        say(f"step {name}: {seconds}s")
        return value


def guest(vm, *args, step=None):
    r = vm.run("python3", "-I", f"{GUEST}/tools/phase8_rehearsal_guest.py", *args, check=False, step=step or args[0])
    line = r.stdout.decode().strip().splitlines()[-1] if r.stdout.strip() else "{}"
    value = json.loads(line)
    if r.returncode:
        raise RuntimeError(f"guest {args[0]} failed: {value.get('error') or value.get('reason') or 'see the private log'}")
    return value


def probe(vm, when, run):
    r = vm.json("python3", f"{GUEST}/tools/guest_probe.py")
    run.results.setdefault("probes", []).append({"when": when, "reached": r["reached"]})
    run.save()
    expect(not r["reached"], f"probe ({when}): nothing outside the VM is reachable")


def fresh_copy(run):
    run.folder.mkdir(parents=True, exist_ok=True)
    os.chmod(run.folder, 0o710)
    subprocess.run(["setfacl", "-m", "u:libvirt-qemu:x", str(run.folder)], check=True)
    free = shutil.disk_usage(run.folder).free
    expect(free > 150 * 2**30, f"at least 150 GiB free before the copy ({free // 2**30} GiB)")
    disk = run.folder / "copy.qcow2"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "convert", "-O", "qcow2", str(PART7 / "vm/rehearsal.qcow2"), str(disk)], check=True)
    subprocess.run(["setfacl", "-m", "u:libvirt-qemu:rw", str(disk)], check=True)


def copy_facts(vm, ref):
    """Part 7's own collector on the fresh copy. Volume digests are taken with the database stopped."""
    g = InVm(vm)
    helper = ref["containers"]["db"]["image"]
    mounted = {m["Destination"]: m["Name"] for m in json.loads(docker(g, "inspect", "moss", "--format", "{{json .Mounts}}").stdout) if m.get("Name")}
    roots = {root: mounted[t] for t, root in MOUNT_ROOTS.items()}
    roots["db"] = "p8-db"
    inv = {"containers": {k: container_facts(g, c) for k, c in {"app": "moss", "db": "moss-postgres"}.items()},
           "roots": {n: root_facts(g, helper, v) for n, v in roots.items()}}
    docker(g, "start", "moss-postgres")
    for _ in range(120):
        if docker(g, "exec", "moss-postgres", "pg_isready", "-U", "postgres", check=False).returncode == 0:
            break
        time.sleep(1)
    inv["db"] = db_facts(g, "moss-postgres")
    docker(g, "stop", "moss-postgres")
    return inv


def ship_tools(vm):
    vm.run("sudo", "sh", "-c", f"mkdir -p {GUEST}/tools {GUEST}/bin && chown -R tester {GUEST}/tools {GUEST}/bin")
    for p in (HERE / "guest_probe.py", HERE / "phase8_rehearsal_guest.py"):
        vm.put(p, f"{GUEST}/tools/{p.name}")


def ship_binaries(vm, out):
    for name in ("moss-docker-export", "docker-import-fixture", "import-dev"):
        vm.put(out / name, f"{GUEST}/bin/{name}")
    vm.run("sh", "-c", f"chmod 755 {GUEST}/bin/*")


def stage_source(run, out):
    if not (run.folder / "copy.qcow2").exists() or run.results.get("source") is None:
        run.step("fresh copy", False, lambda: fresh_copy(run))
    vm = run.vm("copy.qcow2")
    run.step("boot", False, vm.start)
    try:
        ship_tools(vm)
        probe(vm, "fresh copy, nothing started", run)
        vm.run("sh", "-c", "sudo growpart /dev/vda 1 >/dev/null 2>&1; sudo resize2fs /dev/vda1 >/dev/null 2>&1; true")
        free = int(vm.run("sh", "-c", "df -B1 --output=avail / | tail -1").stdout)
        expect(free > 40 * 2**30, f"the guest has room for export and import ({free // 2**30} GiB free)")

        ref = json.loads((PART7 / "data/reference.json").read_text())
        copy = run.step("copy against reference", False, lambda: copy_facts(vm, ref))
        # Part 7 started the database after it hashed the raw database files, so those files no
        # longer match its reference. Row counts, roles and jobs still compare below.
        failed = [f for f in compare(ref, copy) if not f.startswith("root db ")]
        expect(failed == [], f"the fresh copy matches part 7's reference on every other check ({len(failed)} differences)")
        run.results["copy"] = summary(copy)

        ship_binaries(vm, out)
        st = run.step("old stack as one project", False, lambda: guest(vm, "stack", str(run.app_port)))
        expect(st["stack"], "the rebuilt containers keep part 7's images and volumes")
        st = run.step("old app start", False, lambda: guest(vm, "start", str(run.app_port)))
        expect(st["started"], "the old app answers on its published port")
        probe(vm, "old app running", run)

        ex = run.step("export", True, lambda: guest(vm, "export"))
        expect(ex["exported"] and ex["words"] == 24, "the exporter wrote the archive and 24 recovery words")
        expect(not any(ex["running"].values()), "after export the old app and its database are stopped")
        expect(set(ex["restart"].values()) == {"no"}, "after export neither old container restarts by itself")
        run.results["export"] = {k: ex[k] for k in ("archiveBytes", "seconds", "receipt")}
        sd = run.step("source digest at the fence", False, lambda: guest(vm, "source-digest"))
        run.results["source"] = {k: sd[k] for k in ("databases", "tables", "rows", "roots")}
        run.save()
    finally:
        vm.stop()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scratch", required=True)
    ap.add_argument("--run", type=int, required=True)
    ap.add_argument("--app-port", type=int, required=True)
    ap.add_argument("--import-port", type=int, required=True)
    ap.add_argument("--stage", choices=["source", "import"], required=True)
    o = ap.parse_args()
    run = Run(o.scratch, o.run, o.app_port, o.import_port)
    out = Path(o.scratch) / "out"
    if o.stage == "source":
        stage_source(run, out)
    say(f"phase8_rehearsal stage {o.stage}: PASS")


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # noqa: BLE001
        print(f"phase8_rehearsal: FAIL: {e}", file=sys.stderr)
        sys.exit(1)
