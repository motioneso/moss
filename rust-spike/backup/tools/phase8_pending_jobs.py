#!/usr/bin/env python3
"""phase8_pending_jobs: old queue rows become import records, never double runs.

Uses the phase 7 throwaway published-image stack. Plants jobs and schedules in its old queue,
copies the database to a scratch restore, runs the importer's mapping twice, releases the ready
records to the real Rust queue and runs the real queue worker. All data is synthetic.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from phase7_docker_export import REPO, TARGET, Stack, command, expect  # noqa: E402

MAP = TARGET / "debug/pending-jobs-fixture"
PLATFORM_TARGET = Path(os.environ.get("PLATFORM_CARGO_TARGET_DIR", REPO / "rust-spike/platform/target"))
RELEASE = PLATFORM_TARGET / "debug/examples/pending_jobs_fixture"
INSTALLATION = "docker-project:phase8-pending-proof"
JOBS_SQL = sorted((REPO / "rust-spike/platform/jobs/sql").glob("[0-9][0-9][0-9][0-9]_*.sql"))
SECRET = "planted-secret-" + uuid.uuid4().hex
PASSWORD = "scratch-" + uuid.uuid4().hex

ENV = {**os.environ, "CARGO_BUILD_JOBS": "4", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "0"}


def build():
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path", str(REPO / "rust-spike/Cargo.toml"),
                    "-p", "moss-backup", "--bin", "pending-jobs-fixture"], check=True, env=ENV)
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path", str(REPO / "rust-spike/platform/Cargo.toml"),
                    "-p", "moss-platform-jobs", "--example", "pending_jobs_fixture"], check=True,
                   env={**ENV, "CARGO_TARGET_DIR": str(PLATFORM_TARGET)})


class Proof:
    def __init__(self, stack):
        self.stack = stack
        self.db = "restored_" + uuid.uuid4().hex[:8]
        self.account = stack.account
        self.ids = {}

    # ----- helpers -----
    def psql(self, database, sql, check=True):
        result = command(["docker", "exec", "-i", self.stack.container("postgres"), "psql", "-XAt", "-v", "ON_ERROR_STOP=1",
                          "-U", "postgres", "-d", database], data=sql.encode(), check=check)
        return result.stdout.decode().strip()

    def url(self, user, password):
        ip = command(["docker", "inspect", "-f", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}",
                      self.stack.container("postgres")]).stdout.decode().strip()
        return f"host={ip} user={user} password={password} dbname={self.db}"

    def plant(self):
        s = self.stack
        s.compose("stop", "app", "worker")
        actor = f"'{{\"actorUserId\":\"{self.account}\"}}'"
        rows = {  # label: (queue, state, extras)
            "pending_idempotent": ("notes.sync", "created", ""),
            "in_flight_non_idempotent": ("finance.sync-run", "active", ", retry_count=1, started_on=now()"),
            "unstarted_non_idempotent": ("finance.connect-poll", "created", ""),
            "retry_non_idempotent": ("briefings-run", "retry", ", retry_count=1"),
            "receipt_pending": ("news.refresh", "created", ", singleton_key='slot-1', start_after='2026-12-01 10:00+00'"),
            "receipt_completed": ("news.refresh", "completed", ", singleton_key='slot-1', start_after='2026-12-01 10:00+00', completed_on=now()"),
            "reused_key_pending": ("finance.connect-poll", "created", ", singleton_key='manual-1', start_after='2026-12-02 10:00+00'"),
            "reused_key_completed": ("finance.connect-poll", "completed", ", singleton_key='manual-1', start_after='2026-11-25 10:00+00', completed_on=now()"),
            "secret_in_history": ("notes.sync", "failed", ""),
            "completed_plain": ("tasks-deferred-status", "completed", ", completed_on=now()"),
            "failed": ("notes.sync", "failed", ""),
            "no_rust_kind": ("chat.notify-reminder", "created", ""),
            "unknown_kind": ("planted.unknown-queue", "created", ""),
        }
        names = sorted({queue for queue, _, _ in rows.values()})
        copies = "".join(
            f"INSERT INTO pgboss.queue SELECT (jsonb_populate_record(null::pgboss.queue, to_jsonb(q) || "
            f"jsonb_build_object('name', '{n}'))).* FROM q ON CONFLICT DO NOTHING;" for n in names)
        s.sql("CREATE TEMP TABLE q AS SELECT * FROM pgboss.queue WHERE NOT partition LIMIT 1;" + copies)
        statements = []
        for label, (queue, state, extras) in rows.items():
            job = str(uuid.uuid4())
            self.ids[label] = job
            statements.append(f"INSERT INTO pgboss.job(id, name, data, state) VALUES ('{job}', '{queue}', {actor}, '{state}');"
                              + (f"UPDATE pgboss.job SET id=id{extras} WHERE id='{job}';" if extras else ""))
        statements.append(f"UPDATE pgboss.job SET data = data || '{{\"token\":\"{SECRET}\"}}' WHERE id='{self.ids['secret_in_history']}';")
        planted = command(["docker", "exec", "-i", s.container("postgres"), "psql", "-XAt", "-v", "ON_ERROR_STOP=1",
                           "-U", "postgres", "-d", "jarv1s"], data="\n".join(statements).encode(), check=False)
        if planted.returncode:  # planted rows hold no secrets, so the diagnostic is safe to show
            raise RuntimeError("planting jobs failed: " + planted.stderr.decode()[:600])
        s.sql("INSERT INTO pgboss.schedule(name, key, cron, timezone, data) VALUES "
              f"('notes.sync', '', '*/30 * * * *', 'Europe/London', {actor}),"
              f"('planted.unknown-queue', '', '0 * * * *', 'UTC', {actor});")

    def restore(self):
        self.psql("postgres", f"CREATE DATABASE {self.db}")
        dump = command(["docker", "exec", self.stack.container("postgres"), "pg_dump", "-U", "postgres", "-d", "jarv1s"]).stdout
        self.psql(self.db, dump.decode())
        for migration in JOBS_SQL:
            self.psql(self.db, migration.read_text())
        self.psql(self.db, f"ALTER ROLE jarvis_app_runtime LOGIN PASSWORD '{PASSWORD}'; ALTER ROLE jarvis_worker_runtime LOGIN PASSWORD '{PASSWORD}';")

    def ledger_digest(self):
        return self.psql(self.db, "SELECT md5(string_agg(to_jsonb(j)::text, ',' ORDER BY id)) FROM pgboss.job j")

    def run_map(self):
        env = {**os.environ, "FIXTURE_ADMIN_URL": self.url("postgres", self.stack.secrets[0])}
        result = command([MAP, INSTALLATION], env=env, check=False)
        return result

    def kinds(self):
        return ",".join(sorted({row for row in self.psql(self.db, "SELECT DISTINCT rust_kind FROM moss_import.pending_jobs WHERE rust_kind IS NOT NULL "
                                                              "UNION SELECT DISTINCT rust_kind FROM moss_import.schedules WHERE rust_kind IS NOT NULL").splitlines() if row}))

    def fixture_env(self):
        return {**os.environ, "FIXTURE_KINDS": self.kinds(),
                "FIXTURE_ADMIN_URL": self.url("postgres", self.stack.secrets[0]),
                "FIXTURE_APP_URL": self.url("jarvis_app_runtime", PASSWORD),
                "FIXTURE_WORKER_URL": self.url("jarvis_worker_runtime", PASSWORD)}

    def disposition(self, label):
        return self.psql(self.db, f"SELECT disposition FROM moss_import.pending_jobs WHERE source_job_id='{self.ids[label]}'")

    # ----- the proof -----
    def run(self):
        self.plant()
        self.restore()
        total = int(self.psql(self.db, "SELECT count(*) FROM pgboss.job"))
        digest = self.ledger_digest()
        first = self.run_map()
        expect(first.returncode == 0, "the importer maps the old queue rows")
        report = json.loads(first.stdout)
        records = int(self.psql(self.db, "SELECT count(*) FROM moss_import.pending_jobs"))
        expect(report["jobs"]["total"] == total == records, f"every source job has exactly one import record ({total} of {total})")
        expect(self.ledger_digest() == digest, "the old queue rows are unchanged by the mapping")
        expected = {"pending_idempotent": "ready-on-activation", "unstarted_non_idempotent": "ready-on-activation",
                    "in_flight_non_idempotent": "needs-reconciliation", "retry_non_idempotent": "needs-reconciliation",
                    "receipt_pending": "suppressed", "receipt_completed": "suppressed", "completed_plain": "suppressed",
                    "failed": "visible-history", "reused_key_pending": "ready-on-activation", "reused_key_completed": "suppressed", "secret_in_history": "visible-history", "no_rust_kind": "visible-history", "unknown_kind": "visible-history"}
        for label, want in expected.items():
            got = self.disposition(label)
            expect(got == want, f"{label} lands as {want}")
        kept = self.psql(self.db, "SELECT count(*) FROM moss_import.pending_jobs WHERE disposition <> 'ready-on-activation' AND params::text <> 'null'")
        expect(kept == "0" and SECRET not in self.psql(self.db, "SELECT params::text FROM moss_import.pending_jobs UNION ALL SELECT params::text FROM moss_import.schedules")
               and SECRET not in first.stdout.decode(), "only jobs that will run keep a payload; a planted secret in a history row is stored nowhere")
        source_schedules = int(self.psql(self.db, "SELECT count(*) FROM pgboss.schedule"))
        by = report["schedules"]["byDisposition"]
        expect(report["schedules"]["total"] == source_schedules == sum(by.values()),
               f"every source schedule has exactly one import record ({source_schedules} of {source_schedules})")
        expect(by.get("ready-on-activation") == 1, "the planted known-kind schedule is kept ready, timezone preserved")
        expect(self.psql(self.db, "SELECT timezone FROM moss_import.schedules WHERE source_name='notes.sync' AND disposition='ready-on-activation'") == "Europe/London", "schedule timezone is preserved")
        expect(self.psql(self.db, "SELECT disposition FROM moss_import.schedules WHERE source_name='planted.unknown-queue'") == "visible-history", "the unknown-kind schedule stays visible history")
        expect(self.account not in first.stdout.decode(), "the report carries counts only, no owner ids or payloads")
        expect(sum(n["jobs"] for n in report["needsReconciliation"]) == 2, "the report lists the two jobs that need a decision")
        second = self.run_map()
        expect(second.returncode == 0, "a second import adds no duplicate record")
        again = json.loads(second.stdout)
        expect(again["jobs"]["newRecords"] == 0 and again["jobs"]["alreadyRecorded"] == total
               and int(self.psql(self.db, "SELECT count(*) FROM moss_import.pending_jobs")) == records,
               "a second import adds no duplicate record")
        expect(int(self.psql(self.db, "SELECT count(*) FROM moss_queue.jobs")) == 0, "nothing is claimable before activation")
        ready = int(self.psql(self.db, "SELECT count(*) FROM moss_import.pending_jobs WHERE disposition='ready-on-activation'"))
        env = self.fixture_env()
        released = json.loads(command([RELEASE, "release"], env=env).stdout)
        expect(released["enqueued"] == ready == 3 and released["schedules"] == 1, "activation releases exactly the ready jobs and schedule")
        self.psql(self.db, "UPDATE moss_import.pending_jobs SET released_job_id = NULL")
        again = json.loads(command([RELEASE, "release"], env=env).stdout)
        expect(again["enqueued"] == 0 and again["alreadyReleased"] == ready
               and int(self.psql(self.db, "SELECT count(*) FROM moss_queue.jobs")) == ready, "releasing again adds no duplicate job")
        worked = json.loads(command([RELEASE, "work"], env=env).stdout)
        expect(worked["runs"] == ready and sorted(worked["kinds"]) == ["finance.finance-connect-poll", "finance.finance-connect-poll", "notes.notes-sync"], "the real worker ran each ready job exactly once and nothing else")
        attempts = self.psql(self.db, "SELECT queue||':'||attempts||':'||state FROM moss_queue.jobs ORDER BY queue")
        expect(attempts.splitlines() == ["finance.finance-connect-poll:1:completed", "finance.finance-connect-poll:1:completed", "notes.notes-sync:1:completed"],
               "each released job shows one start and completed")
        expect(json.loads(command([RELEASE, "work"], env=env).stdout)["runs"] == 0, "a second worker pass runs nothing")
        expect(self.psql(self.db, "SELECT count(*) FROM moss_queue.jobs WHERE queue LIKE 'briefings%' OR queue LIKE 'chat%' OR queue LIKE 'planted%'") == "0",
               "in-flight, receipt-suppressed, history and unknown jobs never reached the queue")
        return report


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--scratch", type=Path)
    args = parser.parse_args()
    if not args.no_build:
        build()
    scratch = Path(tempfile.mkdtemp(dir=args.scratch)) if args.scratch else Path(tempfile.mkdtemp())
    stack = Stack(scratch)
    try:
        stack.setup()
        Proof(stack).run()
    finally:
        stack.close()
    print("phase8_pending_jobs: passed")


if __name__ == "__main__":
    main()
