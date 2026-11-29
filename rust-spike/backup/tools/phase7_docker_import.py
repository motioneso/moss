#!/usr/bin/env python3
"""Focused Docker import backend gate. Fixtures contain generated test values only."""
import os
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]


def build():
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path",
                    str(REPO / "rust-spike/Cargo.toml"), "-p", "moss-backup", "--bins"], check=True)


if __name__ == "__main__":
    raise SystemExit(subprocess.call(["cargo", "+1.95.0", "test", "--locked", "--manifest-path",
                                     str(REPO / "rust-spike/Cargo.toml"), "-p", "moss-backup", "--lib",
                                     "import::tests", "--", "--test-threads=1"]))
