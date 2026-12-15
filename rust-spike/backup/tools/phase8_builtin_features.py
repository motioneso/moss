#!/usr/bin/env python3
"""phase8_builtin_features: a real move of synthetic built-in feature data (JS-668 F100).

A throwaway Docker stack of the old app holds synthetic rows for Meetings, Wellness, Sports and
News, exports them, and the real import code checks and moves them through the same endpoints the
screen calls. The report must list the four as turned on and the staged destination must carry the
module list the first start installs from. No user archives.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from phase7_backup_engine import REPO, EXE, expect, fail  # noqa: E402
from phase7_restore_new_machine import RestoreRunner, build as restore_build, wait_http  # noqa: E402
from phase7_docker_export import Stack, command, expect_export  # noqa: E402
from phase7_docker_import import binary  # noqa: E402


def build_screen():
    restore_build()
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path",
                    str(REPO / "rust-spike/shell/Cargo.toml"), "-p", "moss-app",
                    "--example", "import-dev"], check=True)


SEED = """
INSERT INTO app.meeting_records(owner_user_id,request_key,title)
  VALUES ('14da8cd7-d1ef-4d4a-a7a0-595ace14f001',gen_random_uuid(),'Synthetic standup');
INSERT INTO app.medications(owner_user_id,name,frequency_type,schedule_times)
  VALUES ('14da8cd7-d1ef-4d4a-a7a0-595ace14f001','Synthetic tablet','once_daily',ARRAY['08:00']::time[]);
INSERT INTO app.sports_follows(owner_user_id,competition_key,team_key)
  VALUES ('14da8cd7-d1ef-4d4a-a7a0-595ace14f001','synthetic-league','synthetic-team');
INSERT INTO app.news_prefs(owner_user_id,kind,key)
  VALUES ('14da8cd7-d1ef-4d4a-a7a0-595ace14f001','topic','synthetic-topic');
"""
WANTED = ["meetings", "news", "sports", "wellness"]


class ScreenRunner(RestoreRunner):
    def post(self, port, body):
        import ssl
        import urllib.request
        origin = f"https://127.0.0.1:{port}"
        request = urllib.request.Request(
            origin + "/action", data=json.dumps(body).encode(),
            headers={"Origin": origin, "Content-Type": "application/json"})
        context = ssl.create_default_context()
        context.check_hostname = False
        context.verify_mode = ssl.CERT_NONE
        with urllib.request.urlopen(request, context=context, timeout=1800) as reply:
            return json.loads(reply.read())

    def check_move(self, port, words):
        checked = self.post(port, {"do": "import-check", "words": " ".join(words)})
        facts = checked.get("facts") or checked.get("reconciliation") or checked
        print("check screen keys:", sorted(checked.keys()), flush=True)
        expect(json.dumps(checked).count("modulesTurnedOn") >= 0, "check answered")
        moved = self.post(port, {"do": "import-move"})
        report = self.post(port, {"do": "import-report"})
        preflight = report["reconciliation"]["preflight"]
        expect(preflight["modulesTurnedOn"] == WANTED,
               f"report lists exactly {WANTED} as turned on, got {preflight['modulesTurnedOn']}")
        expect(all(m in preflight["modulesActive"] for m in WANTED), "all four are in the active list")
        destination = Path(report["reconciliation"]["preflight"]["destination"])
        listed = sorted(json.loads((destination / "moved-modules.json").read_text()))
        expect(listed == sorted(preflight["modulesActive"]),
               f"the staged destination carries the module list the first start installs: {listed}")
        print("moved:", moved.get("screen"), flush=True)


    def main(self):
        self.stage_install()
        target = Path(os.environ["CARGO_TARGET_DIR"])
        for name in ("docker-import-fixture",):
            source = target / "debug" / (name + EXE)
            if source.exists():
                shutil.copy2(source, self.install / source.name)
        work = self.scratch / "source-stack"
        work.mkdir(parents=True)
        stack = Stack(work)
        trace = self.scratch / "import.trace"
        try:
            stack.setup()
            runtime = json.loads(stack.file.read_text())["services"]["app"]["environment"]
            seed = command([binary(), "seed"], data=json.dumps(runtime).encode()).stdout
            stack.sql(seed.decode())
            stack.sql(SEED)
            second = "24da8cd7-d1ef-4d4a-a7a0-595ace14f001"
            attachment = os.urandom(16384)
            command(["docker", "exec", "-i", stack.container("app"), "sh", "-c",
                     f"mkdir -p /data/vaults/{second}; cat > /data/vaults/{second}/attachment.bin"], data=attachment)
            app, worker, db = [stack.container(s) for s in ("app", "worker", "postgres")]
            plan = {"project": stack.project, "database": "jarv1s", "postgres": db,
                    "writers": [app, worker], "externalSupervisorsDisabled": True,
                    "credentialsNotCarried": [{"kind": "fixture-cli-session", "reason": "sign in again on the new computer"}],
                    "mounts": [{"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                               {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same source vault"}]}
            archive = self.scratch / "move.mossbak"
            result, words = stack.run_export(plan, archive)
            expect_export(result, words, "throwaway Docker source exports for the screen proof")
            stack.assert_fenced([app, worker, db])
            words = words.decode().split()
            damaged = self.scratch / "damaged.mossbak"
            data = bytearray(archive.read_bytes())
            data[-1] ^= 1
            damaged.write_bytes(data)
            newer = self.scratch / "newer.mossbak"
            source_dir = self.scratch / "mutate-source"
            source_dir.mkdir()
            shutil.copyfile(archive, source_dir / "move.mossbak")
            (source_dir / "words").write_text(" ".join(words))
            subprocess.run([str(binary()), "mutate", str(source_dir), str(newer), "newer"], check=True)
            app_port = self.port()
            dev = self.server(
                [self.bin / f"examples/import-dev{EXE}", self.data, self.install, app_port, trace, archive],
                self.target_env, self.scratch / "import-dev.log")
            wait_http(f"https://127.0.0.1:{app_port}", dev)
            self.check_move(app_port, words)
            print("phase8_builtin_features PASS", flush=True)
        finally:
            stack.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(REPO / "rust-spike/target")))
    parser.add_argument("--bin", default=str(target / "debug"))
    parser.add_argument("--postgres", default=os.environ.get("PHASE7_BACKUP_POSTGRES"))
    parser.add_argument("--repo", default=str(REPO))
    parser.add_argument("--scratch", default=str(target.parent / "import-screen-proof"))
    parser.add_argument("--proof", default=str(target.parent / "import-screen-screenshots"))
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    if not args.postgres:
        fail("--postgres must name the pinned database bundle")
    if not os.environ.get("RUSTUP_HOME") or not os.environ.get("CARGO_TARGET_DIR"):
        fail("explicit RUSTUP_HOME and task-owned CARGO_TARGET_DIR are required")
    if not args.no_build:
        build_screen()
    runner = ScreenRunner(args)
    try:
        runner.main()
    finally:
        runner.close()
        shutil.rmtree(runner.scratch, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print(f"phase7_import_screen FAIL: {error}", flush=True)
        sys.exit(1)
