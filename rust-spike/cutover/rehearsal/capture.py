#!/usr/bin/env python3
"""capture: read-only capture of the stopped prod install into a private scratch folder.

  capture.py --data DIR

Prod is never started, stopped or written. The only things done to it are `docker inspect`, and
helper containers that mount prod's volumes read-only with no network. The helper image is the one
prod's database already uses, so nothing is pulled. Everything private lands under DIR (mode 700):
backup tars per captured root, prod's container environment as env files (never printed), the two
image exports, and reference.json (the reference inventory). Stdout and logs get counts and digests only.
"""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from inventory import Host, container_facts, db_facts, digest, docker, root_facts, summary  # noqa: E402
from vm import expect, say  # noqa: E402

PROJECT = "jarv1s-prod"
APP, DB = "moss", "moss-postgres"
HOME = Path.home()
# Captured roots: archive name -> prod source. Volumes by name, one live folder (snapshotted first).
ROOTS = {
    "db": f"{PROJECT}_jarv1s-postgres-data",
    "vault": f"{PROJECT}_jarv1s-vault-data",
    "modules": f"{PROJECT}_jarv1s-modules",
    "cli-auth": f"{PROJECT}_jarv1s-cli-auth",
    "cli-tools": f"{PROJECT}_jarv1s-cli-tools",
    "notes": str(HOME / "obsidian-vault"),
}
# Mounts of the app container that are rebuilt, not copied (empty sockets, model cache, control folder).
RECONSTRUCTED = ["/run/jarv1s", "/app/.cache/huggingface", "/data/control", "/run/moss-sports-browser"]


def state(host, name):
    f = '{{.State.Running}} {{.State.StartedAt}} {{.State.FinishedAt}}'
    return docker(host, "inspect", "--format", f, name).stdout.decode().strip()


def write_private(path, data):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "wb") as f:
        f.write(data)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", required=True)
    o = ap.parse_args()
    data = Path(o.data)
    for d in (data, data / "backup", data / "keys", data / "images"):
        d.mkdir(mode=0o700, parents=True, exist_ok=True)
        d.chmod(0o700)
    host = Host()
    free = os.statvfs(data).f_bavail * os.statvfs(data).f_frsize
    expect(free > 40 * 2**30, "at least 40 GiB free in the scratch folder")

    # 1. The stopped state is the capture point. Record it, and check it again at the end.
    before = {n: state(host, n) for n in (APP, DB, "moss-sports-browser")}
    expect(all(s.startswith("false ") for s in before.values()), "prod's app, database and browser helper are all stopped")
    app_c, db_c = container_facts(host, APP), container_facts(host, DB)
    helper = db_c["image"]
    say("capture point: three prod containers stopped; app image and database image recorded")

    # Docker creates a missing named volume on first use. Refuse to run if any source is missing.
    for name, src in ROOTS.items():
        if name != "notes":
            expect(docker(host, "volume", "inspect", src, check=False).returncode == 0, f"prod volume for root {name} exists")
    expect(Path(ROOTS["notes"]).is_dir(), "the notes folder exists")

    # 2. Backup tars and the reference digest per root, from read-only mounts.
    roots = {}
    live = {}
    for name, src in ROOTS.items():
        tar = data / "backup" / f"{name}.tar"
        source = src
        if name == "notes":
            # A live folder: copy it first, and treat the copy as the snapshot. Drift is counted, not failed.
            snap = data / "notes-snapshot"
            if not snap.exists():
                subprocess.run(["cp", "-a", src, str(snap)], check=True)
            source = str(snap)
        first = root_facts(host, helper, source)
        if not tar.exists():
            docker(host, "run", "--rm", "--network", "none", "-v", f"{source}:/r:ro", "-v", f"{data / 'backup'}:/out",
                   "--entrypoint", "sh", helper, "-c",
                   f"tar -C /r --numeric-owner --xattrs -cf /out/{name}.part . && chown {os.getuid()}:{os.getgid()} /out/{name}.part")
            (data / "backup" / f"{name}.part").rename(tar)
            tar.chmod(0o600)
        second = root_facts(host, helper, source)
        expect(first == second, f"root {name}: the source did not change while it was copied")
        roots[name] = first
        if name in ("db", "vault", "modules"):
            expect(first["files"] > 0, f"root {name} is not empty")
        if name == "notes":
            live[name] = {"driftFiles": abs(root_facts(host, helper, src)["files"] - first["files"]),
                          "digestSame": root_facts(host, helper, src)["digest"] == first["digest"]}
        say(f"root {name}: {first['files']} files, {first['bytes']} bytes, digest {first['digest'][:12]}, backup {tar.stat().st_size} bytes")

    # 3. Reference database counts, from a throwaway database on a byte-identical copy of prod's data folder.
    vol, cname = "p8ref-db", "p8ref-pg"
    docker(host, "rm", "-f", cname, check=False)
    docker(host, "volume", "rm", "-f", vol, check=False)
    docker(host, "volume", "create", vol)
    try:
        docker(host, "run", "--rm", "--network", "none", "-v", f"{ROOTS['db']}:/s:ro", "-v", f"{vol}:/d",
               "--entrypoint", "sh", helper, "-c", "cp -a /s/. /d/")
        same = root_facts(host, helper, vol)
        expect(same["digest"] == roots["db"]["digest"], "the scratch database folder is byte-identical to prod's (digest)")
        docker(host, "run", "-d", "--name", cname, "--network", "none", "-v", f"{vol}:/var/lib/postgresql/data", helper)
        for _ in range(120):
            if docker(host, "exec", cname, "pg_isready", "-U", "postgres", check=False).returncode == 0:
                break
            time.sleep(1)
        dbf = db_facts(host, cname)
    finally:
        docker(host, "rm", "-f", cname, check=False)
        docker(host, "volume", "rm", "-f", vol, check=False)

    # 4. Prod's keys: its containers' environment, straight to private files. Never printed.
    for who, c in (("app", APP), ("db", DB)):
        r = docker(host, "inspect", "--format", "{{range .Config.Env}}{{println .}}{{end}}", c)
        write_private(data / "keys" / f"{who}.env", r.stdout)
    say("keys: environment of both prod containers saved privately (not shown)")

    # 5. Image exports, by ID.
    for who, c in (("app", app_c), ("db", db_c)):
        out = data / "images" / f"{who}.tar"
        if not out.exists():
            with open(out, "wb") as f:
                subprocess.run(["docker", "save", c["image"]], stdout=f, check=True)
            out.chmod(0o600)

    # 6. Still stopped, and unchanged?
    after = {n: state(host, n) for n in before}
    expect(after == before, "prod's three containers are still stopped and untouched (start and finish times unchanged)")

    ref = {"containers": {"app": app_c, "db": db_c}, "roots": roots, "db": dbf, "reconstructed": RECONSTRUCTED,
           "live": live, "capturedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
           "prodState": {k: v for k, v in before.items()}}
    write_private(data / "reference.json", json.dumps(ref, indent=1).encode())
    say("reference inventory: " + json.dumps(summary(ref)))
    say("notes drift since the snapshot: " + json.dumps(live))


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        print(f"capture: FAIL: {e}", file=sys.stderr)
        sys.exit(1)
