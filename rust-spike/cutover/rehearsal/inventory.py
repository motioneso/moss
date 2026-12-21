"""Collect and compare an inventory of a Moss Docker install, on the host or inside a VM.

The same collector runs against prod's stopped volumes (read-only mounts) and against the rehearsal
copy, so the two sides cannot drift apart. Results hold names and content only in the private
reference file. Anything printed to a log goes through `summary`, which gives counts and digests.
"""
import hashlib
import json
import subprocess
import tempfile

# One shell program run in a helper container. It lists every file's hash, every entry's type, size,
# owner, mode and link target, then hashes that listing. Names stay inside the container.
ROOT_SCRIPT = r"""
cd /r || exit 3
{ find . -type f -print0 | sort -z | xargs -0 -r sha256sum;
  find . ! -type d -printf '%y %s %U %G %m %P -> %l\n' | sort;
  find . -type d -printf 'd %U %G %m %P\n' | sort; } > /tmp/listing
files=$(find . -type f | wc -l)
bytes=$(find . -type f -printf '%s\n' | awk '{s+=$1} END {printf "%.0f", s+0}')
printf '{"files": %s, "bytes": %s, "digest": "%s"}\n' "$files" "$bytes" "$(sha256sum < /tmp/listing | cut -d' ' -f1)"
"""

FACTS_SQL = r"""
select json_build_object(
  'extensions', (select coalesce(json_agg(extname order by extname), '[]') from pg_extension),
  'tables', (select coalesce(json_object_agg(t, c order by t), '{}') from (
      select format('%I.%I', table_schema, table_name) as t,
             (xpath('/row/c/text()', query_to_xml(format('select count(*) as c from %I.%I', table_schema, table_name), false, true, '')))[1]::text::bigint as c
      from information_schema.tables
      where table_type = 'BASE TABLE' and table_schema not in ('pg_catalog', 'information_schema')) x),
  'jobs', (case when to_regclass('pgboss.job') is null then '{}'::json else
      (xpath('/row/j/text()', query_to_xml('select coalesce(json_object_agg(k, c), ''{}'')::text as j from (select name || ''/'' || state::text as k, count(*) as c from pgboss.job group by 1) x', false, true, '')))[1]::text::json end)
);
"""


class Host:
    """Run docker commands on this machine."""

    def run(self, args, check=True, stdin=None):
        r = subprocess.run(args, capture_output=True, stdin=stdin if stdin is not None else subprocess.DEVNULL)
        if check and r.returncode:
            raise RuntimeError(f"command failed ({r.returncode}): {' '.join(map(str, args))[:160]}\n{r.stderr.decode()[-400:]}")
        return r


class InVm:
    def __init__(self, vm):
        self.vm = vm

    def run(self, args, check=True, stdin=None):
        return self.vm.run(*map(str, args), check=check, stdin=stdin)


def docker(runner, *args, check=True):
    return runner.run(["docker", *args], check=check)


def root_facts(runner, helper_image, source):
    """File count, bytes and one digest over every file's content, type, owner and mode. `source` is a volume name or a folder."""
    r = docker(runner, "run", "--rm", "--network", "none", "-v", f"{source}:/r:ro", "--entrypoint", "sh",
               helper_image, "-c", ROOT_SCRIPT)
    return json.loads(r.stdout.decode().strip().splitlines()[-1])


def db_facts(runner, container):
    """Cluster roles, and per database: extensions, row count per table, job count per kind and state."""
    def psql(db, f=None, c=None):
        args = ["docker", "exec", "-i", container, "psql", "-XAt", "-U", "postgres", "-d", db, "-v", "ON_ERROR_STOP=1"]
        return runner.run(args + (["-c", c] if c else ["-f", "/dev/stdin"]), stdin=f).stdout.decode().strip()

    names = psql("postgres", c="select datname from pg_database where not datistemplate and datname <> 'postgres' order by 1").split()
    out = {"roles": json.loads(psql("postgres", c="select coalesce(json_agg(rolname order by rolname), '[]') from pg_roles where rolname !~ '^pg_'")),
           "databases": {}}
    for name in names:
        with tempfile.TemporaryFile() as f:
            f.write(FACTS_SQL.encode())
            f.seek(0)
            out["databases"][name] = json.loads(psql(name, f=f).splitlines()[-1])
    return out


def container_facts(runner, container):
    """Image ID and mount targets of a container, read with `docker inspect` only. No names or paths of sources."""
    fmt = '{"image": "{{.Image}}", "mounts": {{json .Mounts}}}'
    raw = json.loads(docker(runner, "inspect", "--format", fmt, container).stdout.decode())
    return {"image": raw["image"], "mounts": sorted(f'{m["Destination"]}{"" if m["RW"] else " ro"}' for m in raw["mounts"])}


def digest(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True).encode()).hexdigest()


def compare(reference, copy):
    """Return a list of failed check names. Empty means the copy matches the reference."""
    failed = []

    def check(name, ok):
        if not ok:
            failed.append(name)

    for who in ("app", "db"):
        check(f"image id ({who})", reference["containers"][who]["image"] == copy["containers"][who]["image"])
        check(f"mounts ({who})", reference["containers"][who]["mounts"] == copy["containers"][who]["mounts"])
    check("roles", reference["db"]["roles"] == copy["db"]["roles"])
    check("database set", sorted(reference["db"]["databases"]) == sorted(copy["db"]["databases"]))
    for n in sorted(set(reference["db"]["databases"]) & set(copy["db"]["databases"])):
        r, c = reference["db"]["databases"][n], copy["db"]["databases"][n]
        check("extensions", r["extensions"] == c["extensions"])
        check("table row counts", r["tables"] == c["tables"])
        check("job counts", r["jobs"] == c["jobs"])
    check("captured root set", sorted(reference["roots"]) == sorted(copy["roots"]))
    for name in sorted(set(reference["roots"]) & set(copy["roots"])):
        check(f"root {name} file count", reference["roots"][name]["files"] == copy["roots"][name]["files"])
        check(f"root {name} bytes", reference["roots"][name]["bytes"] == copy["roots"][name]["bytes"])
        check(f"root {name} digest", reference["roots"][name]["digest"] == copy["roots"][name]["digest"])
    return failed


def require_populated(reference):
    """Return reasons a reference is too empty to prove anything. Empty list means it is fine."""
    bad = []
    dbs = reference["db"]["databases"]
    if not dbs:
        bad.append("no databases")
    if not sum(c for v in dbs.values() for c in v["tables"].values()):
        bad.append("no table rows")
    for name in ("db", "vault", "modules"):
        if reference["roots"].get(name, {}).get("files", 0) == 0:
            bad.append(f"root {name} has no files")
    return bad


def summary(inv):
    """Counts and digests only. Safe to log and to put in the proof."""
    dbs = inv["db"]["databases"]
    tables = {f"{d}/{t}": c for d, v in sorted(dbs.items()) for t, c in v["tables"].items()}
    jobs = {f"{d}/{k}": c for d, v in sorted(dbs.items()) for k, c in v["jobs"].items()}
    return {
        "imageIdDigest": hashlib.sha256(inv["containers"]["app"]["image"].encode()).hexdigest()[:16],
        "mounts": len(inv["containers"]["app"]["mounts"]), "dbMounts": len(inv["containers"]["db"]["mounts"]),
        "databases": len(dbs), "roles": len(inv["db"]["roles"]), "rolesDigest": digest(inv["db"]["roles"])[:16],
        "tables": len(tables), "rows": sum(tables.values()), "tablesDigest": digest(tables)[:16],
        "jobKinds": len({k.rsplit("/", 1)[0] for k in jobs}), "jobs": sum(jobs.values()), "jobsDigest": digest(jobs)[:16],
        "roots": {n: {"files": r["files"], "bytes": r["bytes"], "digest": r["digest"][:16]} for n, r in sorted(inv["roots"].items())},
    }
