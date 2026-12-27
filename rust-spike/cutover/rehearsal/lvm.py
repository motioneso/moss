"""The rehearsal VMs under the system libvirt, with the same no-way-out network part 7 proved.

The box's user cannot open /dev/kvm directly, so each VM is a transient libvirt domain. By default
the guest uses qemu's restricted user network. A two-guest rehearsal can add a loopback
socket NIC for the peer. Test outbound isolation inside each guest after attaching the link.

Failed guest commands raise with the step and exit code only. Guest stderr can carry row content,
so it goes to a private log that is never printed.
"""
import shlex
import subprocess
import time
from pathlib import Path

from vm import SSH_OPTS, Vm

VIRSH = ["virsh", "-q", "-c", "qemu:///system"]

DOMAIN = """<domain type='kvm' xmlns:qemu='http://libvirt.org/schemas/domain/qemu/1.0'>
  <name>{name}</name>
  <memory unit='GiB'>{mem}</memory>
  <vcpu>{cpus}</vcpu>
  <os><type arch='x86_64' machine='pc'>hvm</type><boot dev='hd'/></os>
  <features><acpi/><apic/></features>
  <cpu mode='host-passthrough'/>
  <on_poweroff>destroy</on_poweroff>
  <on_reboot>restart</on_reboot>
  <devices>
    <disk type='file' device='disk'>
      <driver name='qemu' type='qcow2'/>
      <source file='{disk}'/>
      <target dev='vda' bus='virtio'/>
    </disk>
    <serial type='pty'/>{video}
  </devices>
  <qemu:commandline>
    <qemu:arg value='-netdev'/>
    <qemu:arg value='{netdev}'/>
    <qemu:arg value='-device'/>
    <qemu:arg value='virtio-net-pci,netdev=n,mac={mac},bus=pci.0,addr=0x9'/>{link}
  </qemu:commandline>
</domain>
"""


class LibvirtVm(Vm):
    """A transient libvirt domain on `folder/disk`. `forwards` are extra hostfwd/guestfwd rules."""

    def __init__(self, folder, disk, name, key, errlog, forwards=(), mem=8, cpus=4,
                 mac="52:54:00:12:34:56", link=None, display=False):
        self.folder = Path(folder)
        self.disk = self.folder / disk
        self.name = name
        self.isolated = True
        self.port = (self.folder / "ssh-port").read_text().strip()
        self.key = Path(key)
        self.errlog = Path(errlog)
        self.forwards = list(forwards)
        self.mem, self.cpus = mem, cpus
        self.pidfile = self.folder / "unused.pid"
        self.mac, self.link, self.display = mac, link, display

    def netdev(self):
        rules = [f"hostfwd=tcp:127.0.0.1:{self.port}-:22", *self.forwards]
        return "user,id=n," + ",".join(rules) + ",restrict=on"

    def video_xml(self):
        if not self.display:
            return ""
        return ("\n    <video><model type='vga'/></video>"
                "\n    <graphics type='vnc'><listen type='socket'/></graphics>")

    def link_args(self):
        """Second NIC on a UDP socket directed at the loopback endpoint of the peer guest.

        `link` is (own_port, peer_port, mac). Both ports bind 127.0.0.1 on the host. The guest
        still has the restricted user NIC above, so the link is the only extra path.
        """
        if not self.link:
            return ""
        own, peer, mac = self.link
        args = ["-netdev", f"socket,id=link,udp=127.0.0.1:{peer},localaddr=127.0.0.1:{own}",
                "-device", f"virtio-net-pci,netdev=link,mac={mac},bus=pci.0,addr=0xa"]
        return "".join(f"\n    <qemu:arg value='{a}'/>" for a in args)

    def running(self):
        r = subprocess.run([*VIRSH, "domstate", self.name], capture_output=True)
        return r.returncode == 0 and b"running" in r.stdout

    def start(self):
        xml = self.folder / f"{self.name}.xml"
        xml.write_text(DOMAIN.format(name=self.name, mem=self.mem, cpus=self.cpus, disk=self.disk, netdev=self.netdev(),
                                      mac=self.mac, link=self.link_args(), video=self.video_xml()))
        subprocess.run([*VIRSH, "create", str(xml)], check=True, capture_output=True)
        self.wait_ssh()

    def wait_ssh(self, tries=180):
        for _ in range(tries):
            if self.run("true", check=False, timeout=15).returncode == 0:
                return
            time.sleep(2)
        raise RuntimeError(f"VM {self.name} did not come up")

    def run(self, *cmd, check=True, timeout=3600, stdin=None, step=None):
        args = ["ssh", *self.ssh_args(), "tester@127.0.0.1", " ".join(shlex.quote(str(c)) for c in cmd)]
        try:
            r = subprocess.run(args, capture_output=True, timeout=timeout,
                               stdin=stdin if stdin is not None else subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            if check:
                raise RuntimeError(f"step '{step or str(cmd[0])[:40]}' timed out") from None
            return subprocess.CompletedProcess(args, 124, b"", b"")
        if r.returncode:
            with open(self.errlog, "ab") as f:
                f.write(f"--- {time.strftime('%T')} step={step} exit={r.returncode}\n".encode() + r.stderr[-4000:] + b"\n")
            if check:
                raise RuntimeError(f"step '{step or str(cmd[0])[:40]}' failed with exit {r.returncode} (detail in the private log)")
        return r

    def reboot(self):
        self.run("sudo", "systemctl", "reboot", check=False, timeout=20)
        time.sleep(15)
        self.wait_ssh()

    def stop(self):
        if self.running():
            self.run("sudo", "poweroff", check=False, timeout=30)
            for _ in range(90):
                if not self.running():
                    return
                time.sleep(1)
            subprocess.run([*VIRSH, "destroy", self.name], capture_output=True)


def ssh_opts():
    return list(SSH_OPTS)
