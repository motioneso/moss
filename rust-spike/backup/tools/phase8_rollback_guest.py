#!/usr/bin/env python3
"""Runs inside the phase8_rollback_before_writes VM. Not meant for a developer's own computer.

State lives in /var/tmp/p8r/state.json so it survives a reboot. Commands:
  source                  throwaway published-image stack, independent data digest, real export
  install                 stage the Rust install folder (real launcher and database program, stub server)
  import NAME             real import into /var/tmp/p8r/NAME, stopped at awaiting approval
  activate NAME           real activation; the launcher registers a systemd user unit and starts Rust
  stop-service NAME       stop the Rust service so a test write can be made
  rust-write NAME         one accepted write on the Rust side
  late-write NAME         a write attempted straight at the frozen database
  freeze NAME --bin B     freeze-instance; verify-branch NAME --bin B restores the pinned branch
  branch-record NAME      print the saved after-writes record; report NAME prints the import report part
  retire NAME --bin B     run retire-instance with binary B
  release NAME --bin B    run release-fence with binary B
  tamper | untamper       add or remove a file in the old vault while the old side is stopped
  status NAME             print one JSON line about both sides
  start-attempts NAME     try every way to start the retired instance; print what started
  sampler-on | sampler-off | sampler-report
  ledger NAME             save the Rust ledger rows; oldrunner [--mismatch] runs the old runner on a copy
  digest                  print the independent old-data digest (compare with the saved one)
  refence                 put the old side back to fenced (stopped, restart=no, receipt stage fenced)
  teardown
"""
import argparse
import json
import os
import subprocess
import sys
import time
import uuid
from pathlib import Path

ROOT = Path("/var/tmp/p8r")
STATE = ROOT / "state.json"
BIN = ROOT / "bin"
INSTALL = ROOT / "install"
PG = ROOT / "postgres"
REPO = ROOT / "repo"
sys.path.insert(0, str(Path(__file__).resolve().parent))
os.environ.setdefault("PHASE7_DOCKER_SCRATCH", str(ROOT))
os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
from phase7_docker_export import Stack, command, expect  # noqa: E402

UID = os.getuid()
ENV = {**os.environ, "XDG_RUNTIME_DIR": f"/run/user/{UID}", "DBUS_SESSION_BUS_ADDRESS": f"unix:path=/run/user/{UID}/bus",
       "PHASE7_IMPORT_FREE_BYTES": "10000000000"}
STUB = """#!/bin/sh
# Stand-in for the Rust server. It holds the shared consumer lock like the real one does.
if [ "$1" = firewall-close ]; then exit 0; fi
inst="$2"
echo "$(date +%s) started" >> "$inst/stub-starts"
exec flock -s "$inst/update-consumers.lock" sh -c 'while [ ! -e "$1/service-stopped" ]; do sleep 0.2; done' sh "$inst"
"""


def load():
    return json.loads(STATE.read_text())


def save(state):
    STATE.write_text(json.dumps(state))


def sh(*args, check=True, env=None, data=None):
    return subprocess.run(list(map(str, args)), capture_output=True, check=check, env=env or ENV, input=data)


def dest(name):
    return ROOT / name


def source():
    ROOT.mkdir(exist_ok=True)
    scratch = ROOT / ("stack-" + uuid.uuid4().hex[:8])
    scratch.mkdir(mode=0o755)
    stack = Stack(scratch)
    stack.setup()
    runtime = json.loads(stack.file.read_text())["services"]["app"]["environment"]
    seed = command([BIN / "docker-import-fixture", "seed"], data=json.dumps(runtime).encode()).stdout
    stack.sql(seed.decode())
    second = "24da8cd7-d1ef-4d4a-a7a0-595ace14f001"
    command(["docker", "exec", "-i", stack.container("app"), "sh", "-c",
             f"mkdir -p /data/vaults/{second}; cat > /data/vaults/{second}/attachment.bin"], data=os.urandom(16384))
    app, worker, db = (stack.container(s) for s in ("app", "worker", "postgres"))
    # Stop the writers first so the independent digest is taken on quiet data.
    command(["docker", "stop", app, worker])
    plan = {"project": stack.project, "database": "jarv1s", "postgres": db, "writers": [app, worker],
            "externalSupervisorsDisabled": True,
            "credentialsNotCarried": [{"kind": "fixture-cli-session", "reason": "sign in again on the new computer"}],
            "mounts": [{"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                       {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same source vault"}]}
    state = {"project": stack.project, "scratch": str(scratch), "compose": str(stack.file), "ids": [app, worker, db],
             "port": stack.port, "image": os.environ.get("PHASE7_DOCKER_IMAGE", "ghcr.io/motioneso/moss:edge")}
    state["digest"] = old_digest(state)
    archive = scratch / "move.mossbak"
    result, words = stack.run_export(plan, archive)
    if result.returncode:
        raise RuntimeError("export refused: " + json.loads(result.stdout).get("error", "unknown"))
    src = ROOT / "src"
    shutil_rm(src)
    src.mkdir()
    (src / "move.mossbak").write_bytes(archive.read_bytes())
    (src / "words").write_bytes(words)
    (src / "words").chmod(0o600)
    state["receipt"] = str(archive.with_suffix(".fence.json"))
    receipt = json.loads(Path(state["receipt"]).read_text())
    expect("originalDigest" in receipt and "networkAliases" in receipt["containers"][0], "the receipt records the old data digest and network aliases")
    save(state)
    print("source: ok", flush=True)


def old_digest(state):
    """Independent of the exporter's own digest code: md5 over every app table, plus the vault files."""
    db = state["ids"][2]
    started = sh("docker", "inspect", "-f", "{{.State.Running}}", db).stdout.strip() == b"true"
    if not started:
        sh("docker", "start", db)
        time.sleep(5)
    sql = ("SELECT md5(string_agg(x, ',' ORDER BY x)) FROM (SELECT n.nspname||'.'||c.relname||':'||"
           "(xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I', n.nspname, c.relname), false, true, '')))[1]::text AS x "
           "FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE c.relkind='r' AND n.nspname NOT IN ('pg_catalog','information_schema')) t")
    rows = sh("docker", "exec", db, "psql", "-XAt", "-U", "postgres", "-d", "jarv1s", "-c", sql).stdout.decode().strip()
    data = sh("docker", "exec", db, "psql", "-XAt", "-U", "postgres", "-d", "jarv1s", "-c",
              "SELECT md5(string_agg(t::text, E'\\n' ORDER BY t::text)) FROM app.users t").stdout.decode().strip()
    # Row counts miss in-place changes, so hash job states and connector states too.
    states = sh("docker", "exec", db, "psql", "-XAt", "-U", "postgres", "-d", "jarv1s", "-c",
                "SELECT coalesce((SELECT md5(string_agg(id::text||state::text, ',' ORDER BY id::text)) FROM pgboss.job), '')||'/'||"
                "coalesce((SELECT md5(string_agg(id::text||status::text, ',' ORDER BY id::text)) FROM app.connector_accounts), '')").stdout.decode().strip()
    vault = sh("sh", "-c", f"docker run --rm --entrypoint sh -v {state['project']}_vault:/v {state['image']} -c "
                           "'cd /v && find . -type f | sort | xargs md5sum | md5sum'").stdout.decode().strip()
    if not started:
        sh("docker", "stop", db)
    return f"{rows}|{data}|{states}|{vault}"


def install():
    shutil_rm(INSTALL)
    (INSTALL / "web").mkdir(parents=True)
    for name in ("moss-launcher", "moss-db"):
        sh("cp", BIN / name, INSTALL / name)
    (INSTALL / "moss-server").write_text(STUB)
    (INSTALL / "moss-server").chmod(0o755)
    (INSTALL / "postgres").symlink_to(PG)
    (INSTALL / "schema").symlink_to(REPO)
    keyring()
    print("install: ok", flush=True)


def shutil_rm(path):
    sh("rm", "-rf", path, check=False)


def keyring():
    """A key store that outlives one command: the import writes the key, the systemd user unit reads it."""
    home = Path.home()
    unit = home / ".config/systemd/user/p8r-keyring.service"
    unit.parent.mkdir(parents=True, exist_ok=True)
    unit.write_text("[Service]\nExecStart=/bin/sh -c 'echo p8r-throwaway-keyring | exec gnome-keyring-daemon --foreground --unlock --components=secrets'\n"
                    "Restart=always\n[Install]\nWantedBy=default.target\n")
    sh("systemctl", "--user", "daemon-reload")
    sh("systemctl", "--user", "stop", "p8r-keyring.service", check=False)
    # A locked daemon started by D-Bus would answer first; replace it with the unlocked one.
    sh("pkill", "-x", "gnome-keyring-d", check=False)
    time.sleep(1)
    # Instance names repeat between runs, and the import refuses a name that already has a key.
    sh("rm", "-rf", home / ".local/share/keyrings")
    (home / ".local/share/keyrings").mkdir(parents=True)
    (home / ".local/share/keyrings/default").write_text("login")
    sh("systemctl", "--user", "enable", "--now", "p8r-keyring.service")
    time.sleep(3)


def import_instance(name):
    r = sh("env", "PHASE7_IMPORT_FREE_BYTES=10000000000", BIN / "docker-import-fixture", "import", ROOT / "src", dest(name), PG, REPO, check=False)
    if r.returncode:
        print(r.stderr.decode()[-800:], file=sys.stderr)
        raise RuntimeError("import failed")
    print("import: ok", flush=True)


def activate(name):
    r = sh(BIN / "docker-import-fixture", "activate-service", dest(name), INSTALL, check=False)
    if r.returncode:
        print(r.stderr.decode()[-800:], file=sys.stderr)
        raise RuntimeError("activation failed")
    for _ in range(60):
        if rust_running(name):
            print("activate: ok, Rust is running", flush=True)
            return
        time.sleep(1)
    print(sh("tail", "-n", "20", dest(name) / "database.log", check=False).stdout.decode(), file=sys.stderr)
    raise RuntimeError("Rust did not start after activation")


def rust_running(name):
    return sh("pgrep", "-f", f"moss-server --instance {dest(name)}", check=False).returncode == 0 or \
        (dest(name) / "stub-starts").exists() and sh("pgrep", "-f", f"flock -s {dest(name)}/update-consumers.lock", check=False).returncode == 0


def unit_state(name):
    out = sh("systemctl", "--user", "list-units", "--all", "--plain", "--no-legend", "moss-server-*.service", check=False).stdout.decode()
    files = sh("systemctl", "--user", "list-unit-files", "--no-legend", "moss-server-*.service", check=False).stdout.decode()
    return out.strip(), files.strip()


def status(name):
    state = load()
    old = sh("docker", "ps", "-q", "--filter", f"label=com.docker.compose.project={state['project']}").stdout.split()
    apps = [c for c in state["ids"][:2] if sh("docker", "inspect", "-f", "{{.State.Running}}", c).stdout.strip() == b"true"]
    units, files = unit_state(name)
    print(json.dumps({"rustRunning": rust_running(name), "oldRunning": len(old), "oldWritersRunning": len(apps),
                      "retired": (dest(name) / "instance-retired").exists(), "units": len(files.splitlines())}), flush=True)


def run_bin(binary, *args):
    r = sh(binary, *args, check=False)
    out = r.stdout.decode().strip().splitlines()
    print(out[-1] if out else json.dumps({"ok": False, "error": r.stderr.decode()[-300:]}), flush=True)
    sys.exit(0 if r.returncode == 0 else 3)


def stub_starts(d):
    f = d / "stub-starts"
    return len(f.read_text().splitlines()) if f.exists() else 0


def start_attempts(name):
    """Every way to start the retired instance. Reports how many times the server program was started."""
    d = dest(name)
    before = stub_starts(d)
    results = {}
    results["service-start"] = sh(INSTALL / "moss-launcher", "service-start", d, check=False).returncode
    # A login start finds no stop marker, so the check in the run action is what must refuse.
    (d / "service-stopped").unlink(missing_ok=True)
    run = sh("timeout", "5", INSTALL / "moss-launcher", "service-run", d, check=False)
    results["service-run"] = run.returncode
    results["service-run-says"] = (run.stderr + run.stdout).decode(errors="replace").strip()[-160:]
    sh("sh", "-c", "systemctl --user start 'moss-server-*.service'", check=False)
    time.sleep(3)
    results["serverStarts"] = stub_starts(d) - before
    results["rustRunning"] = rust_running(name)
    print(json.dumps(results), flush=True)


def sampler(on):
    unit = Path("/etc/systemd/system/p8r-sampler.service")
    if on:
        state = load()
        body = ("[Unit]\nAfter=docker.service\n[Service]\nUser=tester\nRestart=always\n"
                f"ExecStart=/usr/bin/python3 -I {Path(__file__).resolve()} sample\n"
                "[Install]\nWantedBy=multi-user.target\n")
        tmp = ROOT / "sampler.service"
        tmp.write_text(body)
        (ROOT / "sampler.log").write_text("")
        sh("sudo", "install", "-m", "644", tmp, unit)
        sh("sudo", "systemctl", "daemon-reload")
        sh("sudo", "systemctl", "enable", "--now", "p8r-sampler.service")
    else:
        sh("sudo", "systemctl", "disable", "--now", "p8r-sampler.service", check=False)
        sh("sudo", "rm", "-f", unit)


def sample():
    # The project name is read from the state file, never put in the unit text, so the one-writer
    # check does not take the sampler for a service that starts the source.
    project = load()["project"]
    log = ROOT / "sampler.log"
    label = f"label=com.docker.compose.project={project}"
    while True:
        try:
            rust = sh("pgrep", "-f", "flock -s .*update-consumers.lock", check=False).returncode == 0
            old = bool(sh("docker", "ps", "-q", "--filter", label, "--filter", "label=com.docker.compose.service=app", check=False).stdout.split()
                       or sh("docker", "ps", "-q", "--filter", label, "--filter", "label=com.docker.compose.service=worker", check=False).stdout.split())
            with log.open("a") as f:
                f.write(f"{int(time.time())} rust={int(rust)} old={int(old)}{' VIOLATION' if rust and old else ''}\n")
        except Exception:
            pass
        time.sleep(0.5)


def sampler_report():
    lines = (ROOT / "sampler.log").read_text().splitlines()
    bad = [l for l in lines if "VIOLATION" in l]
    both_seen = any("rust=1" in l for l in lines) and any("old=1" in l for l in lines)
    print(json.dumps({"samples": len(lines), "violations": len(bad), "rustSeen": any("rust=1" in l for l in lines),
                      "oldSeen": any("old=1" in l for l in lines), "bothSeen": both_seen}), flush=True)


def tamper(state, on):
    cmd = "echo x > /v/p8-tamper" if on else "rm -f /v/p8-tamper"
    sh("docker", "run", "--rm", "--entrypoint", "sh", "-v", f"{state['project']}_vault:/v", state["image"], "-c", cmd)


def tamper_row(state, on):
    db = state["ids"][2]
    started = sh("docker", "inspect", "-f", "{{.State.Running}}", db).stdout.strip() == b"true"
    if not started:
        sh("docker", "start", db)
        for _ in range(30):
            if sh("docker", "exec", db, "pg_isready", "-U", "postgres", check=False).returncode == 0:
                break
            time.sleep(1)
    sign = "+" if on else "-"
    sh("docker", "exec", db, "psql", "-XAt", "-U", "postgres", "-d", "jarv1s", "-c",
       f"UPDATE app.users SET created_at = created_at {sign} interval '1 second'")
    if not started:
        sh("docker", "stop", db)


def digest_now(state, stop_writers):
    """Independent digest. With stop_writers the old app and worker are stopped first and started again."""
    app, worker = state["ids"][:2]
    if stop_writers:
        sh("docker", "stop", app, worker)
    now = old_digest(state)
    if stop_writers:
        sh("docker", "start", app, worker)
    saved = state["digest"]
    # Parts are table counts | the users table | vault files. Once the old app runs it may add rows
    # of its own, so after a release only the users table and the vault are compared.
    parts = lambda d: d.split("|")  # noqa: E731
    equal = now == saved if not stop_writers else parts(now)[1:] == parts(saved)[1:]
    print(json.dumps({"equal": equal, "now": now, "saved": saved}), flush=True)


def refence(state):
    for c in state["ids"]:
        sh("docker", "update", "--restart=no", c)
    sh("docker", "stop", *state["ids"])
    receipt = json.loads(Path(state["receipt"]).read_text())
    receipt["stage"] = "fenced"
    Path(state["receipt"]).write_text(json.dumps(receipt))
    db = state["ids"][2]
    for net in receipt["containers"][2]["networksBefore"]:
        sh("docker", "network", "disconnect", net, db, check=False)


def ledger(name):
    r = sh(BIN / "docker-import-fixture", "ledger", dest(name), PG)
    (ROOT / "ledger.json").write_bytes(r.stdout)
    data = json.loads(r.stdout)
    print(json.dumps({"core": len(data["core"]), "module": len(data["module"])}), flush=True)


def oldrunner(mismatch):
    """Old TypeScript migration runner against a copy that carries the real Rust ledger rows."""
    state = load()
    project, db = state["project"], state["ids"][2]
    ledger_rows = json.loads((ROOT / "ledger.json").read_text())
    if mismatch:
        # Same version as a real row, different checksum: the old runner must object.
        row = ledger_rows["core"][0]
        for k in row:
            if "hash" in k or "checksum" in k:
                row[k] = "0" * len(str(row[k]))
    psql = ["docker", "exec", "-i", db, "psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres"]
    sh(*psql, "-d", "postgres", "-c", "DROP DATABASE IF EXISTS copy_rust")
    cfg = json.loads(Path(state["compose"]).read_text())
    url = cfg["services"]["migrate"]["environment"]["JARVIS_MIGRATION_DATABASE_URL"].replace("/jarv1s", "/copy_rust")
    owner = url.split("://", 1)[1].split(":", 1)[0]
    sh(*psql, "-d", "postgres", "-c", "CREATE DATABASE copy_rust")
    dump = sh("docker", "exec", db, "pg_dump", "-U", "postgres", "-d", "jarv1s").stdout
    sh(*psql, "-d", "copy_rust", data=dump)
    load_sql = ("TRUNCATE app.schema_migrations; TRUNCATE app.module_schema_migrations; "
                "INSERT INTO app.schema_migrations SELECT * FROM jsonb_populate_recordset(null::app.schema_migrations, $j${}$j$::jsonb); "
                "INSERT INTO app.module_schema_migrations SELECT * FROM jsonb_populate_recordset(null::app.module_schema_migrations, $j${}$j$::jsonb);"
                ).format(json.dumps(ledger_rows["core"]), json.dumps(ledger_rows["module"]))
    sh(*psql, "-d", "copy_rust", data=load_sql.encode())
    # The dump keeps owners and grants, so the migration role owns the copy as it owns the real database.
    sh(*psql, "-d", "postgres", "-c", f'ALTER DATABASE copy_rust OWNER TO "{owner}"')
    r = sh("docker", "compose", "-p", project, "-f", state["compose"], "--profile", "ops", "run", "--rm",
           "-e", f"JARVIS_MIGRATION_DATABASE_URL={url}", "migrate", check=False)
    text = (r.stdout + r.stderr).decode(errors="replace")
    sh(*psql, "-d", "postgres", "-c", "DROP DATABASE copy_rust", check=False)
    print(json.dumps({"exit": r.returncode, "changedMessage": "has changed after being applied" in text,
                      "coreRows": len(ledger_rows["core"]), "moduleRows": len(ledger_rows["module"]),
                      "tail": text[-600:]}), flush=True)


def teardown():
    state = load() if STATE.exists() else None
    sampler(False)
    sh("sh", "-c", "for u in $(systemctl --user list-unit-files --no-legend 'moss-server-*.service' | cut -d' ' -f1); do systemctl --user disable --now $u; rm -f ~/.config/systemd/user/$u; done; systemctl --user daemon-reload", check=False)
    if state:
        command(["docker", "compose", "-p", state["project"], "-f", state["compose"], "down", "--volumes", "--remove-orphans"], check=False)
        sh("sudo", "rm", "-rf", state["scratch"], check=False)
    sh("sh", "-c", "docker ps -aq --filter name=js440-export | xargs -r docker rm -f; docker volume ls -q --filter name=js440-export | xargs -r docker volume rm -f; docker network ls -q --filter name=js440-export | xargs -r docker network rm", check=False)
    sh("sudo", "rm", "-rf", *[ROOT / n for n in "abcdefgh"], ROOT / "src", ROOT / "install", check=False)
    print("teardown: ok", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command")
    parser.add_argument("name", nargs="*")
    parser.add_argument("--bin")
    parser.add_argument("--receipt-from-state", action="store_true")
    parser.add_argument("--mismatch", action="store_true")
    args = parser.parse_args()
    c, n = args.command, (args.name[0] if args.name else None)
    if c == "sample":
        return sample()
    if c == "source":
        source()
    elif c == "install":
        install()
    elif c == "teardown":
        teardown()
    elif c == "sampler-report":
        sampler_report()
    elif c == "import":
        import_instance(n)
    elif c == "activate":
        activate(n)
    elif c == "stop-service":
        sh(INSTALL / "moss-launcher", "service-stop", dest(n))
        time.sleep(3)
    elif c == "rust-write":
        sh(BIN / "docker-import-fixture", "rust-write", dest(n), PG)
        print("rust-write: ok", flush=True)
    elif c == "late-write":
        r = sh(BIN / "docker-import-fixture", "late-write", dest(n), PG, check=False)
        print(json.dumps({"ok": r.returncode == 0, "err": r.stderr.decode()[-200:]}), flush=True)
    elif c in ("drop-table", "half-freeze"):
        sh(BIN / "docker-import-fixture", c, dest(n), PG)
        print(c + ": ok", flush=True)
    elif c == "freeze":
        run_bin(args.bin, "freeze-instance", "--instance", dest(n), "--install", INSTALL)
    elif c == "verify-branch":
        run_bin(args.bin, "verify-branch", "--instance", dest(n), "--install", INSTALL)
    elif c == "branch-record":
        print(json.dumps(json.loads((dest(n) / "rollback-branch.json").read_text())), flush=True)
    elif c == "report":
        r = sh(BIN / "docker-import-fixture", "report", dest(n), check=False)
        print(r.stdout.decode().strip().splitlines()[-1] if r.stdout.strip() else "{}", flush=True)
    elif c == "retire":
        run_bin(args.bin, "retire-instance", "--instance", dest(n), "--install", INSTALL)
    elif c == "release":
        run_bin(args.bin, "release-fence", load()["receipt"], "--instance", dest(n))
    elif c == "tamper":
        tamper(load(), True)
    elif c == "untamper":
        tamper(load(), False)
    elif c == "status":
        status(n)
    elif c == "start-attempts":
        start_attempts(n)
    elif c == "sampler-on":
        sampler(True)
    elif c == "sampler-off":
        sampler(False)
    elif c == "ledger":
        ledger(n)
    elif c == "oldrunner":
        oldrunner(args.mismatch)
    elif c == "tamper-row":
        tamper_row(load(), True)
    elif c == "untamper-row":
        tamper_row(load(), False)
    elif c == "digest-after-stop":
        digest_now(load(), True)
    elif c == "digest-quiet":
        digest_now(load(), False)
    elif c == "remove-service":
        sh(INSTALL / "moss-launcher", "service-remove", dest(n), check=False)
    elif c == "digest":
        print(old_digest(load()))
    elif c == "refence":
        refence(load())


if __name__ == "__main__":
    main()
