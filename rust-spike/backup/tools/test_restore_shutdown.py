"""Restore control cases must stop their server before removing its install."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

from phase7_restore_new_machine import RestoreRunner


class RestoreShutdownTests(unittest.TestCase):
    def test_shutdown_signals_the_recorded_process_and_waits(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            child = subprocess.Popen([sys.executable, "-c", """
import json, os, pathlib, sys, time
root = pathlib.Path(sys.argv[1])
record = root / 'running.json'
record.write_text(json.dumps({'pid': os.getpid()}))
request = root / 'stop-request'
while not request.exists():
    time.sleep(0.01)
assert request.read_text() == str(os.getpid())
record.unlink()
# A removed record alone does not mean Windows released the executable.
time.sleep(0.3)
""", folder])
            try:
                deadline = time.monotonic() + 10
                while not (root / "running.json").exists():
                    if time.monotonic() > deadline or child.poll() is not None:
                        self.fail("shutdown fixture did not start")
                    time.sleep(0.01)
                # Wait for the complete record rather than observing its creation mid-write.
                while True:
                    try:
                        json.loads((root / "running.json").read_text())
                        break
                    except json.JSONDecodeError:
                        if time.monotonic() > deadline:
                            self.fail("shutdown fixture did not publish its record")
                        time.sleep(0.01)
                RestoreRunner.__new__(RestoreRunner).stop_restored_server(root)
                self.assertFalse((root / "running.json").exists())
                if os.name == "nt":
                    self.assertIsNotNone(child.poll(), "Windows shutdown waits for process exit")
                self.assertEqual(child.wait(timeout=10), 0)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=10)


if __name__ == "__main__":
    unittest.main()
