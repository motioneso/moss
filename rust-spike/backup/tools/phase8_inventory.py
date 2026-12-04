#!/usr/bin/env python3
"""phase8_inventory: read-only Docker install inventory against a throwaway published-image stack.

Reuses the phase 7 part 16a stack (random Compose project, reserved dev port, generated secrets,
cleanup in finally). Never touches any install it did not create. All data is synthetic.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from phase7_docker_export import REPO, TARGET, Stack, build, command, expect  # noqa: E402

BIN = TARGET / "debug/moss-docker-export"
HOME_UNITS = Path.home() / ".config/systemd/user"


class Inventory(Stack):
    def __init__(self, scratch):
        super().__init__(scratch)
        self.notes = scratch / "notes"
        self.notes.mkdir(mode=0o777)
        self.notes.chmod(0o777)
        self.note_name = "fixture-note-" + uuid.uuid4().hex[:12] + ".md"
        (self.notes / self.note_name).write_text("fixture note body\n")
        (self.notes / self.note_name).chmod(0o666)
        self.extra_volumes = [f"{self.notes}:/data/notes"]
        self.unit = HOME_UNITS / f"phase8-inventory-{uuid.uuid4().hex[:10]}.service"
        self.cron = scratch / "cron.d"
        self.writer = None
        self.sidecar = None
        self.shim_log = scratch / "docker-verbs.log"

    # ----- helpers -----
    def plan(self, db, app, worker, extra=None):
        plan = {"project": self.project, "database": "jarv1s", "postgres": db, "writers": [app, worker],
                "mounts": [
                    {"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                    {"container": app, "target": "/data/notes", "archive": "notes", "disposition": "transferred"},
                    {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same volume captured from app"},
                    {"container": worker, "target": "/data/notes", "disposition": "reconstructed", "reason": "same folder captured from app"}],
                "moduleDispositions": [{"module": "fixture-unavailable", "disposition": "preserved-inactive", "reason": "planted fixture module"}],
                "hostCronPaths": [str(self.cron)]}
        plan.update(extra or {})
        return plan

    def run_inventory(self, plan, name="plan"):
        config = self.scratch / f"{name}.json"
        config.write_text(json.dumps(plan))
        faults = self.scratch / "shim"
        faults.mkdir(exist_ok=True)
        shim = faults / "docker"
        real = shutil.which("docker", path=os.environ["PATH"])
        # The shim logs every Docker verb (and the in-container program for exec), then passes through.
        shim.write_text(f'#!/bin/sh\nprintf "%s" "$1" >> "{self.shim_log}"\n'
                        f'if [ "$1" = exec ]; then for a in "$@"; do case "$a" in find|sh) printf " %s" "$a" >> "{self.shim_log}";; esac; done; fi\n'
                        f'printf "\\n" >> "{self.shim_log}"\nexec "{real}" "$@"\n')
        shim.chmod(0o700)
        env = {**os.environ, "PATH": f"{faults}{os.pathsep}{os.environ['PATH']}"}
        return command([BIN, "inventory", "--config", config], env=env, check=False)

    def plant(self, sql):
        # Planted statements carry no secrets, so their psql errors are safe to show.
        r = command(["docker", "exec", "-i", self.container("postgres"), "psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", "jarv1s"],
                    data=sql.encode(), check=False)
        if r.returncode:
            raise RuntimeError("planting failed: " + r.stderr.decode()[:300])

    def state(self):
        out = {}
        for c in self.compose("ps", "-aq").stdout.decode().split():
            i = self.inspect(c)
            out[i["Id"]] = (i["State"]["Running"], i["State"]["StartedAt"], i["HostConfig"]["RestartPolicy"]["Name"],
                            sorted(i["NetworkSettings"]["Networks"]))
        return out

    def healthy(self):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health/ready", timeout=3) as r:
                return r.status == 200
        except OSError:
            return False

    def unclassified(self, result):
        report = json.loads(result.stdout)
        if report.get("ok") is False:
            return report["report"]["unclassified"]
        return report["unclassified"]

    # ----- the proof -----
    def prove(self):
        self.setup()
        app, worker, db = (self.container(s) for s in ("app", "worker", "postgres"))
        # Planted jobs in several states, a planted host unit, a planted cron entry and host writer.
        self.sql("INSERT INTO pgboss.job(name, data, state) VALUES ('connectors.imap-sync','{}','created'),"
                 "('connectors.imap-sync','{}','completed'),('news.refresh','{}','failed'),('news.refresh','{}','created');")
        HOME_UNITS.mkdir(parents=True, exist_ok=True)
        self.unit.write_text(f"[Service]\nExecStart=/usr/bin/docker compose -p {self.project} up\n")
        self.cron.mkdir()
        (self.cron / "moss").write_text(f"@reboot root docker compose -p {self.project} up -d\n")
        self.writer = subprocess.Popen([sys.executable, "-I", "-c",
                                        f"import time; f=open({str(self.notes / self.note_name)!r},'a'); time.sleep(600)"])
        time.sleep(1)
        plan = self.plan(db, app, worker)
        before = self.state()
        stop = threading.Event()
        health = []
        threading.Thread(target=lambda: [health.append(self.healthy()) or time.sleep(0.2) for _ in iter(stop.is_set, True)], daemon=True).start()
        self.shim_log.write_text("")
        result = self.run_inventory(plan)
        stop.set()
        expect(result.returncode == 0, "inventory of the throwaway install exits 0 with every item classified")
        report = json.loads(result.stdout)
        verbs = {line.split()[0] for line in self.shim_log.read_text().splitlines() if line}
        expect(verbs <= {"inspect", "ps", "exec"}, f"only read verbs reached Docker: {sorted(verbs)}")
        execs = [line for line in self.shim_log.read_text().splitlines() if line.startswith("exec")]
        expect(all(("find" in e) or ("sh" in e) for e in execs), "every exec ran only the fixed find or read-only psql shape")
        expect(self.state() == before, "container ids, start times, restart policies and networks are unchanged")
        expect(health and all(health) and self.healthy(), "the app kept answering its health check during and after the run")
        # Content of the report.
        expect(len(report["containers"]) == 3 and sum(c["isDatabase"] for c in report["containers"]) == 1, "app, worker and database containers listed")
        roots = {r["archive"]: r for r in report["capturedRoots"]}
        expect(roots["vault"]["files"] == 1 and roots["vault"]["bytes"] == 8192 and roots["notes"]["files"] == 1,
               "captured roots carry file counts and bytes")
        expect(report["tables"]["total"] > 100 and "UNCLASSIFIED" not in report["tables"]["byDisposition"], "every table has a disposition")
        kinds = {k["queue"]: k for k in report["jobKinds"]}
        expect(sum(kinds["connectors.imap-sync"]["jobsByState"].values()) == 2 and kinds["news.refresh"]["jobsByState"].get("failed") == 1,
               "queued jobs are counted per kind and state")
        expect(all(k["disposition"] for k in report["jobKinds"]), "every job kind has a disposition")
        expect(report["database"]["accounts"] == 1 and report["ledgers"]["core"]["rows"] > 0, "account count and migration ledger counted")
        checklist = report["parityChecklist"]
        expect(len(checklist["manifestKinds"]) == 40, "checklist source lists all 40 manifest job kinds")
        uncovered = {k.get("kind") or k.get("queue") for k in checklist["needOutsideServiceNoFixture"]}
        expect({"news:news-refresh", "meetings:meetings.recording-import", "system.upgrade-check"} <= uncovered,
               "checklist source names kinds that need an outside service with no fixture")
        expect(any(u["matched"] and not u["enabled"] and u["name"] == self.unit.name for u in report["host"]["units"]),
               "a planted unit that starts the Compose project appears, not enabled")
        expect(any("project-name" in c["matched"] for c in report["host"]["cron"]), "a planted cron entry for the project appears")
        expect(any("python" in w["process"] for w in report["host"]["openFileProcesses"]),
               "a planted host process holding a file under a bind-mounted root appears")
        expect(report["host"]["notCovered"], "locations the scan could not read are listed as not covered")
        # Privacy: nothing private reaches the output.
        out = result.stdout + result.stderr
        private = [*self.secrets, "fixture@example.invalid", self.item, "attachment.bin", self.note_name, self.account]
        expect(all(p.encode() not in out for p in private), "output holds no secret, email, item text, file name or account id")

        # Negative controls on the planted unknowns, one run each, each undone before the next.
        def refuses(label, kind, bad_plan=None):
            r = self.run_inventory(bad_plan or plan, "bad-" + label)
            found = self.unclassified(r)
            expect(r.returncode != 0 and any(u["kind"] == kind for u in found), f"a planted unclassified {label} fails the run")

        refuses("mount", "mount", {**plan, "mounts": plan["mounts"][:1] + plan["mounts"][2:]})
        refuses("plan mount", "planMountNotOnSource", {**plan, "mounts": [*plan["mounts"], {"container": app, "target": "/nowhere", "disposition": "reconstructed", "reason": "x"}]})
        self.plant("CREATE SCHEMA planted; CREATE TABLE planted.unknown_table(x int);")
        refuses("table", "table")
        self.plant("DROP SCHEMA planted CASCADE;")
        self.plant("CREATE TABLE app.legacy_import(x int);")
        refuses("core-schema table", "table")
        self.plant("DROP TABLE app.legacy_import;")
        queue = "CREATE TEMP TABLE q AS SELECT * FROM pgboss.queue LIMIT 1; UPDATE q SET name = '%s'; INSERT INTO pgboss.queue SELECT * FROM q;"
        self.plant(queue % "fixture-unavailable.legacy-refresh")
        refuses("installed-module queue with no job", "jobKind")
        self.plant("DELETE FROM pgboss.queue WHERE name = 'fixture-unavailable.legacy-refresh';")
        self.plant("CREATE TEMP TABLE q AS SELECT * FROM pgboss.queue LIMIT 1; UPDATE q SET name = 'planted.unknown-queue'; INSERT INTO pgboss.queue SELECT * FROM q;")
        refuses("job kind", "jobKind")
        self.plant("DELETE FROM pgboss.queue WHERE name = 'planted.unknown-queue';")
        self.plant("CREATE ROLE planted_role;")
        refuses("role", "role")
        self.plant("DROP ROLE planted_role;")
        refuses("module", "module", {**plan, "moduleDispositions": []})
        sidecar = "p8-sidecar-" + uuid.uuid4().hex[:8]
        command(["docker", "run", "-d", "--name", sidecar, "--label", f"com.docker.compose.project={self.project}",
                 "--entrypoint", "sleep", "pgvector/pgvector:pg17", "600"])
        self.sidecar = sidecar
        refuses("container", "container")
        command(["docker", "rm", "-f", sidecar])
        self.sidecar = None
        again = self.run_inventory(plan)
        expect(again.returncode == 0, "the same plan passes again once the planted unknowns are removed")

    def close(self):
        if self.writer:
            self.writer.kill()
        if self.sidecar:
            command(["docker", "rm", "-f", self.sidecar], check=False)
        self.unit.unlink(missing_ok=True)
        super().close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    if sys.platform != "linux":
        raise RuntimeError("Docker inventory proof is Linux only")
    if not args.no_build:
        build()
    scratch = Path(tempfile.mkdtemp(prefix="phase8-inventory-", dir=os.environ.get("PHASE7_DOCKER_SCRATCH")))
    scratch.chmod(0o755)
    stack = Inventory(scratch)
    try:
        stack.prove()
    finally:
        stack.close()
    print("phase8_inventory: PASS; throwaway containers, volumes, reserved port and new images cleaned", flush=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"phase8_inventory: FAIL: {error}", file=sys.stderr)
        sys.exit(1)
