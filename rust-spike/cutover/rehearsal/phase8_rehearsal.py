#!/usr/bin/env python3
"""phase8_rehearsal: the whole move on a fresh copy of part 7's real-data capture.

Each run starts from a new full copy of part 7's VM disk and never changes part 7's files. The VM
runs as a transient libvirt domain on a restricted user network (no way out), and the outbound
probe must fail before any step that starts the old app. Output is counts, digests, schema object
names, pass/fail and timings. Guest errors go to a private log only.

Stages, each resumable from the disk it leaves behind:
  source        fresh copy, probe, copy against part 7's reference, old stack as one Compose
                project, old app started, real export, source digest at the fence -> copy.qcow2
  import        install staged, import through the real screen, reconciliation, activation
                                                                                 -> import.qcow2
  import-checks moved digests, accounts, moved server start, sessions, phone, reads -> live.qcow2
  controls      an unmatched digest and a stranded account must each fail     (control.qcow2)
  after         reboot, server back, chat with tools through the model fixture  (after.qcow2)
  rollback      before-writes rollback on the activated copy             (rollback.qcow2/import)
  after-writes  after-writes rollback: retire refuses, branch frozen, old app fenced
                                                                           (rollback.qcow2/live)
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

# Part 7 capture folder (its vm/ and data/), set from --part7.
PART7 = Path()
# Tables the import itself may change, fixed from the code before any result was read:
# offline migrations record themselves, reconciliation holds or completes pending jobs and pauses
# rotated connectors, and the shared-computer notice adds rows. Path remapping adds the tables the
# import report names. Every other source table must match row for row.
# "same" keeps the row count; "grow" may only add rows; "empty" ends with no rows.
IMPORT_WRITES = {
    "app.schema_migrations": ("grow", "backup/src/import/database.rs:349 offline migrations"),
    "app.module_schema_migrations": ("grow", "backup/src/import/database.rs:349 offline migrations"),
    "pgboss.job": ("same", "backup/src/reconcile.rs:465-468 pending jobs held or completed"),
    "app.connector_accounts": ("same", "backup/src/reconcile.rs:471 rotated connectors paused"),
    "app.notifications": ("grow", "backup/src/import/database.rs:362 shared-computer notice"),
    "app.better_auth_sessions": ("empty", "backup/src/import/database.rs:405 every carried sign-in ends, auth_sessions too (JS-541)"),
}


def unexpected_changes(md):
    """Source tables that changed outside the import's own declared writes, or broke their count rule."""
    bad = []
    for t in md["differ"]:
        rule = IMPORT_WRITES.get(t, (None,))[0]
        src, moved = md["differCounts"][t]
        if rule is None or (rule == "same" and moved != src) or (rule == "grow" and moved < src) or (rule == "empty" and moved != 0):
            bad.append(t)
    return bad
GUEST = "/var/tmp/p8"
LATER_DISKS = ("live.qcow2", "after.qcow2", "control.qcow2", "rollback.qcow2")
LATER_RESULTS = ("screen", "originsStandin", "moved", "accounts", "sessions", "phoneAfter", "reads", "reboot", "chat", "controls", "rollback", "afterWrites", "findings")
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

    def vm(self, disk, name=None):
        return LibvirtVm(self.folder, disk, name or f"js534-run{self.n}", self.private / "key", self.private / "err.log")

    def overlay(self, disk, base):
        """A fresh throwaway layer; `base` stays untouched from here on."""
        path = self.folder / disk
        path.unlink(missing_ok=True)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", base, "-F", "qcow2", str(path)], check=True)
        subprocess.run(["setfacl", "-m", "u:libvirt-qemu:rw", str(path)], check=True)
        return path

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
    vm.put(HERE.parent.parent / "shell/connect/path-columns.json", f"{GUEST}/tools/path-columns.json")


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
    # An import rerun voids everything built on the last one.
    for stale in LATER_DISKS:
        (run.folder / stale).unlink(missing_ok=True)
    for key in LATER_RESULTS:
        run.results.pop(key, None)
    run.results["steps"] = [x for x in run.results["steps"] if not x["name"].startswith("screen: ")]
    run.save()
    run.overlay("import.qcow2", "copy.qcow2")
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
        finish_import(run, vm)
    finally:
        vm.stop()


def finish_import(run, vm):
    """From the moved digests on. `vm` runs on import.qcow2 as activation left it."""
    try:
        check_moved(run, vm)
    finally:
        vm.stop()
    # import.qcow2 stays as activation left it, before the moved server ever ran: the base for
    # the before-writes rollback. Everything after runs on a layer above it.
    run.overlay("live.qcow2", "import.qcow2")
    vm = run.vm("live.qcow2")
    run.step("boot the activated copy", False, vm.start)
    try:
        probe(vm, "activated copy booted, nothing started", run)
        # Stand-in: the moved server refuses the carried https front (Not done), so drop it.
        so = run.step("stand-in: drop origins the moved server refuses", True, lambda: guest(vm, "origins-standin"))
        run.results["originsStandin"] = so
        rs = run.step("moved server start", True, lambda: guest(vm, "rust-start", str(run.app_port)))
        expect(rs["https"] in ("2xx", "3xx"), "the moved server answers https on the old port")
        probe(vm, "moved server running", run)
        check_sessions(run, vm)
        ph = run.step("phone browser after the move", False, lambda: browser_client(run, vm, "after"))
        run.results["phoneAfter"] = ph
        run.save()
        # The old plain-http address must land on Rust pages at the same port. Its draft, worker
        # and sign-in stay with the old origin: a one-time effect of the move (coordinator, JS-534),
        # recorded, not failed.
        if not (ph.get("rustPage") and ph.get("samePort") and ph.get("scheme") == "https"):
            finding(run, "phoneAfter", "the old installed app's address does not land on Rust pages at the same port")
        run.results["phoneAfter"]["notes"] = {"draftCarried": bool(ph.get("drawerDraft")),
                                              "workerOnNewOrigin": bool(ph.get("worker")), "signedIn": ph.get("me")}
        run.save()
        rd = run.step("one read per module", False, lambda: browser_client(run, vm, "reads"))
        run.results["reads"] = rd
        run.save()
        if not rd.get("ok"):
            finding(run, "reads", f"no module answers on the moved server (stopped at {rd.get('at')}, "
                    f"module list {rd.get('navStatus')}, modules read {len(rd.get('modules') or {})})")
    finally:
        vm.stop()


def stage_import_checks(run):
    """Resumes after a passed import screen, from the moved digests on, without importing again."""
    expect((run.results.get("screen") or {}).get("ok"), "the import screen moved and activated this run's copy")
    for stale in LATER_DISKS:
        (run.folder / stale).unlink(missing_ok=True)
    for key in LATER_RESULTS:
        if key != "screen":
            run.results.pop(key, None)
    run.save()
    vm = run.vm("import.qcow2")
    try:
        vm.start()
        ship_tools(vm)
        probe(vm, "import checks, nothing started", run)
    except BaseException:
        vm.stop()
        raise
    finish_import(run, vm)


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
        if not ch["ok"]:
            finding(run, "chat", f"chat did not use a tool through the local model fixture ({ch['reason']})")
    finally:
        forward.terminate()
        fixture.terminate()


def stage_after(run, model_port):
    """Boots a throwaway layer over the moved copy. The boot itself is the reboot check."""
    expect(run.results.get("moved") is not None, "the import stage finished on this run's copy")
    disk = run.overlay("after.qcow2", "live.qcow2")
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
    disk = run.overlay("control.qcow2", "live.qcow2")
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


def stage_rollback(run):
    """The default rollback before any Rust write, on a throwaway layer over the activated copy:
    retire the moved server, then release the old app's fence with the real exporter."""
    expect(run.results.get("moved") is not None, "the import stage finished on this run's copy")
    disk = run.overlay("rollback.qcow2", "import.qcow2")
    vm = run.vm("rollback.qcow2")
    vm.start()
    res = {}
    try:
        ship_tools(vm)
        probe(vm, "rollback, before retiring", run)
        port = str(run.app_port)
        res["start"] = guest(vm, "rollback-state", port)
        early = guest(vm, "rollback", "release")
        expect(early["code"] == "release_not_retired", f"release before retiring refuses ({early['code']})")
        rt = run.step("rollback: retire the moved server", True, lambda: guest(vm, "rollback", "retire"))
        res["retire"] = rt
        run.results["rollback"] = res
        run.save()
        expect(rt["ok"], f"retire finds no Rust write ({rt['code']}, {len(rt['changedTables'])} changed tables)")
        st = guest(vm, "rollback-state", port)
        expect(st["retired"] and st["units"] == 0 and st["rustRunning"] == 0, f"Rust is retired, stopped and unregistered ({st})")
        at = guest(vm, "start-attempts")
        res["startAttempts"] = at
        expect(at["rustRunning"] == 0 and at["service-start"] != 0, f"no way starts the retired server ({at})")
        guest(vm, "old-tamper", "on")
        bad = guest(vm, "rollback", "release")
        guest(vm, "old-tamper", "off")
        expect(bad["code"] == "release_data_changed", f"release refuses on a changed old vault ({bad['code']})")
        st = guest(vm, "rollback-state", port)
        expect(not any(st["oldRunning"].values()), "after that refusal the old side is still stopped")
        cmp = run.step("rollback: old data against the fence digest", False, lambda: guest(vm, "old-compare", "all"))
        res["oldStopped"] = cmp
        expect(cmp["equal"], f"with the old side stopped, every old table and root equals the fence digest ({cmp['differ']}, {cmp['roots']})")
        rl = run.step("rollback: release the old app", True, lambda: guest(vm, "rollback", "release"))
        res["release"] = rl
        expect(rl["ok"] and rl["dataMatches"], f"release restarts the old app ({rl['code']})")
        probe(vm, "rollback, old app released", run)
        st = guest(vm, "rollback-state", port)
        res["released"] = st
        expect(all(st["oldRunning"].values()) and st["rustRunning"] == 0 and st["receiptStage"] == "released",
               f"the old app runs and Rust does not ({st})")
        up = guest(vm, "old-compare", "users")
        expect(up["equal"], f"after release the account tables and every root still equal the fence digest ({up['differ']})")
        vm.stop()
        run.step("rollback: reboot", False, vm.start)
        probe(vm, "rollback, after a reboot", run)
        st = guest(vm, "rollback-state", port)
        res["afterReboot"] = st
        expect(all(st["oldRunning"].values()) and st["rustRunning"] == 0 and st["units"] == 0,
               f"after a reboot only the old side runs ({st})")
        at = guest(vm, "start-attempts")
        expect(at["rustRunning"] == 0, f"after a reboot the retired server still cannot start ({at})")
        res["pass"] = True
    finally:
        run.results["rollback"] = res
        run.save()
        vm.stop()
        disk.unlink(missing_ok=True)


def stage_after_writes(run):
    """Rollback once the moved server has taken writes, on a throwaway layer over the live copy: the
    default rollback refuses, the branch is frozen and pinned, and the old app stays fenced."""
    expect(run.results.get("sessions") is not None, "the live part of the import stage finished on this run's copy")
    disk = run.overlay("rollback.qcow2", "live.qcow2")
    vm = run.vm("rollback.qcow2")
    vm.start()
    res = {}
    try:
        ship_tools(vm)
        probe(vm, "after-writes rollback", run)
        port = str(run.app_port)
        rt = guest(vm, "rollback", "retire")
        res["retire"] = rt
        expect(rt["code"] == "rollback_rust_wrote" and rt["changedTables"],
               f"retire refuses once Rust has written ({rt['code']}, {len(rt['changedTables'])} tables)")
        fz = run.step("rollback after writes: freeze and pin the branch", True, lambda: guest(vm, "rollback", "freeze"))
        res["freeze"] = fz
        run.results["afterWrites"] = res
        run.save()
        expect(fz["ok"] and fz["list"], f"freeze pins a backup of the Rust branch ({fz['code']})")
        vb = run.step("rollback after writes: verify the pinned branch", False, lambda: guest(vm, "rollback", "verify"))
        res["verify"] = vb
        expect(vb["ok"] and vb["list"] == fz["list"] and vb["backupId"] == fz["backupId"],
               f"the pinned backup restores and lists the same records ({vb['code']})")
        rl = guest(vm, "rollback", "release")
        res["release"] = rl
        expect(rl["code"] == "release_rust_wrote", f"the old app cannot start on the fenced original once Rust wrote ({rl['code']})")
        st = guest(vm, "rollback-state", port)
        res["state"] = st
        expect(not any(st["oldRunning"].values()) and st["rustRunning"] == 0 and st["retired"],
               f"both sides stay stopped until the owner reconciles ({st})")
        res["pass"] = True
    finally:
        run.results["afterWrites"] = res
        run.save()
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
    if md.get("otherSourceDatabases"):
        finding(run, "otherDatabases", f"{md['otherSourceDatabases']} other source database(s) not carried by the move")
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
    # Sessions either carry over, or every old one is refused for good (fork 7.8: one fresh sign-in
    # for everyone). A cookie refused only by name, whose token still works under the other name,
    # is neither: recorded as a finding so the rest of the run still measures.
    if se["oldCookieHttps"] == "200":
        outcome = "carried"
    elif se["oldCookieHttps"] == "401" and se.get("oldTokenUnderOtherName") == "401":
        outcome = "revoked"
    elif se.get("oldTokenUnderOtherName") is None:
        outcome = "not measured"
        finding(run, "sessions", "old sessions not measured: the old cookie jar held no session cookie")
    else:
        outcome = "refused by cookie name, token still valid"
        finding(run, "sessions", "old sessions neither carry over nor are revoked: the old cookie name is ignored "
                "over https, but its token still signs in under the https name")
    run.results["sessions"]["outcome"] = outcome
    run.save()
    print(f"sessions: {outcome}", flush=True)


def finding(run, key, text):
    """A proof criterion the run measured as failing; the run goes on, the summary lists it."""
    found = run.results.setdefault("findings", {})
    found[key] = text
    run.save()
    print(f"FINDING ({key}): {text}", flush=True)


def main():
    global PART7
    ap = argparse.ArgumentParser()
    ap.add_argument("--scratch", required=True)
    ap.add_argument("--part7", required=True, help="part 7 capture folder")
    ap.add_argument("--run", type=int, required=True)
    ap.add_argument("--app-port", type=int, required=True)
    ap.add_argument("--import-port", type=int, required=True)
    ap.add_argument("--stage", choices=["source", "import", "after", "controls", "rollback", "after-writes", "import-checks"], required=True)
    ap.add_argument("--model-port", type=int)
    ap.add_argument("--no-rename", action="store_true", help="the build accepts every name (JS-535)")
    ap.add_argument("--no-aside", action="store_true", help="the build accepts carried JSON over 16 MiB")
    o = ap.parse_args()
    PART7 = Path(o.part7)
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
    elif o.stage == "rollback":
        stage_rollback(run)
    elif o.stage == "after-writes":
        stage_after_writes(run)
    elif o.stage == "import-checks":
        stage_import_checks(run)
    found = run.results.get("findings") or {}
    if found:
        say(f"phase8_rehearsal stage {o.stage}: PASS, with {len(found)} findings on the run so far: {', '.join(sorted(found))}")
    else:
        say(f"phase8_rehearsal stage {o.stage}: PASS")


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # noqa: BLE001
        print(f"phase8_rehearsal: FAIL: {e}", file=sys.stderr)
        sys.exit(1)
