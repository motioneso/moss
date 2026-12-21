"""Small helpers to run a task-owned qemu VM and talk to it over SSH. All data stays inside the VM."""
import json
import os
import shlex
import subprocess
import time
from pathlib import Path

SSH_OPTS = ["-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR",
            "-o", "ConnectTimeout=5"]


def say(msg):
    print(msg, flush=True)


def expect(cond, msg):
    if not cond:
        raise AssertionError(msg)
    say("ok: " + msg)


class Vm:
    """A qemu VM on a disk overlay. isolated=True adds `restrict=on`, so the guest has no way out."""

    def __init__(self, folder, disk, isolated):
        self.folder = Path(folder)
        self.disk = self.folder / disk
        self.isolated = isolated
        self.port = (self.folder / "ssh-port").read_text().strip()
        self.key = self.folder / "key"
        self.pidfile = self.folder / f"{disk}.pid"

    def ssh_args(self):
        return ["-i", str(self.key), "-p", self.port, *SSH_OPTS]

    def start(self):
        net = f"user,id=n,hostfwd=tcp:127.0.0.1:{self.port}-:22" + (",restrict=on" if self.isolated else "")
        subprocess.run(["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-m", "6G", "-smp", "4",
                        "-drive", f"file={self.disk},if=virtio", "-netdev", net, "-device", "virtio-net-pci,netdev=n",
                        "-display", "none", "-daemonize", "-pidfile", str(self.pidfile),
                        "-serial", f"file:{self.folder / (self.disk.name + '.log')}"], check=True)
        for _ in range(180):
            r = self.run("true", check=False, timeout=15)
            if r.returncode == 0:
                return
            time.sleep(2)
        raise RuntimeError("VM did not come up")

    def run(self, *cmd, check=True, timeout=3600, stdin=None):
        r = subprocess.run(["ssh", *self.ssh_args(), "tester@127.0.0.1", " ".join(shlex.quote(c) for c in cmd)],
                           capture_output=True, timeout=timeout, stdin=stdin if stdin is not None else subprocess.DEVNULL)
        if check and r.returncode:
            raise RuntimeError(f"VM command failed ({r.returncode}): {' '.join(cmd)[:120]}\n{r.stderr.decode()[-500:]}")
        return r

    def put(self, local, remote):
        self.run("mkdir", "-p", str(Path(remote).parent))
        scp = [("-P" if o == "-p" else o) for o in self.ssh_args()]
        subprocess.run(["scp", "-q", *scp, str(local), f"tester@127.0.0.1:{remote}"], check=True, capture_output=True)

    def stream_in(self, local, *cmd):
        """Feed a host file into a command inside the VM without storing it there."""
        with open(local, "rb") as f:
            return self.run(*cmd, stdin=f)

    def stop(self):
        if self.pidfile.exists():
            self.run("sudo", "poweroff", check=False, timeout=30)
            pid = int(self.pidfile.read_text())
            for _ in range(60):
                if not Path(f"/proc/{pid}").exists():
                    return
                time.sleep(1)
            os.kill(pid, 15)
            time.sleep(2)

    def json(self, *cmd):
        return json.loads(self.run(*cmd).stdout.decode().strip().splitlines()[-1])
