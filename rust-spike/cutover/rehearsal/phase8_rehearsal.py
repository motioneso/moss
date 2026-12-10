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
import hashlib
import json
import os
import re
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
# Tables the import itself may change, fixed from the code before any result was read:
# offline migrations record themselves, reconciliation holds or completes pending jobs and pauses
# rotated connectors, and the shared-computer notice adds rows. Path remapping adds the tables the
# import report names. Every other source table must match row for row.
# "same" keeps the row count; "grow" may only add rows.
IMPORT_WRITES = {
    "app.schema_migrations": ("grow", "backup/src/import/database.rs:349 offline migrations"),
    "app.module_schema_migrations": ("grow", "backup/src/import/database.rs:349 offline migrations"),
    "pgboss.job": ("same", "backup/src/reconcile.rs:465-468 pending jobs held or completed"),
    "app.connector_accounts": ("same", "backup/src/reconcile.rs:471 rotated connectors paused"),
    "app.notifications": ("grow", "backup/src/import/database.rs:362 shared-computer notice"),
}


def unexpected_changes(md):
    """Source tables that changed outside the import's own declared writes, or broke their count rule."""
    bad = []
    for t in md["differ"]:
        rule = IMPORT_WRITES.get(t, (None,))[0]
        src, moved = md["differCounts"][t]
        if rule is None or (rule == "same" and moved != src) or (rule == "grow" and moved < src):
            bad.append(t)
    return bad
GUEST = "/var/tmp/p8"
MOUNT_ROOTS = {"/data/vaults": "vault", "/data/modules": "modules", "/data/cli-auth": "cli-auth",
               "/data/cli-tools": "cli-tools", "/data/external-notes": "notes"}


class Run:
    def __init__(self, scratch, n, app_port, import_port):
        self.scratch, self.n = Path(scratch), n
        self.folder = self.scratch / f"run{n}"
        self.private = self.scratch / "private"
        self.app_port, self.import_port = app_port, import_port
        self.rename = True
        self.aside = True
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
    parity = HERE.parent / "parity"
    for p in (HERE / "guest_probe.py", HERE / "phase8_rehearsal_guest.py", parity / "chat_row.py",
              parity / "parity_core.py", parity / "standin_agent.py"):
        vm.put(p, f"{GUEST}/tools/{p.name}")


def ship_binaries(vm, out):
    for name in ("moss-docker-export", "docker-import-fixture", "import-dev"):
        vm.put(out / name, f"{GUEST}/bin/{name}")
    vm.run("sh", "-c", f"chmod 755 {GUEST}/bin/*")


def stage_source(run, out):
    # Every source stage starts from part 7's capture; overlays on an older copy are void.
    for stale in ("import.qcow2", "after.qcow2"):
        (run.folder / stale).unlink(missing_ok=True)
    run.results = {"steps": []}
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
        expect(st["stack"], "the rebuilt containers keep part 7's images and volumes, each setting once")
        st = run.step("old app start", False, lambda: guest(vm, "start", str(run.app_port)))
        expect(st["started"], "the old app answers on its published port")
        probe(vm, "old app running", run)
        pl = run.step("test account on the old app", False, lambda: guest(vm, "plant", str(run.app_port)))
        run.results["plant"] = pl
        expect(pl["signUp"] == "200" and pl["approved"] == 1 and pl["signIn"] == "200" and pl["me"] == "200",
               "the declared test account signs up, is approved and signs in on the old app")
        ph = run.step("phone browser on the old app", False, lambda: browser_client(run, vm, "before"))
        run.results["phoneBefore"] = ph
        expect(ph["ok"], "a phone-sized browser signs in, the old worker activates and a draft is saved")

        sp = run.step("links in captured folders", False, lambda: guest(vm, "specials"))
        run.results["links"] = sp
        expect(all(sp[k]["links"] == 0 and sp[k]["other"] == 0 for k in ("vault", "notes", "modules")),
               "the folders the plan copies hold no links or special files")
        if run.rename:
            # Stand-in until JS-535: the import refuses non-ASCII names, so the owner renames them first.
            run.results["nameRefs"] = run.step("old rows naming refused files", False, lambda: guest(vm, "name-refs"))
            rn = run.step("rename refused file names", False, lambda: guest(vm, "rename-names"))
            expect(rn["refusedAfter"] == 0, "no carried file name is refused after the rename")
            run.results["renamed"] = rn
        if run.aside:
            # Stand-in: the import refuses any carried .json over 16 MiB (backup/src/import/database.rs:315).
            ab = run.step("set aside oversized JSON files", False, lambda: guest(vm, "aside-big-json"))
            expect(ab["leftAfter"] == 0, "no carried JSON file is over the import's 16 MiB limit after the set-aside")
            run.results["setAside"] = ab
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


def tunnel(vm, local, remote):
    """A loopback forward through the VM's ssh, added without a restart."""
    p = subprocess.Popen(["ssh", *vm.ssh_args(), "-N", "-o", "ExitOnForwardFailure=yes",
                          "-L", f"127.0.0.1:{local}:127.0.0.1:{remote}", "tester@127.0.0.1"],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(2)
    expect(p.poll() is None, f"the forward to guest port {remote} is up")
    return p


def import_reasons():
    """Digest prefix -> error name for the import backend's fixed sentences (backup/src/import/mod.rs)."""
    src = (HERE.parents[1] / "backup/src/import/mod.rs").read_text()
    body = src[src.index("pub fn reason"):src.index("impl std::fmt::Display")]
    return {hashlib.sha256(text.encode()).hexdigest()[:16]: name
            for name, text in re.findall(r'Self::(\w+)(?:\(_\))? => "([^"]+)"', body)}


IMPORT_REASONS = import_reasons()

def browser_import(run, vm, scratch):
    """The real import screen in a real browser. The recovery words go from the guest to the
    browser through this process's memory and are never printed."""
    words = vm.run("cat", f"{GUEST}/work/words").stdout.decode().strip()
    tools = scratch / "browser"
    tools.mkdir(exist_ok=True)
    shutil.copy(HERE / "phase8-rehearsal-import.mjs", tools / "import.mjs")
    if not (tools / "node_modules").exists():
        (tools / "node_modules").symlink_to(Path.home() / "Jarv1s/node_modules")
    fwd = tunnel(vm, run.import_port, run.import_port)
    try:
        r = subprocess.run(["node", str(tools / "import.mjs")], capture_output=True, timeout=4 * 3600,
                           input=json.dumps({"origin": f"https://127.0.0.1:{run.import_port}", "words": words}).encode())
    finally:
        fwd.terminate()
    line = r.stdout.decode().strip().splitlines()[-1] if r.stdout.strip() else "{}"
    return json.loads(line)


def browser_client(run, vm, mode):
    """The phone-sized browser profile that crosses the move (phase8-rehearsal-client.mjs). The
    profile lives in private scratch; the test password goes from the guest to the browser in memory."""
    plant = json.loads(vm.run("cat", f"{GUEST}/private/plant.json").stdout)
    tools = run.scratch / "browser"
    tools.mkdir(exist_ok=True)
    shutil.copy(HERE / "phase8-rehearsal-client.mjs", tools / "client.mjs")
    if not (tools / "node_modules").exists():
        (tools / "node_modules").symlink_to(Path.home() / "Jarv1s/node_modules")
    profile = run.private / (f"run{run.n}-phone-profile" if mode != "reads" else f"run{run.n}-reads-profile")
    if mode in ("before", "reads"):
        shutil.rmtree(profile, ignore_errors=True)
    profile.mkdir(mode=0o700, exist_ok=True)
    fwd = tunnel(vm, run.app_port, run.app_port)
    try:
        r = subprocess.run(["node", str(tools / "client.mjs")], capture_output=True, timeout=900, input=json.dumps(
            {"mode": mode, "origin": f"{'https' if mode == 'reads' else 'http'}://127.0.0.1:{run.app_port}", "profile": str(profile),
             "email": plant["email"], "password": plant["password"], "draft": f"rehearsal draft run {run.n}"}).encode())
    finally:
        fwd.terminate()
    line = r.stdout.decode().strip().splitlines()[-1] if r.stdout.strip() else "{}"
    return json.loads(line)


def stage_import(run, out):
    expect(run.results.get("source") is not None, "the source stage finished on this run's copy")
    disk = run.folder / "import.qcow2"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", "copy.qcow2", "-F", "qcow2", str(disk)], check=True)
    subprocess.run(["setfacl", "-m", "u:libvirt-qemu:rw", str(disk)], check=True)
    vm = run.vm("import.qcow2")
    run.step("boot after export", False, vm.start)
    try:
        ship_tools(vm)
        probe(vm, "after export, before import", run)
        ship_binaries(vm, out)
        if not (out / "install.tgz").exists():
            subprocess.run(["tar", "-czf", str(out / "install.tgz"), "-C", str(run.scratch / "staged"), "."], check=True)
        vm.put(out / "install.tgz", f"{GUEST}/install.tgz")
        pr = guest(vm, "prepare")
        expect(pr["prepared"], "the staged install is unpacked")
        expect(pr["keyringDaemons"] == 1, f"exactly one key store runs ({pr['keyringDaemons']})")
        expect(guest(vm, "screen-start", str(run.import_port))["screen"], "the import screen answers")
        try:
            b = run.step("import through the screen", True, lambda: browser_import(run, vm, run.scratch))
        finally:
            guest(vm, "screen-stop")
        run.results["screen"] = b
        run.save()
        expect(b.get("ok"), f"the import screen moved and activated the copy (stopped at {b.get('failedAt')}, {b.get('code')}, "
                            f"{IMPORT_REASONS.get(b.get('alertDigest'), b.get('alertDigest'))})")
        for name, seconds in b["steps"].items():
            run.results["steps"].append({"name": f"screen: {name}", "seconds": seconds, "downtime": True, "within": "import through the screen"})
        check_moved(run, vm)
        rs = run.step("moved server start", True, lambda: guest(vm, "rust-start", str(run.app_port)))
        expect(rs["https"] in ("2xx", "3xx"), "the moved server answers https on the old port")
        probe(vm, "moved server running", run)
        check_sessions(run, vm)
        ph = run.step("phone browser after the move", False, lambda: browser_client(run, vm, "after"))
        run.results["phoneAfter"] = ph
        rd = run.step("one read per module", False, lambda: browser_client(run, vm, "reads"))
        run.results["reads"] = rd
        run.save()
    finally:
        vm.stop()


def chat_check(run, vm, model_port):
    """Chat with a tool on the moved copy. The model fixture runs on this host and is reached through a
    reverse forward, so the guest still has no way out."""
    sys.path.insert(0, str(HERE.parent / "fixtures"))
    import phase8_fixtures_linux as fx
    receipts = run.private / f"run{run.n}-model-receipts.jsonl"
    receipts.unlink(missing_ok=True)
    fixture = fx.start("model", "127.0.0.1", model_port, receipts)
    forward = subprocess.Popen(["ssh", *vm.ssh_args(), "-N", "-o", "ExitOnForwardFailure=yes",
                                "-R", f"127.0.0.1:{model_port}:127.0.0.1:{model_port}", "tester@127.0.0.1"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(2)
        expect(forward.poll() is None, "the reverse forward to the model fixture is up")
        ch = run.step("chat with a tool", False, lambda: guest(vm, "chat", "auto", f"http://127.0.0.1:{model_port}"))
        run.results["chat"] = ch
        run.save()
        expect(ch["ok"], f"chat used a tool through the local model fixture ({ch['reason']})")
    finally:
        forward.terminate()
        fixture.terminate()


def stage_after(run, model_port):
    """Boots a throwaway layer over the moved copy. The boot itself is the reboot check."""
    expect(run.results.get("moved") is not None, "the import stage finished on this run's copy")
    disk = run.folder / "after.qcow2"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", "import.qcow2", "-F", "qcow2", str(disk)], check=True)
    subprocess.run(["setfacl", "-m", "u:libvirt-qemu:rw", str(disk)], check=True)
    vm = run.vm("after.qcow2")
    run.step("reboot after the move", False, vm.start)
    try:
        ship_tools(vm)
        probe(vm, "after a reboot", run)
        rb = run.step("moved server back after reboot", False, lambda: guest(vm, "reboot-state", str(run.app_port)))
        run.results["reboot"] = rb
        expect(rb["https"] in ("2xx", "3xx"), "the moved server comes back by itself after a reboot")
        expect(not any(rb["oldRunning"].values()), "the old containers stay stopped after a reboot")
        chat_check(run, vm, model_port)
        run.save()
    finally:
        vm.stop()


def stage_controls(run):
    """Shows the checks fail: one changed file, one stranded account. Throwaway layer, deleted after."""
    expect(run.results.get("moved") is not None, "the import stage finished on this run's copy")
    disk = run.folder / "control.qcow2"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", "import.qcow2", "-F", "qcow2", str(disk)], check=True)
    subprocess.run(["setfacl", "-m", "u:libvirt-qemu:rw", str(disk)], check=True)
    vm = run.vm("control.qcow2")
    vm.start()
    try:
        ship_tools(vm)
        probe(vm, "controls", run)
        guest(vm, "tamper-one", "auto")
        md = guest(vm, "moved-digest", "auto")
        expect(md["roots"].get("notes") is False, "the digest check fails when one moved file changes")
        r = vm.run("python3", "-I", f"{GUEST}/tools/phase8_rehearsal_guest.py", "accounts", "auto", "control",
                   check=False, step="accounts control")
        ac = json.loads(r.stdout.decode().strip().splitlines()[-1])
        expect(r.returncode != 0 and ac["pass"] is False and ac["stranded"] >= 1,
               "the account check fails on a stranded account")
        run.results["controls"] = {"changedFileCaught": True, "strandedAccountCaught": True,
                                   "otherRootsStillMatch": all(v for k, v in md["roots"].items() if k != "notes")}
        run.save()
    finally:
        vm.stop()
        disk.unlink(missing_ok=True)


def check_moved(run, vm):
    """Taken after activation and before the moved server's first start, so only the import has written."""
    md = run.step("moved digests", False, lambda: guest(vm, "moved-digest", "auto"))
    unexpected = unexpected_changes(md)
    run.results["moved"] = {**md, "unexpected": unexpected}
    run.save()
    expect(not md["onlySource"], f"every source table exists on the moved copy ({len(md['onlySource'])} missing)")
    expect(not unexpected, f"every source table outside the import's own writes matches row for row ({unexpected})")
    expect(all(md["roots"].values()), f"every captured root matches file for file ({md['roots']})")
    ac = guest(vm, "accounts", "auto")
    run.results["accounts"] = ac
    run.save()
    expect(ac["pass"], f"no account is stranded ({ac['stranded']} of {ac['accounts']})")


def check_sessions(run, vm):
    se = guest(vm, "sessions", str(run.app_port))
    run.results["sessions"] = se
    run.save()
    expect(se["signIn"] == "200" and se["me"] == "200", "the test account signs in on the moved server")
    expect(se["wrongPassword"] in ("401", "403"), "a wrong password is refused")
    # Sessions carry over when the old app's cookie works on the moved server. Anything else is a
    # finding to explain, never a pass by default.
    expect(se["oldCookieHttps"] == "200", f"the old app's session cookie carries over ({se['oldCookieHttps']})")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scratch", required=True)
    ap.add_argument("--run", type=int, required=True)
    ap.add_argument("--app-port", type=int, required=True)
    ap.add_argument("--import-port", type=int, required=True)
    ap.add_argument("--stage", choices=["source", "import", "after", "controls"], required=True)
    ap.add_argument("--model-port", type=int)
    ap.add_argument("--no-rename", action="store_true", help="the build accepts every name (JS-535)")
    ap.add_argument("--no-aside", action="store_true", help="the build accepts carried JSON over 16 MiB")
    o = ap.parse_args()
    run = Run(o.scratch, o.run, o.app_port, o.import_port)
    run.rename = not o.no_rename
    run.aside = not o.no_aside
    out = Path(o.scratch) / "out"
    if o.stage == "source":
        stage_source(run, out)
    elif o.stage == "import":
        stage_import(run, out)
    elif o.stage == "after":
        stage_after(run, o.model_port)
    elif o.stage == "controls":
        stage_controls(run)
    say(f"phase8_rehearsal stage {o.stage}: PASS")


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # noqa: BLE001
        print(f"phase8_rehearsal: FAIL: {e}", file=sys.stderr)
        sys.exit(1)
