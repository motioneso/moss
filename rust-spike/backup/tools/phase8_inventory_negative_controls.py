#!/usr/bin/env python3
"""Negative controls for phase8_inventory: break the inventory on purpose and require the proof to fail.

Control 1 turns the unclassified-item flag into a no-op, so planted unknowns pass silently.
Control 2 makes the inventory run a Docker `update` outside its allowlist, so the verb log and the
before/after container comparison must catch it. The source is restored in finally; no bypass switch ships.
"""
import os
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
SRC = REPO / "rust-spike/backup/src/inventory.rs"
RUNNER = Path(__file__).resolve().parent / "phase8_inventory.py"
BUILD = ["cargo", "+1.95.0", "build", "--locked", "--manifest-path", str(REPO / "rust-spike/Cargo.toml"),
         "-p", "moss-backup", "--bin", "moss-docker-export"]
ENV = {**os.environ, "CARGO_BUILD_JOBS": "3", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "0"}

CONTROLS = [
    ("flag does nothing",
     "        self.unclassified.push(json!({\"kind\":kind,\"name\":name}));",
     "        let _ = (kind, name);",
     "a planted unclassified mount fails the run"),
    ("inventory changes a container",
     "        let bytes = self.run(&[\"inspect\", \"--type\", \"container\", id])?;",
     "        let _ = Self::command(&[\"update\", \"--restart=on-failure\", id]).output();\n"
     "        let bytes = self.run(&[\"inspect\", \"--type\", \"container\", id])?;",
     "only read verbs reached Docker"),
]


def main():
    original = SRC.read_text()
    failed = False
    try:
        for name, old, new, expected in CONTROLS:
            if original.count(old) != 1:
                raise RuntimeError(f"control '{name}' no longer matches the source")
            SRC.write_text(original.replace(old, new))
            subprocess.run(BUILD, check=True, env=ENV)
            run = subprocess.run([sys.executable, str(RUNNER), "--no-build"], capture_output=True, text=True)
            output = run.stdout + run.stderr
            caught = run.returncode != 0 and expected in output.splitlines()[-1] if output.strip() else False
            print(f"{'ok' if caught else 'NOT CAUGHT'}: control '{name}' makes the proof fail (exit {run.returncode}); last line: {output.strip().splitlines()[-1][:160] if output.strip() else ''}", flush=True)
            failed |= not caught
    finally:
        SRC.write_text(original)
        subprocess.run(BUILD, check=True, env=ENV)
    if failed:
        sys.exit(1)
    print("phase8_inventory_negative_controls: PASS; source restored and rebuilt", flush=True)


if __name__ == "__main__":
    main()
