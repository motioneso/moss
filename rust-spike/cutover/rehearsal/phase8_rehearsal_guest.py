#!/usr/bin/env python3
"""Runs inside the part 8 rehearsal VM, on a fresh copy of part 7's capture. Never on a real computer.

Every command prints one JSON line of counts, digests, names of schema objects and pass/fail.
Values, file names and settings stay in /var/tmp/p8/private (mode 700). Commands:
  stack PORT         rebuild part 7's two containers as one Compose project, old port published
  start PORT         start the old database and app, wait until the app answers
  source-digest      digest every table's rows and every captured root's file contents
  export             run the real exporter with the recovery words on a private pipe
  moved-digest DEST  the same digests on the moved instance, compared with the source
  query DEST SQLFILE run one read-only statement on the moved database, value to a private file
"""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path("/var/tmp/p8")
KEYS = ROOT / "keys"
BIN = ROOT / "bin"
INSTALL = ROOT / "install"
WORK = ROOT / "work"
PRIVATE = ROOT / "private"
PROJECT = "p8"
ARCHIVE_OF = {"/data/vaults": "vault", "/data/external-notes": "notes", "/data/modules": "modules",
              "/data/cli-auth": "cli-auth", "/data/cli-tools": "cli-tools"}
INACTIVE = {"modules": "module packages are qualified again before they run",
            "cli-auth": "CLI sign-ins are bound to the old computer and need a fresh sign-in",
            "cli-tools": "copied executable caches are not trusted on the new computer"}
RECONSTRUCTED = {"/run/jarv1s": "runtime sockets, recreated at start",
                 "/app/.cache/huggingface": "model cache, downloaded again",
                 "/data/control": "host control channel of the old install, not part of the data",
                 "/run/moss-sports-browser": "renderer socket, recreated at start"}

# One statement for both sides: per table, the row count and a digest of the sorted row digests.
# Sorting the md5 text under "C" keeps the order independent of each server's collation.
DIGEST_SQL = r"""
SELECT coalesce(json_object_agg(t, v ORDER BY t), '{}')::text FROM (
  SELECT format('%I.%I', n.nspname, c.relname) AS t,
    (xpath('/row/v/text()', query_to_xml(format(
      'SELECT count(*)::text || '':'' || coalesce(md5(string_agg(h, '''' ORDER BY h COLLATE "C")), '''') AS v '
      'FROM (SELECT md5(x::text) AS h FROM %I.%I x) y', n.nspname, c.relname), false, true, '')))[1]::text AS v
  FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
  WHERE c.relkind = 'r' AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_%') s
"""
FILES_SH = "cd \"$1\" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1; find . -type f | wc -l"


def sh(*args, check=True, data=None, env=None):
    r = subprocess.run([str(a) for a in args], capture_output=True, input=data, env=env)
    if check and r.returncode:
        log = PRIVATE / "guest-err.log"
        with log.open("ab") as f:
            f.write(f"--- {args[0]} {args[1] if len(args) > 1 else ''}\n".encode() + r.stderr[-4000:] + b"\n")
        raise RuntimeError(f"{Path(str(args[0])).name} failed with exit {r.returncode}")
    return r


def out(obj):
    print(json.dumps(obj, sort_keys=True), flush=True)


def private(name, obj):
    PRIVATE.mkdir(mode=0o700, exist_ok=True)
    (PRIVATE / name).write_text(json.dumps(obj, sort_keys=True))


def env_file(name):
    values = {}
    for line in (KEYS / name).read_text().splitlines():
        if "=" in line and not line.startswith("#"):
            k, v = line.split("=", 1)
            values[k] = v
    return values


def inspect(name):
    return json.loads(sh("docker", "inspect", name).stdout)[0]


def stack(port):
    """Recreate part 7's containers with a Compose project label and the old port published.

    The app joins a plain bridge only so Docker can publish its port. New connections from that
    bridge to anywhere else are dropped in the guest, on top of the VM's own restricted network.
    """
    app, db = inspect("moss"), inspect("moss-postgres")
    volumes = [(m["Name"], m["Destination"], m["RW"]) for m in app["Mounts"] if m["Type"] == "volume"]
    if len(volumes) != len(app["Mounts"]):
        raise RuntimeError("the app container has a mount that is not a volume")
    hosts = {urlsplit(v).hostname for k, v in env_file("app.env").items() if k.endswith("_DATABASE_URL")}
    hosts.discard(None)
    sh("docker", "rm", "moss", "moss-postgres")
    if sh("docker", "network", "inspect", "p8pub", check=False).returncode:
        sh("docker", "network", "create", "p8pub")
    bridge = "br-" + inspect_network("p8pub")[:12]
    rule = ["DOCKER-USER", "-i", bridge, "!", "-o", bridge, "-m", "conntrack", "!", "--ctstate", "ESTABLISHED,RELATED", "-j", "DROP"]
    if sh("sudo", "iptables", "-C", *rule, check=False).returncode:
        sh("sudo", "iptables", "-I", *rule)
    labels = ["--label", f"com.docker.compose.project={PROJECT}"]
    aliases = [a for h in sorted(hosts) for a in ("--network-alias", h)]
    sh("docker", "create", "--name", "moss-postgres", *labels, "--label", "com.docker.compose.service=postgres",
       "--network", "p8net", *aliases, "--restart", "unless-stopped", "--env-file", KEYS / "db.env",
       "-v", "p8-db:/var/lib/postgresql/data", db["Image"])
    # The rehearsal browser reaches the old app on loopback at the same port number, so it is trusted too.
    origins = env_file("app.env").get("JARVIS_AUTH_TRUSTED_ORIGINS", "")
    extra = f"http://127.0.0.1:{port}"
    origins = origins + ("," if origins else "") + extra if extra not in origins.split(",") else origins
    args = ["docker", "create", "--name", "moss", *labels, "--label", "com.docker.compose.service=app",
            "--network", "p8pub", "-p", f"0.0.0.0:{port}:3000", "--restart", "unless-stopped",
            "--env-file", KEYS / "app.env", "-e", f"JARVIS_AUTH_TRUSTED_ORIGINS={origins}"]
    for name, target, rw in volumes:
        args += ["-v", f"{name}:{target}" + ("" if rw else ":ro")]
    sh(*args, app["Image"])
    sh("docker", "network", "connect", "p8net", "moss")
    new_app, new_db = inspect("moss"), inspect("moss-postgres")
    same = {"appImage": new_app["Image"] == app["Image"], "dbImage": new_db["Image"] == db["Image"],
            "appMounts": sorted((m["Name"], m["Destination"]) for m in new_app["Mounts"]) == sorted((n, t) for n, t, _ in volumes),
            "dbMounts": [m["Destination"] for m in new_db["Mounts"]] == ["/var/lib/postgresql/data"]}
    out({"stack": all(same.values()), "same": same, "dbAliases": len(hosts), "mounts": len(volumes), "dropRule": True})


def inspect_network(name):
    return sh("docker", "network", "inspect", "-f", "{{.Id}}", name).stdout.decode().strip()


def psql_old(db, sql):
    full = "SET TimeZone = 'UTC'; SET extra_float_digits = 3; BEGIN READ ONLY;\n" + sql + ";\nROLLBACK;\n"
    r = sh("docker", "exec", "-i", "moss-postgres", "psql", "-qXAt", "-U", "postgres", "-d", db, "-v", "ON_ERROR_STOP=1",
           "-f", "/dev/stdin", data=full.encode())
    return r.stdout.decode().strip().splitlines()[-1]


def wait_db():
    for _ in range(180):
        if sh("docker", "exec", "moss-postgres", "pg_isready", "-U", "postgres", check=False).returncode == 0:
            return
        time.sleep(1)
    raise RuntimeError("the old database did not become ready")


def start(port):
    t0 = time.time()
    sh("docker", "start", "moss-postgres")
    wait_db()
    sh("docker", "start", "moss")
    code = "000"
    for _ in range(300):
        code = sh("curl", "-s", "-o", "/dev/null", "-w", "%{http_code}", f"http://127.0.0.1:{port}/", check=False).stdout.decode()
        if code.startswith(("2", "3")):
            break
        time.sleep(1)
    running = inspect("moss")["State"]["Running"]
    out({"started": running and code.startswith(("2", "3")), "httpClass": code[:1] + "xx", "seconds": round(time.time() - t0, 1)})


def databases():
    names = psql_old("postgres", "SELECT string_agg(datname, ' ' ORDER BY datname) FROM pg_database WHERE NOT datistemplate AND datname <> 'postgres'")
    return names.split()


def root_volumes():
    return {ARCHIVE_OF[m["Destination"]]: m["Name"] for m in inspect("moss")["Mounts"] if m["Destination"] in ARCHIVE_OF}


def files_digest_volume(volume):
    helper = inspect("moss-postgres")["Image"]
    r = sh("docker", "run", "--rm", "--network", "none", "-v", f"{volume}:/r:ro", "--entrypoint", "sh", helper, "-c", FILES_SH, "sh", "/r")
    digest, count = r.stdout.decode().split()
    return {"digest": digest, "files": int(count)}


def files_digest_folder(folder):
    if not Path(folder).is_dir():
        return {"digest": "", "files": 0}
    digest, count = sh("sh", "-c", FILES_SH, "sh", folder).stdout.decode().split()
    return {"digest": digest, "files": int(count)}


def source_digest():
    """Taken at the fence: the exporter has stopped the app and dumped the database read-only."""
    t0 = time.time()
    was_running = inspect("moss-postgres")["State"]["Running"]
    if not was_running:
        sh("docker", "start", "moss-postgres")
        wait_db()
    dbs = {d: json.loads(psql_old(d, DIGEST_SQL)) for d in databases()}
    if not was_running:
        sh("docker", "stop", "moss-postgres")
    roots = {name: files_digest_volume(vol) for name, vol in root_volumes().items()}
    private("source-digest.json", {"databases": dbs, "roots": roots})
    out({"databases": sorted(dbs), "tables": sum(len(v) for v in dbs.values()),
         "rows": sum(int(x.split(":")[0]) for v in dbs.values() for x in v.values()),
         "roots": {k: v["files"] for k, v in roots.items()}, "seconds": round(time.time() - t0, 1)})


def export():
    WORK.mkdir(mode=0o700, exist_ok=True)
    app = inspect("moss")
    mounts = []
    for m in app["Mounts"]:
        target = m["Destination"]
        if target in ARCHIVE_OF:
            name = ARCHIVE_OF[target]
            if name in INACTIVE:
                mounts.append({"container": "moss", "target": target, "archive": name, "disposition": "preserved-inactive", "reason": INACTIVE[name]})
            else:
                mounts.append({"container": "moss", "target": target, "archive": name, "disposition": "transferred"})
        elif target in RECONSTRUCTED:
            mounts.append({"container": "moss", "target": target, "disposition": "reconstructed", "reason": RECONSTRUCTED[target]})
        else:
            raise RuntimeError("the app has a mount with no planned disposition")
    plan = {"project": PROJECT, "database": "jarv1s", "postgres": "moss-postgres", "writers": ["moss"],
            "externalSupervisorsDisabled": True,
            "credentialsNotCarried": [{"kind": "cli-sessions", "reason": "CLI sign-ins are bound to the old computer; sign in again"}],
            "mounts": mounts}
    config = WORK / "plan.json"
    config.write_text(json.dumps(plan))
    archive = WORK / "move.mossbak"
    archive.unlink(missing_ok=True)
    read_fd, write_fd = os.pipe()
    t0 = time.time()
    p = subprocess.Popen([BIN / "moss-docker-export", "--config", config, "--output", archive, "--recovery-fd", str(write_fd)],
                         pass_fds=(write_fd,), stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    os.close(write_fd)
    words = b""
    while chunk := os.read(read_fd, 4096):
        words += chunk
    os.close(read_fd)
    stdout, stderr = p.communicate()
    seconds = round(time.time() - t0, 1)
    if p.returncode:
        private("export-failure.json", {"stdout": stdout.decode(errors="replace")[-4000:], "stderr": stderr.decode(errors="replace")[-4000:]})
        try:
            reason = json.loads(stdout).get("error", "unknown")
        except ValueError:
            reason = "unreadable report"
        # Exporter errors are fixed sentences; still cut anything that looks like a path or address.
        out({"exported": False, "reason": re.sub(r"[/@:]\S+", "<cut>", reason)[:200], "seconds": seconds})
        sys.exit(1)
    (WORK / "words").write_bytes(words)
    (WORK / "words").chmod(0o600)
    states = {c: inspect(c)["State"]["Running"] for c in ("moss", "moss-postgres")}
    policies = {c: inspect(c)["HostConfig"]["RestartPolicy"]["Name"] for c in ("moss", "moss-postgres")}
    out({"exported": True, "seconds": seconds, "archiveBytes": archive.stat().st_size, "words": len(words.split()),
         "running": states, "restart": policies, "receipt": archive.with_suffix(".fence.json").exists()})


def query(dest, sqlfile, store):
    r = sh(BIN / "docker-import-fixture", "query", dest, INSTALL / "postgres", data=Path(sqlfile).read_bytes(),
           env={**os.environ, "XDG_RUNTIME_DIR": f"/run/user/{os.getuid()}",
                "DBUS_SESSION_BUS_ADDRESS": f"unix:path=/run/user/{os.getuid()}/bus"})
    value = r.stdout.decode().strip().splitlines()[-1]
    if store:
        (PRIVATE / store).write_text(value)
    return value


def moved_digest(dest):
    t0 = time.time()
    dest = Path(dest)
    src = json.loads((PRIVATE / "source-digest.json").read_text())
    sqlfile = PRIVATE / "digest.sql"
    sqlfile.write_text(DIGEST_SQL)
    moved = json.loads(query(dest, sqlfile, None))
    old = src["databases"]["jarv1s"]
    common = sorted(set(old) & set(moved))
    differ = [t for t in common if old[t] != moved[t]]
    count_differ = [t for t in differ if old[t].split(":")[0] != moved[t].split(":")[0]]
    places = {"vault": dest / "vault/private", "notes": dest / "vault/notes", "modules": dest / "preserved/modules",
              "cli-auth": dest / "preserved/cli-auth", "cli-tools": dest / "preserved/cli-tools"}
    files = {name: files_digest_folder(places[name]) for name in src["roots"]}
    roots = {name: files[name]["digest"] == src["roots"][name]["digest"] for name in src["roots"]}
    private("moved-digest.json", {"tables": moved, "roots": files})
    # Schema object names only: which tables differ, never their values.
    out({"tables": len(old), "matched": len(common) - len(differ), "differ": differ, "countDiffer": count_differ,
         "onlySource": sorted(set(old) - set(moved)), "onlyMoved": len(set(moved) - set(old)),
         "otherSourceDatabases": sorted(d for d in src["databases"] if d != "jarv1s"),
         "roots": roots, "rootFiles": {k: [src["roots"][k]["files"], files[k]["files"]] for k in src["roots"]},
         "seconds": round(time.time() - t0, 1)})


def main():
    PRIVATE.mkdir(mode=0o700, exist_ok=True)
    cmd, *rest = sys.argv[1:]
    if cmd == "stack":
        stack(int(rest[0]))
    elif cmd == "start":
        start(int(rest[0]))
    elif cmd == "source-digest":
        source_digest()
    elif cmd == "export":
        export()
    elif cmd == "moved-digest":
        moved_digest(rest[0])
    elif cmd == "query":
        query(rest[0], rest[1], rest[2])
        out({"query": True})
    else:
        raise SystemExit("unknown command")


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # noqa: BLE001
        out({"error": str(e)[:200]})
        sys.exit(1)
