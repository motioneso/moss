#!/usr/bin/env python3
"""Unit tests for the comparison, with one planted difference per check. Run: python3 -I test_inventory.py"""
import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from inventory import compare, summary  # noqa: E402

REF = {
    "containers": {"app": {"image": "sha256:aa", "mounts": ["/data/vaults", "/data/notes"]},
                   "db": {"image": "sha256:bb", "mounts": ["/var/lib/postgresql/data"]}},
    "roots": {"db": {"files": 3, "bytes": 30, "digest": "d1"}, "vault": {"files": 5, "bytes": 50, "digest": "d2"}},
    "db": {"roles": ["a", "postgres"], "databases": {"d": {"extensions": ["plpgsql"], "tables": {"app.t": 4, "app.u": 0}, "jobs": {"k/created": 2}}}},
}


class Compare(unittest.TestCase):
    def test_equal(self):
        self.assertEqual(compare(REF, copy.deepcopy(REF)), [])

    def fails(self, mutate, expected):
        c = copy.deepcopy(REF)
        mutate(c)
        self.assertIn(expected, compare(REF, c))

    def test_every_dimension(self):
        self.fails(lambda c: c["containers"]["app"].update(image="sha256:zz"), "image id (app)")
        self.fails(lambda c: c["containers"]["db"].update(image="sha256:zz"), "image id (db)")
        self.fails(lambda c: c["containers"]["app"]["mounts"].pop(), "mounts (app)")
        self.fails(lambda c: c["db"]["roles"].remove("a"), "roles")
        self.fails(lambda c: c["db"]["databases"]["d"]["extensions"].clear(), "extensions")
        self.fails(lambda c: c["db"]["databases"]["d"]["tables"].update({"app.t": 3}), "table row counts")
        self.fails(lambda c: c["db"]["databases"]["d"]["tables"].pop("app.u"), "table row counts")
        self.fails(lambda c: c["db"]["databases"]["d"]["jobs"].clear(), "job counts")
        self.fails(lambda c: c["roots"].pop("vault"), "captured root set")
        self.fails(lambda c: c["roots"]["vault"].update(files=0, bytes=0, digest="e3b0"), "root vault digest")
        self.fails(lambda c: c["roots"]["vault"].update(bytes=51), "root vault bytes")
        self.fails(lambda c: c["roots"]["db"].update(digest="x"), "root db digest")

    def test_empty_vault_in_place_of_populated(self):
        c = copy.deepcopy(REF)
        c["roots"]["vault"] = {"files": 0, "bytes": 0, "digest": "empty"}
        failed = compare(REF, c)
        self.assertTrue(all(f.startswith("root vault") for f in failed) and len(failed) == 3)

    def test_summary_has_no_names(self):
        text = str(summary(REF))
        for private in ("app.t", "postgres", "'d'", "plpgsql", "sha256:aa", "k/created"):
            self.assertNotIn(private, text)


if __name__ == "__main__":
    unittest.main()
