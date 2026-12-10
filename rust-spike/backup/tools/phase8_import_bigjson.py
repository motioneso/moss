#!/usr/bin/env python3
"""phase8_import_bigjson: a 69 MiB-class JSON note through the real Move from Docker screen.

One throwaway published Docker stack with generated notes, one of them a JSON file over the
16 MiB read-whole limit. Export, Check, Move and Activate through the browser; every file must
arrive under its original name with the same sha256. No intercepted responses, no real data.

Run it on a Docker host with no other containers (see phase8_import_names.py).
"""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import phase7_docker_export as p7  # noqa: E402
from phase7_backup_engine import REPO, EXE, expect, fail  # noqa: E402
from phase7_restore_new_machine import wait_http  # noqa: E402
from phase7_docker_export import Stack, command  # noqa: E402
from phase8_import_names import (  # noqa: E402
    NamesRunner, OWNER, build_screen, plan_for, seeded, write_notes,
)

BIG_BYTES = 69 * 1024 * 1024


def big_json():
    """Note-like records, no credentials, until the text passes BIG_BYTES."""
    parts = ["["]
    size, n = 1, 0
    while size < BIG_BYTES:
        record = json.dumps({"id": n, "title": f"note {n}", "tags": ["a", "b", {"deep": [1, 2, {"x": None}]}],
                             "body": "lorem ipsum dolor sit amet " * 30})
        piece = ("," if n else "") + record
        parts.append(piece)
        size += len(piece)
        n += 1
    parts.append("]")
    return "".join(parts)


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


class BigJsonRunner(NamesRunner):
    def main(self):
        self.stage_install()
        new_target = p7.TARGET
        target = Path(os.environ["CARGO_TARGET_DIR"])
        shutil.copy2(target / "debug" / ("docker-import-fixture" + EXE), self.install / ("docker-import-fixture" + EXE))
        trace = self.scratch / "import.trace"
        notes = {"data/big.json": big_json(), "data/small.json": '{"ok": true}\n', "plain.md": "a normal note\n"}
        expect(len(notes["data/big.json"]) > 16 * 1024 * 1024, "the JSON note is over the 16 MiB limit")
        port = self.port()
        dev = self.server([self.bin / f"examples/import-dev{EXE}", self.data, self.install, port, trace],
                          self.target_env, self.scratch / "import-dev.log")
        wait_http(f"https://127.0.0.1:{port}", dev)
        common = {"origin": f"https://127.0.0.1:{port}", "data": str(self.data), "trace": str(trace), "owner": OWNER,
                  "proof": str(Path(self.args.proof).resolve())}
        work = self.scratch / "stack-big"
        work.mkdir()
        stack = Stack(work)
        try:
            seeded(stack)
            write_notes(stack, notes)
            archive = self.scratch / "bigjson.mossbak"
            result, words = stack.run_export(plan_for(stack), archive)
            expect(result.returncode == 0 and bool(words), "exporter accepts the large JSON note")
            beside = self.data / archive.with_suffix(".fence.json").name
            shutil.copy2(archive.with_suffix(".fence.json"), beside)
            self.browse({**common, "mode": "import", "archive": str(archive), "words": words.decode().split(),
                         "files": {n: sha(t) for n, t in notes.items()}})
            print("phase8_import_bigjson PASS", flush=True)
        finally:
            stack.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(REPO / "rust-spike/target")))
    parser.add_argument("--bin", default=str(target / "debug"))
    parser.add_argument("--postgres", default=os.environ.get("PHASE7_BACKUP_POSTGRES"))
    parser.add_argument("--repo", default=str(REPO))
    parser.add_argument("--scratch", default=str(target.parent / "import-bigjson-proof"))
    parser.add_argument("--proof", default=str(target.parent / "import-bigjson-screenshots"))
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    if not args.postgres:
        fail("--postgres must name the pinned database bundle")
    if not os.environ.get("RUSTUP_HOME") or not os.environ.get("CARGO_TARGET_DIR"):
        fail("explicit RUSTUP_HOME and task-owned CARGO_TARGET_DIR are required")
    if not args.no_build:
        build_screen()
    runner = BigJsonRunner(args)
    try:
        runner.main()
    finally:
        runner.close()
        shutil.rmtree(runner.scratch, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print(f"phase8_import_bigjson FAIL: {error}", flush=True)
        sys.exit(1)
