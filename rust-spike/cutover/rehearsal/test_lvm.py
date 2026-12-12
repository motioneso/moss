"""Host tests for the guest domain: the private link must not weaken the outbound seal."""
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lvm  # noqa: E402


def domain(**kwargs):
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "ssh-port").write_text("5300")
        vm = lvm.LibvirtVm(folder, "a.qcow2", "t", folder / "key", folder / "err", **kwargs)
        with patch.object(lvm.subprocess, "run") as run, patch.object(vm, "wait_ssh"):
            vm.start()
        xml_path = folder / "t.xml"
        run.assert_called_once_with([*lvm.VIRSH, "create", str(xml_path)], check=True, capture_output=True)
        return xml_path.read_text()


def netdevs(xml):
    args = ElementTree.fromstring(xml).iter("{http://libvirt.org/schemas/domain/qemu/1.0}arg")
    return [arg.attrib["value"] for arg in args if arg.attrib["value"].startswith(("user,", "socket,"))]


class DomainTests(unittest.TestCase):
    def test_default_guest_has_one_sealed_nic_and_no_display(self):
        xml = domain()
        self.assertEqual(len(netdevs(xml)), 1)
        self.assertIn("restrict=on", netdevs(xml)[0])
        self.assertNotIn("graphics", xml)

    def test_link_adds_one_loopback_socket_and_keeps_the_seal(self):
        xml = domain(link=(5701, 5702, "52:54:00:aa:00:01"))
        nets = netdevs(xml)
        self.assertEqual(len(nets), 2)
        self.assertIn("restrict=on", [n for n in nets if n.startswith("user")][0])
        link = [n for n in nets if n.startswith("socket")][0]
        self.assertEqual(link, "socket,id=link,udp=127.0.0.1:5702,localaddr=127.0.0.1:5701")
        self.assertIn("mac=52:54:00:aa:00:01", xml)

    def test_two_guests_get_distinct_macs_and_mirrored_ports(self):
        a = domain(link=(5701, 5702, "52:54:00:aa:00:01"), mac="52:54:00:aa:01:01")
        b = domain(link=(5702, 5701, "52:54:00:aa:00:02"), mac="52:54:00:aa:01:02")
        self.assertIn("udp=127.0.0.1:5701,localaddr=127.0.0.1:5702", b)
        self.assertEqual(len(set(re.findall(r"mac=([0-9a-f:]+)", a + b))), 4)

    def test_display_uses_a_libvirt_managed_unix_socket(self):
        graphics = ElementTree.fromstring(domain(display=True)).find("devices/graphics")
        self.assertEqual(graphics.attrib, {"type": "vnc"})
        self.assertEqual([listener.attrib for listener in graphics], [{"type": "socket"}])


if __name__ == "__main__":
    unittest.main()
