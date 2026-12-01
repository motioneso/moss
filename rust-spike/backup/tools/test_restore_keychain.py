"""Disposable Keychain failures must not echo password-bearing command arguments."""
import subprocess
import traceback
import unittest
from unittest.mock import patch

from phase7_restore_new_machine import MacKeychain


class KeychainErrorTests(unittest.TestCase):
    def test_command_exceptions_hide_password_arguments(self):
        store = MacKeychain.__new__(MacKeychain)
        store.env = {}
        sentinel = "test-only-password-sentinel"
        errors = (
            subprocess.TimeoutExpired(["security", "-p", sentinel], 30),
            OSError("test-only command failure: " + sentinel),
        )
        for error in errors:
            with self.subTest(kind=type(error).__name__):
                with patch("subprocess.run", side_effect=error):
                    try:
                        store.security("create-keychain", "-p", sentinel, "/test-only/keychain")
                    except AssertionError as caught:
                        rendered = "".join(traceback.format_exception(caught))
                    else:
                        self.fail("Keychain command failure must refuse the operation")
                self.assertIn("disposable macOS Keychain command did not finish", rendered)
                self.assertNotIn(sentinel, rendered)


if __name__ == "__main__":
    unittest.main()
