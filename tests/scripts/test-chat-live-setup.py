#!/usr/bin/env python3
"""Setup regression controls; synthetic bytes here are not a live gate receipt."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location('chat_setup', ROOT / 'rust-spike/shell/tools/chat-live-setup.py')
setup = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(setup)


class ChatSetup(unittest.TestCase):
    def test_missing_bundle_names_the_required_input(self):
        with self.assertRaisesRegex(ValueError, 'Set MOSS_COMPILED_BUNDLE'):
            setup.bundle_digests(None)

    def test_empty_developer_bundle_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            bundle = Path(folder) / 'compiled_bundle.rs'
            bundle.write_text('Bundle { packages: &[] }')
            with self.assertRaisesRegex(ValueError, 'contains no packages'):
                setup.bundle_digests(bundle)

    def test_valid_bundle_requires_every_digest_in_server(self):
        with tempfile.TemporaryDirectory() as folder:
            bundle = Path(folder) / 'compiled_bundle.rs'
            a, b = 'a' * 64, 'b' * 64
            bundle.write_text(f'include_bytes!("registry/packages/{a}.mosspkg");\ninclude_bytes!("registry/packages/{b}.mosspkg");')
            digests = setup.bundle_digests(bundle)
            self.assertEqual(digests, {a, b})
            server = Path(folder) / 'moss-server'
            server.write_bytes(a.encode())
            with self.assertRaisesRegex(ValueError, 'lacks packages'):
                setup.check_server(server, digests)
            server.write_bytes((a + b).encode())
            setup.check_server(server, digests)

    def test_missing_server_names_the_build(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(ValueError, 'CHAT_SAVED_DIST'):
                setup.check_server(Path(folder) / 'absent', {'a' * 64})


if __name__ == '__main__':
    unittest.main()
