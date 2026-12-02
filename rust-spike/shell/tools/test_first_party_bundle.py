"""The shipping required set must be installable without fixture-only modules."""
import json
from pathlib import Path
import unittest


class FirstPartyBundleTests(unittest.TestCase):
    def test_required_dependencies_are_real_required_packages(self):
        root = Path(__file__).resolve().parents[3]
        manifests = [json.loads(path.read_text()) for path in
                     (root / 'modules').glob('*/moss.module.json')]
        required = {m['id']: m for m in manifests if m.get('lifecycle', {}).get('required')}
        for name in ('people', 'tasks', 'calendar', 'notes', 'email', 'connectors'):
            self.assertIn(name, list(required))
        for module in required.values():
            for dependency in module.get('requires', {}):
                self.assertIn(dependency, list(required),
                              f"{module['id']} requires missing bundled module {dependency}")


if __name__ == '__main__':
    unittest.main()
