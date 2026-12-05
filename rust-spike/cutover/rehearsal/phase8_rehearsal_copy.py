#!/usr/bin/env python3
"""phase8_rehearsal_copy: the isolated rehearsal copy of prod, proved against a reference inventory.

  phase8_rehearsal_copy.py --vm-folder DIR --data DIR [--out DIR]

Needs `capture.py` to have run (reference.json, backup tars, keys, image exports under --data).
Stages, in order, each one fatal on failure:
  1. Synthetic VM with normal network: the outbound probe must reach a public address (positive control).
  2. Rehearsal VM with no way out: the probe must fail.
  3. Load prod's exact images, restore the backup roots, check their digests, create the stack with prod's keys.
  4. The copy's inventory must match the prod reference (image ID, mounts, roles, row and job counts,
     per-root file counts, bytes and digests). The probe must still fail.
  5. Negative controls on the real copy: a missing role fails, a populated vault replaced by an empty folder fails.
  6. The model fixture and push peer, reached from the VM over a tunnel, record receipts. The probe still fails.
Prod is not touched. Output holds counts and digests only; prod's data, keys and names stay in --data and the VM.
"""
import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "fixtures"))
from inventory import InVm, compare, container_facts, db_facts, docker, require_populated, root_facts, summary  # noqa: E402
from vm import Vm, expect, say  # noqa: E402
import phase8_fixtures_linux as fx  # noqa: E402

GUEST = "/var/tmp/p8"
MOUNT_ROOTS = {"/data/vaults": "vault", "/data/modules": "modules", "/data/cli-auth": "cli-auth",
               "/data/cli-tools": "cli-tools", "/data/external-notes": "notes"}


def probe(vm):
    return vm.json("python3", f"{GUEST}/guest_probe.py")


def stage_synthetic(folder):
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", "flat.qcow2", "-F", "qcow2", "synthetic.qcow2"],
                   cwd=folder, check=True)
    vm = Vm(folder, "synthetic.qcow2", isolated=False)
    vm.start()
    try:
        vm.put(HERE / "guest_probe.py", f"{GUEST}/guest_probe.py")
        r = probe(vm)
        expect(r["reached"], "synthetic VM (normal network): the probe reaches a public address")
        return {"reached": True, "targetsReached": sum(r["tries"].values()), "targets": len(r["tries"])}
    finally:
        vm.stop()
        (Path(folder) / "synthetic.qcow2").unlink(missing_ok=True)


def collect(runner, helper, containers, roots, skip=()):
    inv = {"containers": {k: container_facts(runner, c) for k, c in containers.items()},
           "roots": {n: root_facts(runner, helper, v) for n, v in roots.items() if n not in skip}}
    return inv


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--vm-folder", required=True)
    ap.add_argument("--data", required=True)
    ap.add_argument("--out", default=None)
    ap.add_argument("--model-port", type=int, required=True)
    ap.add_argument("--push-port", type=int, required=True)
    o = ap.parse_args()
    folder, data = Path(o.vm_folder), Path(o.data)
    out = Path(o.out) if o.out else data.parent / "out"
    out.mkdir(parents=True, exist_ok=True)
    ref = json.loads((data / "reference.json").read_text())
    result = {}

    result["synthetic"] = stage_synthetic(folder)

    if not (folder / "rehearsal.qcow2").exists():
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", "flat.qcow2", "-F", "qcow2", "rehearsal.qcow2"],
                       cwd=folder, check=True)
    vm = Vm(folder, "rehearsal.qcow2", isolated=True)
    vm.start()
    guest = InVm(vm)
    probes = []
    try:
        vm.put(HERE / "guest_probe.py", f"{GUEST}/guest_probe.py")
        r = probe(vm)
        probes.append(("before any data", r["reached"]))
        expect(not r["reached"], "rehearsal VM (no way out): the probe reaches nothing, before any prod data is loaded")

        # --- images, exact IDs. The classic image store keeps an image's ID equal to its config digest, as on prod's host.
        vm.run("sudo", "sh", "-c", 'echo \'{"features": {"containerd-snapshotter": false}}\' > /etc/docker/daemon.json && systemctl restart docker')
        expect(docker(guest, "info", "--format", "{{.DriverStatus}}").stdout.decode().count("containerd") == 0,
               "the VM's Docker uses the classic image store")
        for who in ("app", "db"):
            vm.stream_in(data / "images" / f"{who}.tar", "docker", "load")
        want = {k: ref["containers"][k]["image"] for k in ("app", "db")}
        have = {k: docker(guest, "image", "inspect", "--format", "{{.Id}}", v).stdout.decode().strip() for k, v in want.items()}
        expect(have == want, "both images loaded with the same image IDs as prod's containers")
        helper = want["db"]

        # --- restore the backup roots into fresh volumes, no network
        for name in ref["roots"]:
            vol = f"p8-{name}"
            docker(guest, "volume", "create", vol)
            vm.stream_in(data / "backup" / f"{name}.tar", "docker", "run", "-i", "--rm", "--network", "none", "-v", f"{vol}:/r",
                         "--entrypoint", "tar", helper, "-C", "/r", "--numeric-owner", "--xattrs", "-xpf", "-")
        roots = {n: f"p8-{n}" for n in ref["roots"]}
        pre = {n: root_facts(guest, helper, v) for n, v in roots.items()}
        for n in ref["roots"]:
            expect(pre[n] == ref["roots"][n], f"restored root {n}: files, bytes and digest equal prod's reference")

        # --- the stack, on an internal network, with prod's keys
        vm.put(data / "keys" / "app.env", f"{GUEST}/keys/app.env")
        vm.put(data / "keys" / "db.env", f"{GUEST}/keys/db.env")
        vm.run("chmod", "-R", "go-rwx", f"{GUEST}/keys")
        docker(guest, "network", "create", "--internal", "p8net")
        docker(guest, "create", "--name", "moss-postgres", "--network", "p8net", "--restart", "no", "--env-file", f"{GUEST}/keys/db.env",
               "-v", "p8-db:/var/lib/postgresql/data", want["db"])
        args = ["create", "--name", "moss", "--network", "p8net", "--restart", "no", "--env-file", f"{GUEST}/keys/app.env"]
        for m in ref["containers"]["app"]["mounts"]:
            target, ro = m.removesuffix(" ro"), m.endswith(" ro")
            if target in MOUNT_ROOTS:
                vol = roots[MOUNT_ROOTS[target]]
            else:
                expect(target in ref["reconstructed"], f"mount {len(args)} is a captured root or a rebuilt one")
                vol = "p8-r-" + re.sub(r"[^a-z0-9]+", "-", target.lower()).strip("-")
                docker(guest, "volume", "create", vol)
            args += ["-v", f"{vol}:{target}" + (":ro" if ro else "")]
        docker(guest, *args, want["app"])
        # Take the digests from the volumes the app container really mounts, not from the names we meant to pass.
        mounted = {m["Destination"]: m["Name"] for m in json.loads(docker(guest, "inspect", "moss", "--format", "{{json .Mounts}}").stdout) if m.get("Name")}
        roots = {root: mounted[t] for t, root in MOUNT_ROOTS.items()}
        roots["db"] = "p8-db"
        r = probe(vm)
        probes.append(("stack created, nothing started", r["reached"]))
        expect(not r["reached"], "probe still fails with the stack created and nothing running")

        docker(guest, "start", "moss-postgres")
        for _ in range(120):
            if docker(guest, "exec", "moss-postgres", "pg_isready", "-U", "postgres", check=False).returncode == 0:
                break
            time.sleep(1)
        r = probe(vm)
        probes.append(("database running", r["reached"]))
        expect(not r["reached"], "probe still fails with the restored database running")

        # --- the copy against the reference
        containers = {"app": "moss", "db": "moss-postgres"}
        copy = collect(guest, helper, containers, roots, skip=("db",))
        copy["roots"]["db"] = pre["db"]
        copy["db"] = db_facts(guest, "moss-postgres")
        expect(require_populated(ref) == [], "the prod reference is populated (databases, rows, db, vault and modules roots)")
        failed = compare(ref, copy)
        expect(failed == [], f"the copy matches the prod reference on every check ({len(failed)} differences)")
        result["copy"] = summary(copy)
        result["reference"] = summary(ref)
        expect(result["copy"] == result["reference"], "copy summary and reference summary are identical")

        # --- negative controls on the real copy
        roles = [r for r in ref["db"]["roles"] if r != "postgres"]
        expect(bool(roles), "the reference has a role the control can remove")
        victim = roles[0]
        # The copy's own role list with one role removed, in memory. Nothing in the copy's database changes.
        live_db = db_facts(guest, "moss-postgres")
        without = {**live_db, "roles": [r for r in live_db["roles"] if r != victim]}
        missing = compare(ref, {**copy, "db": without})
        expect("roles" in missing, "control: a missing role fails the comparison")
        docker(guest, "volume", "create", "p8-empty")
        emptied = collect(guest, helper, containers, {**roots, "vault": "p8-empty"}, skip=("db",))
        emptied["roots"]["db"], emptied["db"] = pre["db"], copy["db"]
        bad = compare(ref, emptied)
        expect(any(b.startswith("root vault") for b in bad), "control: a populated vault replaced by an empty folder fails")
        again = compare(ref, {**copy, "db": db_facts(guest, "moss-postgres")})
        expect(again == [], "after undoing the role control the copy matches again")
        result["controls"] = {"missingRoleFails": True, "emptyVaultFails": True, "emptyVaultDifferences": len(bad)}

        # --- test peers over a tunnel: receipts recorded, still no way out
        vm.put(HERE.parent / "fixtures" / "smoke_guest.py", f"{GUEST}/smoke_guest.py")
        mrec, prec = out / "model-receipts.jsonl", out / "push-receipts.jsonl"
        mrec.write_text("")
        prec.write_text("")
        tunnel = subprocess.Popen(["ssh", *vm.ssh_args(), "-N", "-o", "ExitOnForwardFailure=yes",
                                   "-R", f"{o.model_port}:127.0.0.1:{o.model_port}", "-R", f"{o.push_port}:127.0.0.1:{o.push_port}",
                                   "tester@127.0.0.1"], stdin=subprocess.DEVNULL)
        procs = {}
        try:
            time.sleep(2)
            expect(tunnel.poll() is None, "the tunnel to the test peers is up")
            procs["model"] = fx.start("model", "127.0.0.1", o.model_port, mrec)
            procs["push"] = fx.start("push", "127.0.0.1", o.push_port, prec)
            cmd = ["python3", f"{GUEST}/smoke_guest.py", "--model", f"http://127.0.0.1:{o.model_port}", "--push", f"http://127.0.0.1:{o.push_port}", "--out", f"{GUEST}/smoke.json"]
            res = vm.run(*cmd, check=False)
            smoke = json.loads(res.stdout.decode().strip().splitlines()[-1])
            expect(res.returncode == 0 and smoke["model"] and smoke["push"], "both test peers answer the VM")
            n_model, n_push = len(mrec.read_text().splitlines()), len(prec.read_text().splitlines())
            expect(n_model >= 1 and n_push >= 1, f"each test peer recorded a receipt ({n_model} model, {n_push} push)")
            fx.stop(procs.pop("model"))
            res = vm.run(*cmd, check=False)
            smoke2 = json.loads(res.stdout.decode().strip().splitlines()[-1])
            expect(any(e.startswith("model:") for e in smoke2["errors"]) and smoke2["push"], "control: stopping the model peer fails the model call only")
            result["peers"] = {"modelReceipts": n_model, "pushReceipts": n_push}
            r = probe(vm)
            probes.append(("test peers reachable", r["reached"]))
            expect(not r["reached"], "probe still fails while the test peers are reachable")
        finally:
            for p in procs.values():
                fx.stop(p)
            tunnel.terminate()
        result["probes"] = [{"when": w, "reached": x} for w, x in probes]
    finally:
        vm.stop()
    (out / "results.json").write_text(json.dumps(result, indent=1))
    say("phase8_rehearsal_copy: PASS " + json.dumps({"differences": 0, "probes": len(probes)}))


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        print(f"phase8_rehearsal_copy: FAIL: {e}", file=sys.stderr)
        sys.exit(1)
