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
  find . -printf '%y %s %U %G %m %P -> %l\n' | sort; } > /tmp/listing
files=$(find . -type f | wc -l)
bytes=$(find . -type f -printf '%s\n' | awk '{s+=$1} END {printf "%.0f", s+0}')
printf '{"files": %s, "bytes": %s, "digest": "%s"}\n' "$files" "$bytes" "$(sha256sum < /tmp/listing | cut -d' ' -f1)"
"""

FACTS_SQL = r"""
select json_build_object(
  'roles', (select coalesce(json_agg(rolname order by rolname), '[]') from pg_roles where rolname !~ '^pg_'),
  'extensions', (select coalesce(json_agg(extname order by extname), '[]') from pg_extension),
  'tables', (select coalesce(json_object_agg(t, c order by t), '{}') from (
      select format('%I.%I', table_schema, table_name) as t,
             (xpath('/row/c/text()', query_to_xml(format('select count(*) as c from %I.%I', table_schema, table_name), false, true, '')))[1]::text::bigint as c
      from information_schema.tables
      where table_type = 'BASE TABLE' and table_schema not in ('pg_catalog', 'information_schema')) x),
  'jobs', (case when to_regclass('pgboss.job') is null then '{}'::json else
      (select coalesce(json_object_agg(k, c order by k), '{}') from (
         select name || '/' || state::text as k, count(*) as c from pgboss.job group by 1) j) end)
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
    """Roles, extensions, row count per table and job count per kind and state from a running database container."""
    sh = ('db=$(psql -XAt -U postgres -d postgres -c "select datname from pg_database where not datistemplate '
          'and datname <> \'postgres\' order by 1"); [ "$(echo "$db" | wc -l)" = 1 ] || { echo "databases: $db" >&2; exit 4; }; '
          'psql -XAt -U postgres -d "$db" -v ON_ERROR_STOP=1 -f /dev/stdin')
    with tempfile.TemporaryFile() as f:
        f.write(FACTS_SQL.encode())
        f.seek(0)
        r = runner.run(["docker", "exec", "-i", container, "sh", "-c", sh], stdin=f)
    return json.loads(r.stdout.decode().strip().splitlines()[-1])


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
    check("extensions", reference["db"]["extensions"] == copy["db"]["extensions"])
    check("table row counts", reference["db"]["tables"] == copy["db"]["tables"])
    check("job counts", reference["db"]["jobs"] == copy["db"]["jobs"])
    check("captured root set", sorted(reference["roots"]) == sorted(copy["roots"]))
    for name in sorted(set(reference["roots"]) & set(copy["roots"])):
        check(f"root {name} file count", reference["roots"][name]["files"] == copy["roots"][name]["files"])
        check(f"root {name} bytes", reference["roots"][name]["bytes"] == copy["roots"][name]["bytes"])
        check(f"root {name} digest", reference["roots"][name]["digest"] == copy["roots"][name]["digest"])
    return failed


def summary(inv):
    """Counts and digests only. Safe to log and to put in the proof."""
    tables = inv["db"]["tables"]
    return {
        "imageIdDigest": hashlib.sha256(inv["containers"]["app"]["image"].encode()).hexdigest()[:16],
        "mounts": len(inv["containers"]["app"]["mounts"]) , "dbMounts": len(inv["containers"]["db"]["mounts"]),
        "roles": len(inv["db"]["roles"]), "rolesDigest": digest(inv["db"]["roles"])[:16],
        "tables": len(tables), "rows": sum(tables.values()), "tablesDigest": digest(tables)[:16],
        "jobKinds": len({k.rsplit("/", 1)[0] for k in inv["db"]["jobs"]}), "jobs": sum(inv["db"]["jobs"].values()),
        "roots": {n: {"files": r["files"], "bytes": r["bytes"], "digest": r["digest"][:16]} for n, r in sorted(inv["roots"].items())},
    }
