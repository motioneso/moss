#!/usr/bin/env python3
"""phase8_import_names: Unicode note names through the real Move from Docker screen.

Three throwaway published Docker stacks with generated data:
  A. a case-only name clash. The exporter refuses before stopping anything and the app still answers.
  B. accented, emoji and symbol names. Export, Check, Move and Activate through the browser; every
     file must arrive under its original name with the same sha256.
  C. an archive from the OLD exporter (main, no name check) holding a clash. The screen lists the
     files and the reason, and `start-old-app` then brings the stopped app back.
No intercepted responses.

Run it on a Docker host with no other containers. The one-writer check refuses a source while any
other container on the host mounts a parent of the source volume, so B and C stop at the export on a
busy box (A still passes, because it refuses before that check).
"""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import phase7_docker_export as p7  # noqa: E402
from phase7_backup_engine import REPO, EXE, expect, fail  # noqa: E402
from phase7_restore_new_machine import RestoreRunner, build as restore_build, wait_http  # noqa: E402
from phase7_docker_export import Stack, command  # noqa: E402
from phase7_docker_import import binary, build as import_build  # noqa: E402

OWNER = "14da8cd7-d1ef-4d4a-a7a0-595ace14f001"
NOTES = {
    "café.md": "accented\n",
    "日本語/メモ.md": "japanese folder and name\n",
    "🌱 plans & notes.md": "emoji and symbols\n",
    "Ångström — v2 (draft).md": "dash and parentheses\n",
}
CLASH = {"Note.md": "capital\n", "note.md": "lower\n"}


_command = p7.command


def command_local_images(args, **kwargs):
    """Skip `docker pull` for an image already on this computer (a locally built tag is not published)."""
    if list(map(str, args[:2])) == ["docker", "pull"]:
        have = _command(["docker", "image", "inspect", args[2]], check=False)
        if have.returncode == 0:
            return have
    return _command(args, **kwargs)


p7.command = command_local_images


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def build_screen():
    restore_build()
    import_build()
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path",
                    str(REPO / "rust-spike/shell/Cargo.toml"), "-p", "moss-app",
                    "--example", "import-dev"], check=True)


def alive(port):
    try:
        urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=10)
        return True
    except urllib.error.HTTPError:
        return True
    except OSError:
        return False


def seeded(stack):
    stack.setup()
    runtime = json.loads(stack.file.read_text())["services"]["app"]["environment"]
    stack.sql(command([binary(), "seed"], data=json.dumps(runtime).encode()).stdout.decode())


def write_notes(stack, notes):
    app = stack.container("app")
    for name, text in notes.items():
        command(["docker", "exec", "-i", app, "sh", "-c",
                 'mkdir -p "$(dirname "$1")" && cat > "$1"', "_", f"/data/vaults/{OWNER}/{name}"],
                data=text.encode())


def plan_for(stack):
    app, worker, db = [stack.container(s) for s in ("app", "worker", "postgres")]
    return {"project": stack.project, "database": "jarv1s", "postgres": db,
            "writers": [app, worker], "externalSupervisorsDisabled": True,
            "credentialsNotCarried": [{"kind": "fixture-cli-session", "reason": "sign in again on the new computer"}],
            "mounts": [{"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                       {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same source vault"}]}


class NamesRunner(RestoreRunner):
    def browse(self, config):
        result = subprocess.run(["node", str(REPO / "rust-spike/backup/tools/phase8-import-names-browser.mjs")],
                                input=json.dumps(config), text=True, stderr=subprocess.PIPE, timeout=1800)
        if result.returncode:
            print(result.stderr[-5000:], file=sys.stderr)
            fail("real Move from Docker browser journey")

    def main(self):
        self.stage_install()
        new_target = p7.TARGET
        target = Path(os.environ["CARGO_TARGET_DIR"])
        shutil.copy2(target / "debug" / ("docker-import-fixture" + EXE), self.install / ("docker-import-fixture" + EXE))
        old_target = Path(self.args.old_target)
        trace = self.scratch / "import.trace"
        common = {"origin": None, "data": str(self.data), "trace": str(trace), "owner": OWNER,
                  "proof": str(Path(self.args.proof).resolve())}

        # A. refused before the stop
        work = self.scratch / "stack-a"
        work.mkdir()
        stack = Stack(work)
        try:
            seeded(stack)
            write_notes(stack, {"Café.md": "one\n", "café.md": "two\n"})
            result, words = stack.run_export(plan_for(stack), self.scratch / "a.mossbak")
            message = (result.stdout or b"").decode()
            expect(result.returncode != 0 and not words, "exporter refuses a case-only name clash")
            expect("The old app was not stopped" in message and "Café.md" in message and "café.md" in message,
                   "the refusal names both files and says the old app was not stopped")
            expect(alive(stack.port), "the old app still answers after the refusal")
        finally:
            stack.close()

        # The screen server serves B and C.
        port = self.port()
        dev = self.server([self.bin / f"examples/import-dev{EXE}", self.data, self.install, port, trace],
                          self.target_env, self.scratch / "import-dev.log")
        wait_http(f"https://127.0.0.1:{port}", dev)
        common["origin"] = f"https://127.0.0.1:{port}"

        # B. Unicode names all the way through
        work = self.scratch / "stack-b"
        work.mkdir()
        stack = Stack(work)
        try:
            seeded(stack)
            write_notes(stack, NOTES)
            archive = self.scratch / "unicode.mossbak"
            result, words = stack.run_export(plan_for(stack), archive)
            expect(result.returncode == 0 and bool(words), "exporter accepts accented, emoji and symbol names")
            # The test screen keeps its own copy of the chosen file in the data folder. The desktop
            # picker uses the file where it is, so put the receipt beside that copy to match.
            beside = self.data / archive.with_suffix(".fence.json").name
            shutil.copy2(archive.with_suffix(".fence.json"), beside)
            self.browse({**common, "mode": "import", "archive": str(archive), "words": words.decode().split(),
                         "files": {n: sha(t) for n, t in NOTES.items()}})
            # Activation marked the receipt beside the archive, so the old app cannot restart over the moved data.
            taken = command([new_target / "debug/moss-docker-export", "start-old-app", beside,
                             "--nothing-imported"], check=False)
            expect(taken.returncode != 0 and b"start_data_taken" in taken.stdout,
                   "start-old-app refuses once the move has taken the data")
            expect(not alive(stack.port), "the old app stays stopped after that refusal")
            print("phase8_import_names PASS", flush=True)
        finally:
            stack.close()

        # C. old exporter archive with a clash: screen refusal, then start the old app again.
        # B used up its destination, so C gets a fresh screen server, data folder and trace.
        dev.terminate()
        dev.wait(timeout=60)
        self.data = self.scratch / "target-data-c"
        trace = self.scratch / "import-c.trace"
        port = self.port()
        dev = self.server([self.bin / f"examples/import-dev{EXE}", self.data, self.install, port, trace],
                          self.target_env, self.scratch / "import-dev-c.log")
        wait_http(f"https://127.0.0.1:{port}", dev)
        common = {**common, "origin": f"https://127.0.0.1:{port}", "data": str(self.data), "trace": str(trace)}
        work = self.scratch / "stack-c"
        work.mkdir()
        stack = Stack(work)
        try:
            seeded(stack)
            write_notes(stack, CLASH)
            archive = self.scratch / "move.mossbak"
            p7.TARGET = old_target
            try:
                result, words = stack.run_export(plan_for(stack), archive)
            finally:
                p7.TARGET = new_target
            if result.returncode:
                print("old exporter said:", result.stdout.decode()[-600:], flush=True)
            expect(result.returncode == 0 and bool(words), "the old exporter (main) accepts the clash and stops the app")
            stack.assert_fenced([stack.container(s) for s in ("app", "worker", "postgres")])
            expect(not alive(stack.port), "the old app is stopped")
            self.browse({**common, "mode": "refuse", "archive": str(archive), "words": words.decode().split(),
                         "expect": ["Note\\.md and .*note\\.md", "the same name"]})
            receipt = archive.with_suffix(".fence.json")
            refused = command([new_target / "debug/moss-docker-export", "start-old-app", receipt], check=False)
            expect(refused.returncode != 0, "start-old-app refuses without the --nothing-imported confirmation")
            command([new_target / "debug/moss-docker-export", "start-old-app", receipt, "--nothing-imported"])
            for _ in range(60):
                if alive(stack.port):
                    break
                subprocess.run(["sleep", "2"])
            expect(alive(stack.port), "the old app answers again after start-old-app")
        finally:
            stack.close()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(REPO / "rust-spike/target")))
    parser.add_argument("--bin", default=str(target / "debug"))
    parser.add_argument("--postgres", default=os.environ.get("PHASE7_BACKUP_POSTGRES"))
    parser.add_argument("--repo", default=str(REPO))
    parser.add_argument("--scratch", default=str(target.parent / "import-names-proof"))
    parser.add_argument("--proof", default=str(target.parent / "import-names-screenshots"))
    parser.add_argument("--old-target", required=True, help="CARGO_TARGET_DIR holding moss-docker-export built from main")
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    if not args.postgres:
        fail("--postgres must name the pinned database bundle")
    if not os.environ.get("RUSTUP_HOME") or not os.environ.get("CARGO_TARGET_DIR"):
        fail("explicit RUSTUP_HOME and task-owned CARGO_TARGET_DIR are required")
    if not args.no_build:
        build_screen()
    runner = NamesRunner(args)
    try:
        runner.main()
    finally:
        runner.close()
        shutil.rmtree(runner.scratch, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print(f"phase8_import_names FAIL: {error}", flush=True)
        sys.exit(1)
