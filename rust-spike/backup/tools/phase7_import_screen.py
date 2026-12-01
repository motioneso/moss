#!/usr/bin/env python3
"""phase7_import_screen: Playwright through the real desktop Move from Docker screen.

A throwaway published Docker stack exports generated data and stays fenced while the
browser checks, moves and activates it. No intercepted responses, no user archives.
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
from phase7_docker_export import Stack, command  # noqa: E402
from phase7_docker_import import binary  # noqa: E402


def build_screen():
    restore_build()
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path",
                    str(REPO / "rust-spike/shell/Cargo.toml"), "-p", "moss-app",
                    "--example", "import-dev"], check=True)


class ScreenRunner(RestoreRunner):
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
            expect(result.returncode == 0 and bool(words), "throwaway Docker source exports for the screen proof")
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
                [self.bin / f"examples/import-dev{EXE}", self.data, self.install, app_port, trace],
                self.target_env, self.scratch / "import-dev.log")
            wait_http(f"https://127.0.0.1:{app_port}", dev)
            config = {"origin": f"https://127.0.0.1:{app_port}", "data": str(self.data),
                      "trace": str(trace), "archive": str(archive), "damaged": str(damaged),
                      "newer": str(newer), "words": words, "proof": str(Path(self.args.proof).resolve())}
            result = subprocess.run(["node", str(REPO / "rust-spike/backup/tools/import-browser.mjs")],
                                    input=json.dumps(config), text=True, stderr=subprocess.PIPE, timeout=1800)
            if result.returncode:
                print(result.stderr[-5000:], file=sys.stderr)
                fail("real Move from Docker browser journey")
            print("phase7_import_screen PASS", flush=True)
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
