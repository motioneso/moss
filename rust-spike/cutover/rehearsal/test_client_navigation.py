"""Run the dependency-free browser handoff tests in the named host gate."""
from pathlib import Path
import subprocess
import unittest


class ClientNavigationTest(unittest.TestCase):
    def test_installed_app_navigation(self):
        result = subprocess.run(
            ['node', '--test', str(Path(__file__).with_name('client-navigation.test.mjs'))],
            capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
