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
  plant PORT         sign up and sign in a declared test account on the old app, keep its cookie
  accounts DEST      classify every moved account: password usable by Rust, held, or stranded
  sessions PORT      the old app's cookie and the test password against the moved server
  prepare            unpack the staged install, a throwaway key store and lingering user services
  screen-start PORT  run the import screen (import-dev) on loopback, the archive as the picked file
  screen-stop        stop the import screen
  rust-start PORT    start the moved instance the way the app opens it, wait for https on PORT
DEST "auto" means the one imported instance under the screen's data folder.
"""
import hashlib
import json
import os
import re
import secrets
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import urlsplit


class GuestError(RuntimeError):
    """A refusal written by this script: a fixed sentence with counts or codes, never a value."""

ROOT = Path("/var/tmp/p8")
KEYS = ROOT / "keys"
BIN = ROOT / "bin"
INSTALL = ROOT / "install"
WORK = ROOT / "work"
PRIVATE = ROOT / "private"
APPDATA = ROOT / "appdata"
UID = os.getuid()
USER_ENV = {**os.environ, "XDG_RUNTIME_DIR": f"/run/user/{UID}", "DBUS_SESSION_BUS_ADDRESS": f"unix:path=/run/user/{UID}/bus"}
PROJECT = "p8"
ARCHIVE_OF = {"/data/vaults": "vault", "/data/external-notes": "notes", "/data/modules": "modules",
              "/data/cli-auth": "cli-auth", "/data/cli-tools": "cli-tools"}
INACTIVE = {"modules": "module packages are qualified again before they run"}

# The exporter refuses links (backup/src/docker.rs:626-628) and both CLI roots hold them, so the plan
# rebuilds them instead of copying: every CLI signs in again and reinstalls on the new computer.
NOT_CARRIED = {"cli-auth": "CLI sign-ins hold links the exporter refuses; sign in again after the move",
               "cli-tools": "CLI installs hold links the exporter refuses; reinstalled after the move"}
RECONSTRUCTED = {"/run/jarv1s": "runtime sockets, recreated at start",
                 "/app/.cache/huggingface": "model cache, downloaded again",
                 "/data/control": "host control channel of the old install, not part of the data",
                 "/run/moss-sports-browser": "renderer socket, recreated at start"}

# Per table, the row count and a digest of the sorted row digests. A row digest covers only the
# source's columns, so a column a Rust migration adds does not count as a change, while a source
# column that is missing or changed does. Sorting under "C" keeps the order collation-independent.
COLUMNS_SQL = r"""
SELECT coalesce(json_object_agg(format('%I.%I', n.nspname, c.relname),
  (SELECT json_agg(a.attname ORDER BY a.attnum) FROM pg_attribute a
   WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped)), '{}')::text
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind = 'r' AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_%'
"""
# One plain SELECT per table, built here: the bundled Postgres has no XML support, so a
# query_to_xml loop fails there with 0A000.
TABLE_DIGEST = ("SELECT {key} AS t, (SELECT count(*)::text || ':' || coalesce(md5(string_agg(h, '' ORDER BY h COLLATE \"C\")), '') "
                "FROM (SELECT md5((SELECT coalesce(jsonb_object_agg(e.key, e.value), '{{}}') FROM jsonb_each(to_jsonb(x)) e "
                "WHERE e.key = ANY({cols}::text[]))::text) AS h FROM {table} x) y) AS v")
EXISTING_SQL = r"""
SELECT coalesce(json_agg(format('%I.%I', n.nspname, c.relname)), '[]')::text
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_%'
"""


def sql_text(value):
    return "'" + value.replace("'", "''") + "'"


def digest_sql(columns, existing=None):
    """Per table, the row count and a digest of the sorted row digests. `columns` maps quoted
    `schema.table` names to the source's column names; tables missing from `existing` are skipped."""
    parts = [TABLE_DIGEST.format(key=sql_text(t), table=t, cols="ARRAY[" + ",".join(sql_text(c) for c in cols) + "]")
             for t, cols in sorted(columns.items()) if existing is None or t in existing]
    if not parts:
        return "SELECT '{}'::text"
    return "SELECT json_object_agg(t, v ORDER BY t)::text FROM (\n" + "\nUNION ALL\n".join(parts) + "\n) s"



def path_rewrite_sql(columns):
    """For each table the import rewrites paths in (shell/connect/path-columns.json): one digest of
    the rows it must leave alone, and one of the rewritten rows without the rewritten column."""
    rules = json.loads((Path(__file__).resolve().parent / "path-columns.json").read_text())
    parts = []
    for r in rules:
        table = f"{r['schema']}.{r['table']}"
        where = r.get("onlyWhere")
        if not where or table not in columns:
            return None
        keep = [c for c in columns[table] if c != r["column"]]
        values = [x["onlyWhere"]["value"] for x in rules if f"{x['schema']}.{x['table']}" == table]
        test = f"{where['column']}::text IN ({','.join(sql_text(v) for v in values)})"
        for label, cond, cols in (("others", f"NOT ({test})", columns[table]), ("rewritten", test, keep)):
            parts.append(f"SELECT {sql_text(table + ' ' + label)} AS t, (SELECT count(*)::text || ':' || coalesce(md5(string_agg(h, '' "
                         f"ORDER BY h COLLATE \"C\")), '') FROM (SELECT md5((SELECT coalesce(jsonb_object_agg(e.key, e.value), '{{}}') "
                         f"FROM jsonb_each(to_jsonb(x)) e WHERE e.key = ANY(ARRAY[{','.join(sql_text(c) for c in cols)}]::text[]))::text) AS h "
                         f"FROM {table} x WHERE {cond}) y) AS v")
    return "SELECT json_object_agg(t, v)::text FROM (\n" + "\nUNION ALL\n".join(dict.fromkeys(parts)) + "\n) s"

FILES_SH = "cd \"$1\" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1; find . -type f | wc -l"


def sh(*args, check=True, data=None, env=None):
    r = subprocess.run([str(a) for a in args], capture_output=True, input=data, env=env)
    if check and r.returncode:
        log = PRIVATE / "guest-err.log"
        with log.open("ab") as f:
            f.write(f"--- {args[0]} {args[1] if len(args) > 1 else ''}\n".encode() + r.stderr[-4000:] + b"\n")
        raise GuestError(f"{Path(str(args[0])).name} failed with exit {r.returncode}")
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
        raise GuestError("the app container has a mount that is not a volume")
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
    # The old app is published here on the rehearsal port, so its trusted origins move to that port
    # number too: the move keeps "same port", and the moved server checks origins against it.
    origins = env_file("app.env").get("JARVIS_AUTH_TRUSTED_ORIGINS", "")
    bound = [b.get("HostPort") for b in ((app["HostConfig"].get("PortBindings") or {}).get("3000/tcp") or [])]
    explicit = [urlsplit(o.strip()).port for o in origins.split(",") if o.strip()]
    explicit = [x for x in explicit if x]
    old_port = int(bound[0]) if bound and bound[0] else (max(set(explicit), key=explicit.count) if explicit else None)
    remapped = 0
    if old_port and old_port != port:
        moved = []
        for o in (o.strip() for o in origins.split(",")):
            parts = urlsplit(o)
            if o and parts.port == old_port:
                o = o.replace(f":{old_port}", f":{port}", 1)
                remapped += 1
            moved.append(o)
        origins = ",".join(x for x in moved if x)
    # The rehearsal browser reaches the old app on loopback at the same port number, so it is trusted too.
    extra = f"http://127.0.0.1:{port}"
    origins = origins + ("," if origins else "") + extra if extra not in origins.split(",") else origins
    # Replace the line rather than adding -e, which would give the container the name twice.
    lines = [l for l in (KEYS / "app.env").read_text().splitlines() if not l.startswith("JARVIS_AUTH_TRUSTED_ORIGINS=")]
    rehearsal_env = KEYS / "app-rehearsal.env"
    rehearsal_env.write_text("\n".join(lines + [f"JARVIS_AUTH_TRUSTED_ORIGINS={origins}"]) + "\n")
    rehearsal_env.chmod(0o600)
    args = ["docker", "create", "--name", "moss", *labels, "--label", "com.docker.compose.service=app",
            "--network", "p8pub", "-p", f"0.0.0.0:{port}:3000", "--restart", "unless-stopped",
            "--env-file", rehearsal_env]
    for name, target, rw in volumes:
        args += ["-v", f"{name}:{target}" + ("" if rw else ":ro")]
    sh(*args, app["Image"])
    sh("docker", "network", "connect", "p8net", "moss")
    new_app, new_db = inspect("moss"), inspect("moss-postgres")
    same = {"appImage": new_app["Image"] == app["Image"], "dbImage": new_db["Image"] == db["Image"],
            "appMounts": sorted((m["Name"], m["Destination"]) for m in new_app["Mounts"]) == sorted((n, t) for n, t, _ in volumes),
            "dbMounts": [m["Destination"] for m in new_db["Mounts"]] == ["/var/lib/postgresql/data"],
            "envNamesOnce": all(len(names) == len(set(names)) for names in
                                ([e.split("=", 1)[0] for e in c["Config"]["Env"] or []] for c in (new_app, new_db)))}
    out({"stack": all(same.values()), "same": same, "dbAliases": len(hosts), "mounts": len(volumes), "dropRule": True,
         "originsOnRehearsalPort": remapped})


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
    raise GuestError("the old database did not become ready")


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


SPECIALS_SH = r"""
cd "$1"
links=0; nm=0; inside=0; outside=0; dangling=0
find . -type l -print0 | xargs -0 -r -n1 sh -c '
  t=$(readlink -f "$0" 2>/dev/null)
  if [ -z "$t" ] || [ ! -e "$t" ]; then echo dangling
  elif [ "${t#/r/}" != "$t" ]; then echo inside
  else echo outside; fi' | sort | uniq -c | awk '{printf "%s=%s ", $2, $1}'
echo
printf "links=%s nm=%s other=%s files=%s\n" "$(find . -type l | wc -l)" "$(find . -type l -path '*/node_modules/*' | wc -l)" \
  "$(find . ! -type f ! -type d ! -type l | wc -l)" "$(find . -type f | wc -l)"
"""


def specials():
    """Counts the entries the exporter refuses (links and special files) in each captured root."""
    helper = inspect("moss-postgres")["Image"]
    counts = {}
    for name, vol in root_volumes().items():
        r = sh("docker", "run", "--rm", "--network", "none", "-v", f"{vol}:/r:ro", "--entrypoint", "sh", helper,
               "-c", SPECIALS_SH, "sh", "/r")
        pairs = dict(kv.split("=") for kv in r.stdout.decode().split())
        counts[name] = {k: int(v) for k, v in pairs.items()}
    out(counts)


# The import accepts only ASCII names that are also valid on Windows (backup/src/import/archive.rs:82,100).
# Stand-in for JS-535: the owner renames refused names on the old computer before the export, as the
# import screen asks (shell/connect/assets/import.js:142). Same rule as the backend.
RESERVED = re.compile(r"^(CON|PRN|AUX|NUL|(COM|LPT)[1-9])$")


def portable(part):
    stem = part.split(".")[0].upper()
    return (part.isascii() and not part.endswith((".", " ")) and not RESERVED.match(stem)
            and not any(ord(c) < 32 or ord(c) == 127 or c in '<>"|?*' for c in part))


def ascii_part(part):
    import unicodedata
    text = "".join(c for c in unicodedata.normalize("NFKD", part) if not unicodedata.combining(c))
    text = "".join(c if c.isascii() and ord(c) >= 32 and c not in '<>"|?*' else "_" for c in text).rstrip(". ") or "_"
    return "_" + text if RESERVED.match(text.split(".")[0].upper()) else text


def volume_files(vol):
    helper = inspect("moss-postgres")["Image"]
    r = sh("docker", "run", "--rm", "--network", "none", "-v", f"{vol}:/r:ro", "--entrypoint", "sh", helper,
           "-c", "cd /r && find . -mindepth 1 -type f -print0", "sh")
    return [x[2:] for x in r.stdout.decode("utf-8", "surrogateescape").split("\0") if x]


def rename_plan():
    """Old -> new relative path per carried root, for every file with a refused name component."""
    plans = {}
    for name, vol in root_volumes().items():
        if name in NOT_CARRIED:
            continue
        files = volume_files(vol)
        taken = {f.lower() for f in files}
        moves = {}
        for f in files:
            parts = f.split("/")
            if all(portable(x) for x in parts):
                continue
            new = "/".join(x if portable(x) else ascii_part(x) for x in parts)
            stem, dot, ext = new.rpartition(".") if "." in parts[-1] else (new, "", "")
            n = 2
            while new.lower() in taken:
                new = f"{stem}-{n}{dot}{ext}" if dot else f"{new}-{n}"
                n += 1
            taken.add(new.lower())
            moves[f] = new
        if moves:
            plans[name] = moves
    return plans


def name_refs():
    """Counts rows in the old database whose text mentions a refused file by relative path or title."""
    plans = rename_plan()
    olds = [old for moves in plans.values() for old in moves]
    like = lambda v: "'%" + v.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_").replace("'", "''") + "%'"
    paths = ",".join(like(o) for o in olds)
    titles = ",".join(like(o.rsplit("/", 1)[-1].rsplit(".", 1)[0]) for o in olds)
    result = {"files": len(olds), "databases": {}}
    for db in databases():
        columns = json.loads(psql_old(db, r"""
SELECT coalesce(json_object_agg(t, c), '{}')::text FROM (
  SELECT format('%I.%I', table_schema, table_name) t, json_agg(format('%I', column_name)) c
  FROM information_schema.columns c JOIN pg_class k ON k.relname = c.table_name
  JOIN pg_namespace n ON n.oid = k.relnamespace AND n.nspname = c.table_schema AND k.relkind = 'r'
  WHERE data_type IN ('text', 'character varying', 'jsonb', 'json')
    AND table_schema NOT IN ('pg_catalog', 'information_schema') GROUP BY 1) x"""))
        hits = {"pathRows": 0, "titleRows": 0, "tables": 0}
        for table, cols in columns.items():
            text = " || ' ' || ".join(f"coalesce({c}::text, '')" for c in cols)
            counts = psql_old(db, f"SELECT count(*) FILTER (WHERE ({text}) LIKE ANY (ARRAY[{paths}])) || ' ' || "
                                  f"count(*) FILTER (WHERE ({text}) LIKE ANY (ARRAY[{titles}])) FROM {table}")
            p, t = map(int, counts.split())
            hits["pathRows"] += p
            hits["titleRows"] += t
            hits["tables"] += bool(p or t)
        result["databases"][db] = hits
    out(result)


def rename_names():
    """Renames refused names inside the copy's folders. The map stays private; output is counts."""
    t0 = time.time()
    plans = rename_plan()
    helper = inspect("moss-postgres")["Image"]
    vols = root_volumes()
    for name, moves in plans.items():
        pairs = "".join(f"{old}\0{new}\0" for old, new in moves.items()).encode("utf-8", "surrogateescape")
        sh("docker", "run", "--rm", "-i", "--network", "none", "-v", f"{vols[name]}:/r", "--entrypoint", "sh", helper,
           "-c", 'cd /r && xargs -0 -r -n2 sh -c \'mkdir -p "$(dirname "$2")" && mv -n -- "$1" "$2" && [ -e "$2" ] && [ ! -e "$1" ]\' sh',
           data=pairs)
    private("renames.json", plans)
    left = rename_plan()
    out({"renamed": {k: len(v) for k, v in plans.items()}, "refusedAfter": sum(len(v) for v in left.values()),
         "seconds": round(time.time() - t0, 1)})


BIG_JSON = 16 * 1024 * 1024


def aside_big_json():
    """Moves carried .json files over the import's 16 MiB audit limit into a private holding volume."""
    t0 = time.time()
    helper = inspect("moss-postgres")["Image"]
    moved, sizes, left = {}, [], 0
    for name, vol in root_volumes().items():
        if name in NOT_CARRIED:
            continue
        find = f"cd /r && find . -type f -name '*.json' -size +{BIG_JSON}c"
        r = sh("docker", "run", "--rm", "--network", "none", "-v", f"{vol}:/r", "-v", "p8-aside:/a", "--entrypoint", "sh",
               helper, "-c", find + " -exec sh -c 'wc -c < \"$1\"' sh {} \\; && " + find + " -print0 | xargs -0 -r -n1 sh -c "
               f"'mkdir -p \"/a/{name}/$(dirname \"$1\")\" && mv -n -- \"$1\" \"/a/{name}/$1\" && [ ! -e \"$1\" ]' sh")
        found = [int(x) for x in r.stdout.decode().split()]
        moved[name] = len(found)
        sizes += [x >> 20 for x in found]
        r = sh("docker", "run", "--rm", "--network", "none", "-v", f"{vol}:/r:ro", "--entrypoint", "sh", helper,
               "-c", find + " -exec echo x \\;", "sh")
        left += r.stdout.count(b"x")
    out({"setAside": moved, "mib": sorted(sizes), "leftAfter": left, "seconds": round(time.time() - t0, 1)})


def old_digest(columns=None):
    """Every old table and root, independent of the exporter. Leaves the database as it found it."""
    was_running = inspect("moss-postgres")["State"]["Running"]
    if not was_running:
        sh("docker", "start", "moss-postgres")
        wait_db()
    columns = columns or {d: json.loads(psql_old(d, COLUMNS_SQL)) for d in databases()}
    dbs = {d: json.loads(psql_old(d, digest_sql(columns[d]))) for d in databases()}
    if not was_running:
        sh("docker", "stop", "moss-postgres")
    roots = {name: files_digest_volume(vol) for name, vol in root_volumes().items()}
    return dbs, columns, roots


def old_path_rewrites(columns):
    was_running = inspect("moss-postgres")["State"]["Running"]
    if not was_running:
        sh("docker", "start", "moss-postgres")
        wait_db()
    value = json.loads(psql_old("jarv1s", path_rewrite_sql(columns["jarv1s"])))
    if not was_running:
        sh("docker", "stop", "moss-postgres")
    return value


def source_digest():
    """Taken at the fence: the exporter has stopped the app and dumped the database read-only."""
    t0 = time.time()
    dbs, columns, roots = old_digest()
    private("source-digest.json", {"databases": dbs, "columns": columns, "roots": roots, "pathRewrites": old_path_rewrites(columns)})
    out({"databases": sorted(dbs), "tables": sum(len(v) for v in dbs.values()),
         "rows": sum(int(x.split(":")[0]) for v in dbs.values() for x in v.values()),
         "roots": {k: v["files"] for k, v in roots.items()}, "seconds": round(time.time() - t0, 1)})


def export():
    WORK.mkdir(mode=0o700, exist_ok=True)
    app = inspect("moss")
    mounts = []
    for m in app["Mounts"]:
        target = m["Destination"]
        if target in ARCHIVE_OF and ARCHIVE_OF[target] in NOT_CARRIED:
            mounts.append({"container": "moss", "target": target, "disposition": "reconstructed", "reason": NOT_CARRIED[ARCHIVE_OF[target]]})
        elif target in ARCHIVE_OF:
            name = ARCHIVE_OF[target]
            if name in INACTIVE:
                mounts.append({"container": "moss", "target": target, "archive": name, "disposition": "preserved-inactive", "reason": INACTIVE[name]})
            else:
                mounts.append({"container": "moss", "target": target, "archive": name, "disposition": "transferred"})
        elif target in RECONSTRUCTED:
            mounts.append({"container": "moss", "target": target, "disposition": "reconstructed", "reason": RECONSTRUCTED[target]})
        else:
            raise GuestError("the app has a mount with no planned disposition")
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
        out({"exported": False, "reason": text_digest(reason), "seconds": seconds})
        sys.exit(1)
    (WORK / "words").write_bytes(words)
    (WORK / "words").chmod(0o600)
    states = {c: inspect(c)["State"]["Running"] for c in ("moss", "moss-postgres")}
    policies = {c: inspect(c)["HostConfig"]["RestartPolicy"]["Name"] for c in ("moss", "moss-postgres")}
    out({"exported": True, "seconds": seconds, "archiveBytes": archive.stat().st_size, "words": len(words.split()),
         "running": states, "restart": policies, "receipt": archive.with_suffix(".fence.json").exists()})


def fence_state():
    """What a refused export left on the source: container state, restart policies and leftover files."""
    states = {c: inspect(c)["State"]["Running"] for c in ("moss", "moss-postgres")}
    policies = {c: inspect(c)["HostConfig"]["RestartPolicy"]["Name"] for c in ("moss", "moss-postgres")}
    archive = WORK / "move.mossbak"
    receipt = archive.with_suffix(".fence.json")
    stage = json.loads(receipt.read_text()).get("stage") if receipt.exists() else None
    out({"running": states, "restart": policies, "archive": archive.exists(), "receipt": receipt.exists(),
         "stage": stage if stage in ("fencing", "fenced", "captured", "released", "failed", "rolled-back") else
         (None if stage is None else "other")})


def manual_release():
    """What an operator must do by hand after a refused export: the exporter leaves the source fenced and
    release-fence needs a retired Rust instance. Same steps as release-fence, without the data check."""
    receipt_path = WORK / "move.fence.json"
    receipt = json.loads(receipt_path.read_text())
    containers = receipt["containers"]
    db = inspect("moss-postgres")["Id"]
    sh("docker", "start", db)
    for c in containers:
        policy = c["restartBefore"]
        name, retries = policy.get("Name") or "no", policy.get("MaximumRetryCount") or 0
        sh("docker", "update", f"--restart={name}:{retries}" if name == "on-failure" and retries else f"--restart={name}", c["id"])
    networks = 0
    for c in containers:
        if c["id"] != db:
            continue
        attached = inspect(db)["NetworkSettings"]["Networks"]
        for net in c["networksBefore"]:
            if net in attached:
                continue
            aliases = [a for a in (c["networkAliases"].get(net) or []) if a != db[:12]]
            sh("docker", "network", "connect", *[x for a in aliases for x in ("--alias", a)], net, db)
            networks += 1
    for c in containers:
        if c["id"] != db:
            sh("docker", "start", c["id"])
    receipt_path.rename(receipt_path.with_name(f"move.fence.refused-{int(time.time())}.json"))
    states = {c: inspect(c)["State"]["Running"] for c in ("moss", "moss-postgres")}
    out({"released": True, "networks": networks, "running": states})


def admin_psql(dest):
    """Test VM only. Lets the database admin in over the moved server's local socket without a password,
    the way the parity guest does, and returns a psql runner for chat_row."""
    db = dest / "database/db"
    # Long instance paths make bundled PostgreSQL choose a shorter socket directory.
    pid_lines = (db / "postmaster.pid").read_text().splitlines()
    port, socket_dir = pid_lines[3:5]
    hba = db / "pg_hba.conf"
    line = "local   all   moss_admin   trust\n"
    text = hba.read_text()
    if not text.startswith(line):
        hba.write_text(line + text)
        sh(INSTALL / "postgres/bin/pg_ctl", "reload", "-D", db)
    env = {**os.environ, "PGHOST": socket_dir, "PGPORT": port, "PGUSER": "moss_admin"}

    def psql(sql, role=None, actor=None):
        pre = f"SET ROLE {role}; SELECT set_config('app.actor_user_id','{actor or ''}',false);" if role else ""
        r = subprocess.run([str(INSTALL / "postgres/bin/psql"), "-d", "moss", "-Atq", "-c", pre + sql],
                           capture_output=True, text=True, env=env)
        if r.returncode:
            raise GuestError("psql failed")
        lines = r.stdout.splitlines()
        return [x for x in (lines[1:] if role else lines) if x]
    return psql


def moved_client(dest):
    sys.path.insert(0, str(Path(__file__).parent))
    import parity_core
    origin = json.loads((dest / "running.json").read_text())["origin"]
    client = parity_core.Client(origin, dest / "tls/certificate.pem")
    acct = json.loads((PRIVATE / "plant.json").read_text())
    status, _ = client.call("POST", "/api/auth/sign-in/email", {"email": TEST_ACCOUNT, "password": acct["password"]})
    if status != 200:
        raise GuestError(f"test account sign-in returned HTTP {status}")
    return client


def chat(dest, model_url):
    """Chat with a tool as the declared test account, through the stand-in agent and the model fixture."""
    import secrets as pysecrets

    # -I leaves the tools folder off the import path.
    sys.path.insert(0, str(Path(__file__).parent))
    import chat_row
    t0 = time.time()
    client = moved_client(dest)
    status, me = client.call("GET", "/api/me")
    if status != 200:
        raise GuestError(f"/api/me returned HTTP {status}")
    ok, reason = chat_row.run(client, admin_psql(dest), me["user"]["id"], dest / "runner",
                              Path(__file__).with_name("standin_agent.py"), model_url, pysecrets.token_hex(4))
    # The fixed sentence ends at the first colon; what follows may echo a response.
    out({"ok": ok, "reason": reason.split(":", 1)[0][:200], "seconds": round(time.time() - t0, 1)})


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
    sqlfile.write_text(EXISTING_SQL)
    existing = set(json.loads(query(dest, sqlfile, None)))
    sqlfile.write_text(digest_sql(src["columns"]["jarv1s"], existing))
    moved = json.loads(query(dest, sqlfile, None))
    old = src["databases"]["jarv1s"]
    common = sorted(set(old) & set(moved))
    differ = [t for t in common if old[t] != moved[t]]
    count_differ = [t for t in differ if old[t].split(":")[0] != moved[t].split(":")[0]]
    # A table the import rewrites paths in counts as matched when every other row and every other
    # column of the rewritten rows still match.
    if "pathRewrites" not in src:
        src["pathRewrites"] = old_path_rewrites(src["columns"])
        private("source-digest.json", src)
    sqlfile.write_text(path_rewrite_sql(src["columns"]["jarv1s"]))
    moved_paths = json.loads(query(dest, sqlfile, None))
    path_ok = {k: moved_paths.get(k) == v for k, v in src["pathRewrites"].items()}
    rewritten = sorted({k.split(" ")[0] for k in path_ok} & set(differ))
    if all(path_ok.values()):
        differ = [t for t in differ if t not in rewritten]
    places = {"vault": dest / "vault/private", "notes": dest / "vault/notes", "modules": dest / "preserved/modules",
              "cli-auth": dest / "preserved/cli-auth", "cli-tools": dest / "preserved/cli-tools"}
    carried = [name for name in src["roots"] if name not in NOT_CARRIED]
    files = {name: files_digest_folder(places[name]) for name in carried}
    roots = {name: files[name]["digest"] == src["roots"][name]["digest"] for name in carried}
    private("moved-digest.json", {"tables": moved, "roots": files})
    # Schema object names only: which tables differ, never their values.
    out({"tables": len(old), "matched": len(common) - len(differ), "differ": differ, "countDiffer": count_differ,
         "pathRewrites": {"tables": rewritten, "onlyDeclaredChanged": all(path_ok.values()), "parts": path_ok},
         "differCounts": {t: [int(old[t].split(":")[0]), int(moved[t].split(":")[0])] for t in differ},
         "onlySource": sorted(set(old) - set(moved)), "onlyMoved": len(set(moved) - set(old)),
         "otherSourceDatabases": sum(1 for d in src["databases"] if d != "jarv1s"),
         "roots": roots, "rootFiles": {k: [src["roots"][k]["files"], files[k]["files"]] for k in carried},
         "notCarriedByPlan": {k: src["roots"][k]["files"] for k in src["roots"] if k in NOT_CARRIED},
         "seconds": round(time.time() - t0, 1)})


def tamper_one(dest):
    """Negative control on a throwaway layer: appends one byte to one moved notes file."""
    target = next(p for p in sorted((dest / "vault/notes").rglob("*")) if p.is_file())
    with open(target, "ab") as f:
        f.write(b"\n")
    out({"tampered": 1})


TEST_ACCOUNT = "p8-rehearsal@example.invalid"

# Every moved account, by how it can sign in on Rust. Rust signs in with email and password only
# (safety-core/src/auth.rs routes), checks better-auth scrypt hashes (portability/src/password.rs),
# and refuses pending and deactivated accounts the same way the old app did. An active account with
# no usable password has no way in and no reset, so it is stranded. {EXTRA} is empty except in the
# negative control, which adds one synthetic active account with no credential.
ACCOUNTS_SQL = r"""
WITH u AS (SELECT id, status FROM app.users {EXTRA}),
cred AS (SELECT DISTINCT user_id FROM app.auth_accounts
         WHERE provider_id = 'credential' AND password ~ '^[0-9a-f]{32}:[0-9a-f]{128}$')
SELECT json_build_object(
  'accounts', (SELECT count(*) FROM u),
  'password', (SELECT count(*) FROM u WHERE id IN (SELECT user_id FROM cred)),
  'held', (SELECT count(*) FROM u WHERE status IN ('pending', 'deactivated')),
  'stranded', (SELECT count(*) FROM u WHERE status NOT IN ('pending', 'deactivated') AND id NOT IN (SELECT user_id FROM cred)),
  'otherProviders', (SELECT coalesce(json_object_agg(provider_id, n), '{}') FROM
     (SELECT provider_id, count(*) n FROM app.auth_accounts WHERE provider_id <> 'credential' GROUP BY 1) p),
  'sessions', (SELECT count(*) FROM app.better_auth_sessions),
  'liveSessions', (SELECT count(*) FROM app.better_auth_sessions WHERE expires_at > now()))::text
"""


def curl(*args, jar=None, save=None, body=None, origin=None):
    """One request; only the status code comes back."""
    cmd = ["curl", "-sk", "-o", "/dev/null", "-w", "%{http_code}", "--max-time", "60"]
    if jar:
        cmd += ["-b", str(jar)]
    if save:
        cmd += ["-c", str(save)]
    if origin:
        cmd += ["-H", f"Origin: {origin}"]
    if body is not None:
        cmd += ["-H", "Content-Type: application/json", "--data-binary", "@-"]
    r = subprocess.run(cmd + list(args), capture_output=True, input=json.dumps(body).encode() if body is not None else None)
    return r.stdout.decode() or "000"


def plant(port):
    """The declared test account, made through the old app's own sign-up before the move."""
    base = f"http://127.0.0.1:{port}"
    saved = PRIVATE / "plant.json"
    password = json.loads(saved.read_text())["password"] if saved.exists() else secrets.token_urlsafe(18)
    saved.write_text(json.dumps({"email": TEST_ACCOUNT, "password": password}))
    jar = PRIVATE / "old-session.jar"
    jar.unlink(missing_ok=True)
    up = curl("-X", "POST", f"{base}/api/auth/sign-up/email", origin=base,
              body={"email": TEST_ACCOUNT, "password": password, "name": "Rehearsal test"})
    # New accounts wait for an admin. Approve only the test account, as test setup.
    approved = sh("docker", "exec", "-i", "moss-postgres", "psql", "-qXAt", "-U", "postgres", "-d", "jarv1s", "-v", "ON_ERROR_STOP=1",
                  "-c", f"WITH a AS (UPDATE app.users SET status = 'active' WHERE email = '{TEST_ACCOUNT}' RETURNING 1) SELECT count(*) FROM a"
                  ).stdout.decode().strip()
    inn = curl("-X", "POST", f"{base}/api/auth/sign-in/email", origin=base, save=jar,
               body={"email": TEST_ACCOUNT, "password": password})
    me = curl(f"{base}/api/me", jar=jar)
    out({"signUp": up, "approved": int(approved), "signIn": inn, "me": me})


def accounts(dest, control=False):
    extra = "UNION ALL SELECT gen_random_uuid(), 'active'" if control else ""
    sqlfile = PRIVATE / "accounts.sql"
    sqlfile.write_text(ACCOUNTS_SQL.replace("{EXTRA}", extra))
    value = json.loads(query(dest, sqlfile, None))
    value["pass"] = value["stranded"] == 0
    out(value)
    if not value["pass"]:
        sys.exit(1)


def sessions(port):
    """The old app's session cookie and the test password, sent to the moved server."""
    https, http = f"https://127.0.0.1:{port}", f"http://127.0.0.1:{port}"
    plant_ = json.loads((PRIVATE / "plant.json").read_text())
    old = curl(f"{https}/api/me", jar=PRIVATE / "old-session.jar")
    plain = curl(f"{http}/api/me", jar=PRIVATE / "old-session.jar")
    jar = PRIVATE / "rust-session.jar"
    jar.unlink(missing_ok=True)
    inn = curl("-X", "POST", f"{https}/api/auth/sign-in/email", origin=https, save=jar,
               body={"email": plant_["email"], "password": plant_["password"]})
    me = curl(f"{https}/api/me", jar=jar)
    wrong = curl("-X", "POST", f"{https}/api/auth/sign-in/email", origin=https,
                 body={"email": plant_["email"], "password": plant_["password"] + "x"})
    # The server reads the session cookie under one name, with or without the __Secure- prefix
    # (safety-core/src/auth.rs:69-75). The old cookie's name and its value under the other name
    # say whether a refusal is the name or the token. Names and status codes only.
    names, swapped = [], None
    for line in (PRIVATE / "old-session.jar").read_text().splitlines():
        fields = line.removeprefix("#HttpOnly_").split("\t")
        if len(fields) == 7 and fields[5].endswith("better-auth.session_token"):
            names.append(fields[5])
            other = fields[5].removeprefix("__Secure-") if fields[5].startswith("__Secure-") else "__Secure-" + fields[5]
            swapped = curl("-H", f"Cookie: {other}={fields[6]}", f"{https}/api/me")
    mine = [l.removeprefix("#HttpOnly_").split("\t")[5] for l in jar.read_text().splitlines()
            if len(l.removeprefix("#HttpOnly_").split("\t")) == 7 and "session_token" in l]
    out({"oldCookieHttps": old, "oldCookiePlainHttp": plain, "signIn": inn, "me": me, "wrongPassword": wrong,
         "oldCookieName": names, "oldTokenUnderOtherName": swapped, "newCookieName": mine})


def rollback(action):
    """One rollback command of the real exporter. Prints the refusal code and, for a write refusal,
    the changed table names; never the rest of the message."""
    dest = dest_of("auto")
    if action in ("retire", "freeze", "verify"):
        verb = {"retire": "retire-instance", "freeze": "freeze-instance", "verify": "verify-branch"}[action]
        args = [verb, "--instance", dest, "--install", INSTALL]
    else:
        args = ["release-fence", WORK / "move.fence.json", "--instance", dest]
    t0 = time.time()
    r = sh(BIN / "moss-docker-export", *args, check=False, env=USER_ENV)
    lines = r.stdout.decode(errors="replace").strip().splitlines()
    try:
        rep = json.loads(lines[-1])
    except (IndexError, ValueError):
        rep = {"ok": False, "error": "unreadable report"}
    error = rep.get("error") or ""
    code = error.split(":", 1)[0] if re.fullmatch(r"[a-z_]+", error.split(":", 1)[0]) else ("other" if error else None)
    found = re.search(r"\(([a-z0-9_., ]+)\); run freeze-instance", error)
    # freeze reports the backup as an object, verify-branch as its id (backup/src/branch.rs:471, 505).
    backup = rep.get("backup") or {}
    backup = backup if isinstance(backup, dict) else {"id": backup}
    out({"ok": bool(rep.get("ok")), "exit": r.returncode, "code": code,
         "changedTables": found.group(1).split(", ") if found else [],
         "tablesChecked": rep.get("tablesChecked"), "containers": rep.get("containers"),
         "dataMatches": rep.get("dataMatches"),
         # Branch summaries carry module names and counts only (backup/src/branch.rs summary()).
         "list": rep.get("list"), "backupBytes": backup.get("size"), "backupId": backup.get("id"),
         "seconds": round(time.time() - t0, 1)})


def rollback_state(port):
    """Both sides at a glance: which runs, what is registered, what the receipt says."""
    dest = dest_of("auto")
    units = sh("sh", "-c", "systemctl --user list-unit-files 'moss-server-*' --no-legend | wc -l",
               check=False, env=USER_ENV).stdout.decode().strip()
    servers = sh("pgrep", "-c", "-x", "moss-server", check=False).stdout.decode().strip()
    receipt = WORK / "move.fence.json"
    stage = json.loads(receipt.read_text()).get("stage") if receipt.exists() else None
    out({"retired": (dest / "instance-retired").exists(), "units": int(units or 0), "rustRunning": int(servers or 0),
         "https": curl(f"https://127.0.0.1:{port}/")[:1] + "xx",
         "oldRunning": {c: inspect(c)["State"]["Running"] for c in ("moss", "moss-postgres")},
         "oldRestart": {c: inspect(c)["HostConfig"]["RestartPolicy"]["Name"] for c in ("moss", "moss-postgres")},
         "receiptStage": stage if stage in ("fencing", "fenced", "releasing", "released") else (None if stage is None else "other")})


def start_attempts():
    """Every way to start a retired instance. Reports whether a server process came up."""
    dest = dest_of("auto")
    res = {"service-start": sh(INSTALL / "moss-launcher", "service-start", dest, check=False, env=USER_ENV).returncode}
    # A login start finds no stop marker, so the check in the run action is what must refuse.
    (dest / "service-stopped").unlink(missing_ok=True)
    res["service-run"] = sh("timeout", "10", INSTALL / "moss-launcher", "service-run", dest, check=False, env=USER_ENV).returncode
    sh("sh", "-c", "systemctl --user start 'moss-server-*.service'", check=False, env=USER_ENV)
    time.sleep(5)
    res["rustRunning"] = int(sh("pgrep", "-c", "-x", "moss-server", check=False).stdout.decode().strip() or 0)
    out(res)


def old_tamper(on):
    """Adds or removes one marker file in the old vault volume while the old side is stopped."""
    vol = root_volumes()["vault"]
    helper = inspect("moss-postgres")["Image"]
    cmd = "touch /r/.p8-rollback-tamper" if on else "rm -f /r/.p8-rollback-tamper"
    sh("docker", "run", "--rm", "--network", "none", "-v", f"{vol}:/r", "--entrypoint", "sh", helper, "-c", cmd)
    out({"tampered": on})


def old_compare(scope):
    """Compares the old side with the digest taken at the fence. `all` covers every table and root;
    `users` covers the account tables and roots, which a running old app does not change on start."""
    t0 = time.time()
    src = json.loads((PRIVATE / "source-digest.json").read_text())
    dbs, _, roots = old_digest(src["columns"])
    tables = src["databases"]["jarv1s"]
    keep = [t for t in tables if scope == "all" or t in ("app.users", "app.auth_accounts")]
    differ = [t for t in keep if dbs["jarv1s"].get(t) != tables[t]]
    other = [d for d in src["databases"] if d != "jarv1s" and scope == "all" and dbs.get(d) != src["databases"][d]]
    rootsMatch = {k: roots[k]["digest"] == src["roots"][k]["digest"] for k in src["roots"]}
    out({"equal": not differ and not other and all(rootsMatch.values()), "tables": len(keep), "differ": differ,
         "otherDatabasesDiffer": other, "roots": rootsMatch, "seconds": round(time.time() - t0, 1)})


def dest_of(arg):
    if arg != "auto":
        return Path(arg)
    found = sorted((APPDATA / "servers").glob("imported-*"))
    if len(found) != 1:
        raise GuestError(f"expected one imported instance, found {len(found)}")
    return found[0]


def prepare():
    """The staged install, as the package lays it out, and a key store that outlives one command."""
    sh("rm", "-rf", INSTALL)
    INSTALL.mkdir(parents=True)
    sh("tar", "-xzf", ROOT / "install.tgz", "-C", INSTALL)
    sh("sudo", "loginctl", "enable-linger", os.environ.get("USER", "tester"))
    home = Path.home()
    unit = home / ".config/systemd/user/p8-keyring.service"
    unit.parent.mkdir(parents=True, exist_ok=True)
    unit.write_text("[Service]\nExecStart=/bin/sh -c 'echo p8-throwaway-keyring | exec gnome-keyring-daemon --foreground --unlock --components=secrets'\n"
                    "Restart=always\n[Install]\nWantedBy=default.target\n")
    sh("systemctl", "--user", "daemon-reload", env=USER_ENV)
    sh("systemctl", "--user", "stop", "p8-keyring.service", check=False, env=USER_ENV)
    # Earlier proofs left their own keyring units in part 7's image; two daemons race for the bus.
    for other in unit.parent.glob("*.service"):
        if other != unit and "gnome-keyring-daemon" in other.read_text():
            sh("systemctl", "--user", "disable", "--now", other.name, check=False, env=USER_ENV)
    # A locked daemon started by D-Bus would answer first; replace it with the unlocked one.
    sh("pkill", "-x", "gnome-keyring-d", check=False)
    time.sleep(1)
    sh("rm", "-rf", home / ".local/share/keyrings", APPDATA)
    (home / ".local/share/keyrings").mkdir(parents=True)
    (home / ".local/share/keyrings/default").write_text("login")
    sh("systemctl", "--user", "enable", "--now", "p8-keyring.service", env=USER_ENV)
    time.sleep(3)
    owners = sh("pgrep", "-c", "-x", "gnome-keyring-d", check=False).stdout.decode().strip()
    out({"prepared": (INSTALL / "moss-launcher").exists() and (INSTALL / "moss-server").exists(),
         "keyringDaemons": int(owners or 0)})


def screen_start(port):
    APPDATA.mkdir(mode=0o700, exist_ok=True)
    APPDATA.chmod(0o700)
    log = (PRIVATE / "import-dev.log").open("ab")
    p = subprocess.Popen([BIN / "import-dev", APPDATA, INSTALL, str(port), PRIVATE / "import-trace.jsonl", WORK / "move.mossbak"],
                         stdout=log, stderr=log, stdin=subprocess.DEVNULL, env=USER_ENV, start_new_session=True)
    (PRIVATE / "import-dev.pid").write_text(str(p.pid))
    code = "000"
    for _ in range(60):
        code = curl(f"https://127.0.0.1:{port}/")
        if code.startswith("2"):
            break
        time.sleep(1)
    out({"screen": code.startswith("2")})


def screen_stop():
    pid = int((PRIVATE / "import-dev.pid").read_text())
    sh("kill", str(pid), check=False)
    out({"stopped": True})


def origins_standin():
    """Stand-in for the start-up refusal: drop carried https fronts the moved server rejects.

    The takeover keeps an owner's https front on its default port as a trusted origin, but the
    server refuses any origin that is not on its listener's port. An origin on another explicit
    port is a source stage that published the old app off its own port (run 1 only); it moves
    to the listener's port. Counts only.
    """
    file = dest_of("auto") / "network.json"
    config = json.loads(file.read_text())
    port = int(config["listen"].rsplit(":", 1)[1])
    kept, remapped, dropped = [], 0, 0
    for o in config["origins"]:
        u = urlsplit(o)
        if u.port is None:
            dropped += (443 if u.scheme == "https" else 80) != port
            if (443 if u.scheme == "https" else 80) == port:
                kept.append(o)
        elif u.port != port:
            kept.append(o.replace(f":{u.port}", f":{port}", 1))
            remapped += 1
        else:
            kept.append(o)
    kept = sorted(set(kept))
    if remapped or dropped:
        config["origins"] = kept
        file.write_text(json.dumps(config, indent=2))
        file.chmod(0o600)
    out({"dropped": dropped, "remapped": remapped, "kept": len(kept)})


def rust_start(port):
    t0 = time.time()
    dest = dest_of("auto")
    r = sh(INSTALL / "moss-launcher", "service-start", dest, check=False, env=USER_ENV)
    code = "000"
    for _ in range(300):
        code = curl(f"https://127.0.0.1:{port}/")
        if code[0] in "23":
            break
        time.sleep(1)
    out({"serviceStart": r.returncode, "https": code[:1] + "xx", "seconds": round(time.time() - t0, 1)})


def reboot_state(port):
    """After a reboot: the moved server comes back by itself and the old containers stay down."""
    code = "000"
    for _ in range(300):
        code = curl(f"https://127.0.0.1:{port}/")
        if code[0] in "23":
            break
        time.sleep(1)
    running = {c: inspect(c)["State"]["Running"] for c in ("moss", "moss-postgres")}
    policies = {c: inspect(c)["HostConfig"]["RestartPolicy"]["Name"] for c in ("moss", "moss-postgres")}
    out({"https": code[:1] + "xx", "oldRunning": running, "oldRestart": policies})


def main():
    PRIVATE.mkdir(mode=0o700, exist_ok=True)
    cmd, *rest = sys.argv[1:]
    if cmd == "stack":
        stack(int(rest[0]))
    elif cmd == "start":
        start(int(rest[0]))
    elif cmd == "source-digest":
        source_digest()
    elif cmd == "origins-standin":
        origins_standin()
    elif cmd == "reboot-state":
        reboot_state(int(rest[0]))
    elif cmd == "chat":
        chat(dest_of(rest[0]), rest[1])
    elif cmd == "manual-release":
        manual_release()
    elif cmd == "fence-state":
        fence_state()
    elif cmd == "specials":
        specials()
    elif cmd == "name-refs":
        name_refs()
    elif cmd == "aside-big-json":
        aside_big_json()
    elif cmd == "rename-names":
        rename_names()
    elif cmd == "export":
        export()
    elif cmd == "moved-digest":
        moved_digest(dest_of(rest[0]))
    elif cmd == "plant":
        plant(int(rest[0]))
    elif cmd == "tamper-one":
        tamper_one(dest_of(rest[0]))
    elif cmd == "accounts":
        accounts(dest_of(rest[0]), control=rest[1:] == ["control"])
    elif cmd == "sessions":
        sessions(int(rest[0]))
    elif cmd == "prepare":
        prepare()
    elif cmd == "screen-start":
        screen_start(int(rest[0]))
    elif cmd == "screen-stop":
        screen_stop()
    elif cmd == "rust-start":
        rust_start(int(rest[0]))
    elif cmd == "rollback":
        rollback(rest[0])
    elif cmd == "rollback-state":
        rollback_state(int(rest[0]))
    elif cmd == "start-attempts":
        start_attempts()
    elif cmd == "old-tamper":
        old_tamper(rest[0] == "on")
    elif cmd == "old-compare":
        old_compare(rest[0])
    elif cmd == "query":
        query(rest[0], rest[1], rest[2])
        out({"query": True})
    else:
        raise SystemExit("unknown command")


def text_digest(text):
    """Outside text may hold a file or host name, so the terminal gets only its digest prefix."""
    return "digest " + hashlib.sha256(str(text).encode()).hexdigest()[:12] + ", text in the private folder"


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # noqa: BLE001
        private("guest-error.txt", {"type": type(e).__name__, "text": str(e)})
        # Only this script's own refusals carry a sentence; any other error may echo a value.
        out({"error": str(e) if isinstance(e, GuestError) else type(e).__name__})
        sys.exit(1)
