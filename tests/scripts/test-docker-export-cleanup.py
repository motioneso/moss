#!/usr/bin/env python3
"""Fault control for proof cleanup; no Docker daemon or real port is reached."""
import importlib.util
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    'export_proof', ROOT / 'rust-spike/backup/tools/phase7_docker_export.py'
)
proof = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(proof)


class Cleanup(unittest.TestCase):
    def test_failed_bind_cleanup_still_releases_the_port(self):
        with tempfile.TemporaryDirectory() as folder:
            stack = proof.Stack.__new__(proof.Stack)
            stack.scratch = Path(folder)
            stack.file = stack.scratch / 'compose.json'
            stack.file.write_text('{}')
            (stack.scratch / 'database').mkdir()
            (stack.scratch / 'vault').mkdir()
            stack.port = 5180
            stack.project = 'unit-cleanup'
            stack.image_ids = set()
            stack.images_before = set()
            with (
                patch.object(stack, 'compose'),
                patch.object(stack, 'own_bind_roots', side_effect=RuntimeError('injected cleanup fault')),
                patch.object(proof, 'command', return_value=SimpleNamespace(stdout=b'')) as command,
            ):
                with self.assertRaisesRegex(RuntimeError, 'reserved port was released'):
                    stack.close()
                command.assert_any_call(['devports', 'release', 5180], check=False)


if __name__ == '__main__':
    unittest.main()
