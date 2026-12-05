#!/usr/bin/env python3
"""Runs inside the phase8_one_writer VM. Not meant for a developer's own computer.

Commands (state lives in /var/tmp/p8/state.json so it survives a reboot):
  setup                       throwaway published-image stack, real export, saved fence receipt
  plant NAME | unplant NAME   put a second writer in place, or remove it
  check --bin B --expect X    run real activation against the receipt (X is refuse or activate)
  refence                     put the stopped source back to stopped, restart policy no
  teardown                    remove the stack and every planted item
"""
import argparse
import json
import os
import subprocess
import sys
import time
import uuid
from pathlib import Path

ROOT = Path("/var/tmp/p8")
STATE = ROOT / "state.json"
sys.path.insert(0, str(Path(__file__).resolve().parent))
os.environ.setdefault("PHASE7_DOCKER_SCRATCH", str(ROOT))
os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
from phase7_docker_export import Stack, command, expect  # noqa: E402

UNIT = Path("/etc/systemd/system")
CRON = Path("/etc/cron.d/moss-p8")


def load():
    return json.loads(STATE.read_text())


def sh(*args, check=True):
    return subprocess.run(list(map(str, args)), capture_output=True, check=check)


class P8(Stack):
    def __init__(self, scratch):
        super().__init__(scratch)
        self.notes = scratch / "notes"
        self.notes.mkdir()
        self.notes.chmod(0o777)
        (self.notes / "note.md").write_text("fixture note\n")
        (self.notes / "note.md").chmod(0o666)
        self.extra_volumes = [f"{self.notes}:/data/notes"]


def setup():
    ROOT.mkdir(exist_ok=True)
    scratch = Path(os.environ["PHASE7_DOCKER_SCRATCH"]) / ("stack-" + uuid.uuid4().hex[:8])
    scratch.mkdir(mode=0o755)
    stack = P8(scratch)
    stack.setup()
    app, worker, db = (stack.container(s) for s in ("app", "worker", "postgres"))
    plan = {"project": stack.project, "database": "jarv1s", "postgres": db, "writers": [app, worker],
            "externalSupervisorsDisabled": True, "credentialsNotCarried": [],
            "mounts": [{"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                       {"container": app, "target": "/data/notes", "archive": "notes", "disposition": "transferred"},
                       {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same volume"},
                       {"container": worker, "target": "/data/notes", "disposition": "reconstructed", "reason": "same folder"}]}
    output = scratch / "move.mossbak"
    result, words = stack.run_export(plan, output)
    if result.returncode:
        raise RuntimeError("export refused: " + json.loads(result.stdout).get("error", "unknown"))
    receipt = output.with_suffix(".fence.json")
    expect(json.loads(receipt.read_text())["guard"]["project"] == stack.project, "the fence receipt carries the one-writer record")
    STATE.write_text(json.dumps({"project": stack.project, "scratch": str(scratch), "compose": str(stack.file),
                                 "receipt": str(receipt), "notes": str(stack.notes), "port": stack.port,
                                 "image": os.environ.get("PHASE7_DOCKER_IMAGE", "ghcr.io/motioneso/moss:edge"),
                                 "ids": [app, worker, db]}))
    print("setup: ok", flush=True)


def image(state):
    return state["image"]


def writer_code(notes):
    return f"f=open({notes + '/note.md'!r},'a'); import time; time.sleep(100000)"


# Each plant must be invisible to the old receipt-identity check.
def plant(name, state):
    project, notes = state["project"], state["notes"]
    if name == "replacement":
        sh("docker", "run", "-d", "--name", "p8-replacement", "--label", f"com.docker.compose.project={project}",
           "--entrypoint", "sleep", image(state), "600")
    elif name == "volume-mount":
        sh("docker", "run", "-d", "--name", "p8-volume", "-v", f"{project}_vault:/v",
           "--entrypoint", "sleep", image(state), "600")
    elif name == "folder-mount":
        sh("docker", "run", "-d", "--name", "p8-folder", "-v", f"{notes}:/n",
           "--entrypoint", "sleep", image(state), "600")
    elif name == "restartable":
        # Created and stopped, but a daemon restart would start it again.
        sh("docker", "create", "--name", "p8-restartable", "--restart=always", "-v", f"{project}_vault:/v",
           "--entrypoint", "sleep", image(state), "600")
    elif name == "host-writer":
        proc = subprocess.Popen([sys.executable, "-I", "-c", writer_code(notes)], stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        (ROOT / "writer.pid").write_text(str(proc.pid))
        time.sleep(1)
    elif name == "cron":
        tmp = ROOT / "cron.tmp"
        tmp.write_text(f"@reboot root docker compose -p {project} up -d\n")
        sh("sudo", "install", "-m", "644", tmp, CRON)
    elif name in ("unit-project", "unit-writer"):
        body = ("[Unit]\nAfter=docker.service\nRequires=docker.service\n[Service]\nType=oneshot\nRemainAfterExit=yes\n"
                f"ExecStart=/usr/bin/docker compose -p {project} -f {state['compose']} up -d\n[Install]\nWantedBy=multi-user.target\n"
                if name == "unit-project" else
                "[Service]\nUser=tester\nExecStart=/usr/bin/python3 -I -c \"" + writer_code(notes).replace('"', "'") + "\"\n"
                "[Install]\nWantedBy=multi-user.target\n")
        tmp = ROOT / (name + ".service")
        tmp.write_text(body)
        sh("sudo", "install", "-m", "644", tmp, UNIT / f"moss-p8-{name}.service")
        sh("sudo", "systemctl", "enable", f"moss-p8-{name}.service")
    else:
        raise SystemExit("unknown plant " + name)


def unplant(name, state):
    if name in ("replacement", "volume-mount", "folder-mount", "restartable"):
        sh("docker", "rm", "-f", "p8-" + {"replacement": "replacement", "volume-mount": "volume", "folder-mount": "folder",
                                           "restartable": "restartable"}[name], check=False)
    elif name == "host-writer":
        pid = ROOT / "writer.pid"
        if pid.exists():
            sh("kill", pid.read_text(), check=False)
            pid.unlink()
    elif name == "cron":
        sh("sudo", "rm", "-f", CRON)
    elif name in ("unit-project", "unit-writer"):
        unit = f"moss-p8-{name}.service"
        sh("sudo", "systemctl", "disable", "--now", unit, check=False)
        sh("sudo", "rm", "-f", UNIT / unit)
        sh("sudo", "systemctl", "daemon-reload")


def check(binary, want):
    state = load()
    env = {**os.environ, "PHASE8_RECEIPT": state["receipt"], "PHASE8_EXPECT": "refuse" if want == "refuse" else "activate"}
    result = subprocess.run([binary, "--ignored", "--exact", "--nocapture",
                             "import::tests::phase8_activation_uses_the_live_one_writer_check"],
                            capture_output=True, env=env)
    out = result.stdout.decode(errors="replace")
    line = next((l for l in out.splitlines() if l.startswith("PHASE8")), "")
    print(f"activation expected to {want}: {'PASS' if result.returncode == 0 else 'FAIL'} {line}", flush=True)
    if result.returncode:
        print(result.stderr.decode(errors="replace")[-600:], file=sys.stderr)
        sys.exit(1)


def refence(state):
    for c in state["ids"]:
        sh("docker", "update", "--restart=no", c)
    sh("docker", "stop", *state["ids"])


def teardown():
    state = load()
    for name in ("replacement", "volume-mount", "folder-mount", "restartable", "host-writer", "cron", "unit-project", "unit-writer"):
        unplant(name, state)
    stack = P8.__new__(P8)
    stack.scratch, stack.file, stack.project = Path(state["scratch"]), Path(state["compose"]), state["project"]
    stack.env, stack.port, stack.images_before, stack.image_ids = dict(os.environ), None, set(), set()
    command(["docker", "compose", "-p", stack.project, "-f", stack.file, "down", "--volumes", "--remove-orphans"], check=False)
    sh("sudo", "rm", "-rf", state["scratch"], check=False)
    print("teardown: ok", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command")
    parser.add_argument("name", nargs="?")
    parser.add_argument("--bin")
    parser.add_argument("--expect", choices=["refuse", "activate"])
    args = parser.parse_args()
    if args.command == "setup":
        setup()
    elif args.command == "plant":
        plant(args.name, load())
    elif args.command == "unplant":
        unplant(args.name, load())
    elif args.command == "check":
        check(args.bin, args.expect)
    elif args.command == "refence":
        refence(load())
    elif args.command == "teardown":
        teardown()


if __name__ == "__main__":
    main()
