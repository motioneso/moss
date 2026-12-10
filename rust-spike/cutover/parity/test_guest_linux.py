"""Sharing proof setup must enable the guest's own firewall, leaving sharing off."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import guest_linux


class SharingSetup(unittest.TestCase):
    def setup_for(self, distro):
        calls = []
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            (folder / 'tls').mkdir()
            (folder / 'tls/key.pem').write_text('synthetic test key')
            (folder / 'network.json').write_text(json.dumps({'origins': []}))
            read = Path.read_text
            def read_text(path, *args, **kwargs):
                return 'ID=' + distro if str(path) == '/etc/os-release' else read(path, *args, **kwargs)
            def run(*cmd, **kwargs):
                calls.append(tuple(str(c) for c in cmd))
                if distro == 'fedora' and 'ufw' in cmd:
                    raise FileNotFoundError('Fedora has no ufw')
            with mock.patch.object(guest_linux, 'FOLDER', folder), mock.patch.object(guest_linux, 'sh', run), mock.patch.object(Path, 'read_text', read_text):
                guest_linux.share_config('192.0.2.1')
            self.assertFalse(json.loads((folder / 'network.json').read_text())['sharing'])
        return calls

    def test_ubuntu_keeps_ssh_open_with_ufw(self):
        self.assertIn(('sudo', 'ufw', 'allow', '22/tcp'), self.setup_for('ubuntu'))

    def test_fedora_uses_firewalld_and_keeps_ssh_open(self):
        calls = self.setup_for('fedora')
        self.assertIn(('sudo', 'systemctl', 'enable', '--now', 'firewalld'), calls)
        self.assertIn(('sudo', 'firewall-cmd', '--permanent', '--add-service=ssh'), calls)
        self.assertIn(('sudo', 'firewall-cmd', '--add-service=ssh'), calls)


if __name__ == '__main__':
    unittest.main()
