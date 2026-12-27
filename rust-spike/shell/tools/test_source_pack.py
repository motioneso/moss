"""Tests for deterministic read-only source.pack generation (F116)."""
import hashlib
import importlib.util
from pathlib import Path
import struct
import tempfile
import unittest


def load_builder():
    path = Path(__file__).with_name("build-source-pack.py")
    spec = importlib.util.spec_from_file_location("build_source_pack", path)
    if spec is None or spec.loader is None or not path.is_file():
        raise FileNotFoundError("build-source-pack.py does not exist yet")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class SourcePackTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(prefix="moss-srcpack-")
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name)

    def test_pack_is_byte_identical_across_runs_and_normalizes_crlf(self):
        builder = load_builder()
        tree_a = self.root / "tree-a"
        tree_b = self.root / "tree-b"
        for idx, tree in enumerate((tree_a, tree_b)):
            (tree / "rust-spike/shell/app/src").mkdir(parents=True)
            (tree / "modules/weather/src").mkdir(parents=True)
            (tree / "packages/shared/src").mkdir(parents=True)
            sep = "\r\n" if idx == 1 else "\n"
            (tree / "package.json").write_text('{"version": "0.9.0"}\n')
            (tree / "rust-spike/shell/app/src/main.rs").write_bytes(
                f"fn main() {{{sep}    println!(\"hi\");{sep}}}{sep}".encode("utf-8")
            )
            (tree / "modules/weather/moss.module.json").write_text('{"id": "weather"}\n')
            (tree / "modules/weather/src/lib.rs").write_text("pub fn unit() {}\n")
            (tree / "packages/shared/src/app-map-core.ts").write_text("export const X = 1;\n")
            # Excluded files that must never enter source.pack
            (tree / "rust-spike/shell/app/tests").mkdir(parents=True)
            (tree / "rust-spike/shell/app/tests/secret_fixture.rs").write_text("// excluded test\n")
            (tree / "rust-spike/shell/app/src/.env").write_text("SECRET=1\n")
            (tree / "rust-spike/shell/app/src/private.pem").write_text("not allowed\n")
            (tree / "rust-spike/shell/app/src/foo_tests.rs").write_text("// excluded unit test file\n")

        out_a = self.root / "a.pack"
        out_b = self.root / "b.pack"
        builder.build_pack(tree_a, out_a)
        builder.build_pack(tree_b, out_b)
        bytes_a = out_a.read_bytes()
        bytes_b = out_b.read_bytes()
        self.assertEqual(hashlib.sha256(bytes_a).hexdigest(), hashlib.sha256(bytes_b).hexdigest())
        self.assertTrue(bytes_a.startswith(b"MOSSSPK1"))

        entries = builder.read_pack_index(out_a)
        self.assertEqual(
            [e[0] for e in entries],
            [
                "modules/weather/moss.module.json",
                "modules/weather/src/lib.rs",
                "packages/shared/src/app-map-core.ts",
                "rust-spike/shell/app/src/main.rs",
            ],
        )

    def test_pack_refuses_literal_private_key_or_live_token_in_allowlisted_source(self):
        builder = load_builder()
        tree = self.root / "bad-tree"
        (tree / "rust-spike/shell/app/src").mkdir(parents=True)
        (tree / "package.json").write_text('{"version": "0.9.0"}\n')
        header = "-----BEGIN " + "PRIVATE KEY-----"
        (tree / "rust-spike/shell/app/src/leak.rs").write_text(f"// {header}\n")
        with self.assertRaisesRegex(ValueError, "secret|private key"):
            builder.build_pack(tree, self.root / "bad.pack")

    def test_real_repo_builds_deterministic_pack_under_size_budget(self):
        builder = load_builder()
        repo = Path(__file__).resolve().parents[3]
        out = self.root / "real.pack"
        builder.build_pack(repo, out)
        size = out.stat().st_size
        self.assertGreater(size, 100_000)
        self.assertLess(size, 15_000_000, f"source.pack unexpectedly large: {size} bytes")
        entries = dict((p, (off, ln)) for p, off, ln in builder.read_pack_index(out))
        self.assertIn("rust-spike/shell/app/src/route_catalog.rs", entries)
        self.assertIn("modules/weather/moss.module.json", entries)
        for path in entries:
            self.assertNotIn("/tests/", f"/{path}")
            self.assertNotIn("/fixtures/", f"/{path}")
            self.assertNotIn("/target/", f"/{path}")


if __name__ == "__main__":
    unittest.main()
