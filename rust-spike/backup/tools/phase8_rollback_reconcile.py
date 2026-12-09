#!/usr/bin/env python3
"""phase8_rollback_reconcile: the old app starts only on a reconciled recovery copy.

Drives a task-owned Ubuntu VM (created for this task, never shared) over SSH. Inside it a throwaway
published-image Docker stack is exported, imported and activated. Two Google accounts and three old
queue jobs are planted in the old data. Rust then finishes one job, is part-way through another and
rotates one account's token, and the instance is frozen. The proof shows that, on the recovery copy:
  - the original data is unchanged (independent digest) and no old container runs
  - a job Rust finished is not run again by the resumed app (the fake Google peer sees no call)
  - the account whose token Rust rotated makes no refresh with the stale token and is listed for reconnect
  - the job Rust left part-way waits for the owner (never started)
  - a reboot before acceptance starts no old app container
Each protection is then cut out in turn and the matching case must go wrong. All data is synthetic and
Google is a fake HTTPS peer inside the VM. Nothing outside the VM is touched.
"""
import argparse
import json
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import phase8_rollback_after_writes as aw  # noqa: E402
from phase8_rollback_after_writes import Vm, cargo, expect, say, REPO, TARGET  # noqa: E402

RECONCILE_RS = HERE.parent / "src/reconcile.rs"
GUEST_TOOLS = aw.GUEST_TOOLS
GUEST = f"{GUEST_TOOLS}/phase8_reconcile_guest.py"
BIN = "/var/tmp/p8r/bin/"
GOOD = BIN + "moss-docker-export"
SEND = "7a000000-0000-4000-8000-000000000001"
UNSURE = "7a000000-0000-4000-8000-000000000002"
USER_A = "14da8cd7-d1ef-4d4a-a7a0-595ace14f001"
USER_B = "24da8cd7-d1ef-4d4a-a7a0-595ace14f001"
UNMARKED = ('        if wrong != "0" {', '        if false && wrong != "0" {')
CUTS = {
    "skip-mark": [("        if !complete.is_empty() {", "        if false {"), UNMARKED],
    "skip-pause": [("        if !pause.is_empty() {", "        if false {"), UNMARKED],
    "skip-hold": [("        if !hold.is_empty() {", "        if false {"), UNMARKED],
    "share-original": [
        ('            let new = format!("moss-recovery-{suffix}-{}", volume_map.len());\n'
         '            Docker.output(&["volume", "create", &new], "create a recovery volume")?;\n'
         '            created.push(new.clone());\n', "            let new = vol.clone();\n            created.push(new.clone());\n            created.clear();\n"),
        ("    for (source, new) in &volume_map {", "    for (source, new) in volume_map.iter().filter(|_| false) {")],
    "restart-always": [('    state["stage"] = json!("prepared");',
                        '    for k in ["app", "worker"] {\n        Docker.output(&["update", "--restart=always", &name(k)], "x")?;\n'
                        '        Docker.output(&["start", &name(k)], "x")?;\n    }\n    state["stage"] = json!("prepared");')],
}


class Guest(Vm):
    def guest(self, *args, check=True):
        return self.run("python3", "-I", GUEST, *args, check=check)


def build(scratch):
    scratch.mkdir(parents=True, exist_ok=True)
    aw.build_main()
    for name in ("docker-import-fixture", "moss-docker-export"):
        (scratch / name).write_bytes((TARGET / "debug" / name).read_bytes())
    aw.cargo(REPO / "rust-spike/shell/Cargo.toml", aw.SHELL_TARGET, "build", "-p", "moss-launcher")
    (scratch / "moss-launcher").write_bytes((aw.SHELL_TARGET / "debug/moss-launcher").read_bytes())
    cargo(REPO / "rust-spike/Cargo.toml", TARGET, "build", "-p", "bundled-db", "--bin", "moss-db")
    (scratch / "moss-db").write_bytes((TARGET / "debug/moss-db").read_bytes())
    for name, edits in CUTS.items():
        original = RECONCILE_RS.read_text()
        text = original
        for old, new in edits:
            expect(old in text, f"control {name} cuts exactly the intended text")
            text = text.replace(old, new, 1)
        try:
            RECONCILE_RS.write_text(text)
            cargo(REPO / "rust-spike/Cargo.toml", TARGET, "build", "-p", "moss-backup", "--bin", "moss-docker-export")
            (scratch / f"moss-docker-export-{name}").write_bytes((TARGET / "debug/moss-docker-export").read_bytes())
        finally:
            RECONCILE_RS.write_text(original)
    aw.build_main()
    (scratch / "moss-docker-export").write_bytes((TARGET / "debug/moss-docker-export").read_bytes())
    for p in scratch.iterdir():
        p.chmod(0o755)


def ship(vm, scratch):
    vm.run("sudo", "sh", "-c", "mkdir -p /var/tmp/p8r/bin /var/tmp/p8r/target/debug && chown -R tester /var/tmp/p8r "
           "&& printf '#!/bin/sh\\n[ \"$1\" = claim ] && echo 5250\\nexit 0\\n' > /usr/local/bin/devports && chmod +x /usr/local/bin/devports")
    for p in sorted(scratch.iterdir()):
        vm.put(p, f"/var/tmp/p8r/bin/{p.name}")
    vm.run("sh", "-c", "chmod +x /var/tmp/p8r/bin/*; cp /var/tmp/p8r/bin/moss-docker-export /var/tmp/p8r/target/debug/moss-docker-export")
    for name in ("phase7_docker_export.py", "phase8_rollback_guest.py", "phase8_reconcile_guest.py"):
        vm.put(HERE / name, f"{GUEST_TOOLS}/{name}")
    import subprocess
    archive = scratch.parent / "repo-subset.tar"
    subprocess.run(["git", "-C", str(REPO), "archive", "-o", str(archive), "HEAD", "infra", "packages", "modules"], check=True)
    vm.put(archive, "/var/tmp/p8r/repo-subset.tar")
    vm.run("sh", "-c", "rm -rf /var/tmp/p8r/repo && mkdir -p /var/tmp/p8r/repo && tar xf /var/tmp/p8r/repo-subset.tar -C /var/tmp/p8r/repo")
    vm.run("sudo", "sh", "-c", "DEBIAN_FRONTEND=noninteractive apt-get install -y -q gnome-keyring dbus-x11 >/dev/null 2>&1; loginctl enable-linger tester")


def quiet_window(vm):
    """Waits for the first minutes after a quarter hour, when the old app's schedules are quiet."""
    while True:
        minute = int(vm.run("date", "+%-M").stdout.decode().strip())
        if minute % 15 in (2, 3, 4, 5):
            return
        wait = ((2 - minute % 15) % 15) * 60 - int(vm.run("date", "+%-S").stdout.decode().strip()) + 5
        say(f"  waiting {max(wait, 5)}s for a quiet minute (the old app's schedules fire on the quarter hour)")
        time.sleep(max(wait, 5))


def last(vm, *args, check=True):
    r = vm.guest(*args, check=check)
    out = r.stdout.decode().strip().splitlines()
    return r.returncode, (out[-1] if out else ""), r.stderr.decode()


def js(vm, *args):
    rc, line, _ = last(vm, *args)
    return json.loads(line)


def peer(vm):
    return vm.guest("peer-log").stdout.decode()


def setup(vm):
    vm.guest("peer-on")
    vm.guest("source-recon")
    vm.guest("install")
    vm.guest("import", "a")
    vm.guest("activate", "a")
    vm.guest("stop-service", "a")
    # Rust accepts writes, finishes the send job, stops part-way through the other, rotates one token.
    vm.guest("rust-write", "a")
    vm.guest("rust-plant", "a")
    rc, line, err = last(vm, "freeze", "a", "--bin", GOOD, check=False)
    expect(rc == 0, f"the instance is frozen after Rust's writes: {line[:160]}")


def run_variant(vm, label, prepare_bin, accept_bin):
    """Recovery copy, then acceptance in a quiet window, then a later sync for the second account."""
    rc, line, err = last(vm, "prepare", "a", "--bin", prepare_bin, check=False)
    expect(rc == 0, f"{label}: the recovery copy is prepared: {line[:240]}")
    report = json.loads(line)
    if accept_bin is None:
        return report, None
    quiet_window(vm)
    vm.guest("peer-on")
    rc, line, err = last(vm, "accept", "a", "--bin", accept_bin, check=False)
    expect(rc == 0, f"{label}: accepted and started: {line[:240]}")
    time.sleep(8)
    vm.guest("later-sync")
    time.sleep(40)
    return report, js(vm, "recovery-state")


def guard(vm):
    say("== guard run: every protection in place")
    setup(vm)
    saved = vm.guest("digest").stdout.decode().strip()
    report, _ = run_variant(vm, "guard", GOOD, None)
    r = report["report"]
    expect((r["jobsCompletedInRust"], r["jobsHeldForOwner"], r["connectorsToReconnect"]) == (1, 1, 1),
           f"the plan counts one finished job, one job held for the owner and one account to reconnect: {r}")
    for needle in (SEND, UNSURE, USER_A, USER_B):
        expect(needle not in json.dumps(report), "the printed report carries counts, not record IDs")
    expect(js(vm, "originals")["running"] == 0, "no old container runs after the recovery copy is prepared")
    expect(vm.guest("digest").stdout.decode().strip() == saved, "the original data is unchanged after prepare (independent digest)")
    # A reboot before acceptance starts no old app container, original or clone.
    vm.reboot()
    rs = js(vm, "recovery-state")
    expect(js(vm, "originals")["running"] == 0 and not rs["appRunning"] and not rs["workerRunning"],
           f"after a reboot before acceptance no old app container runs: {rs}")
    quiet_window(vm)
    vm.guest("peer-on")
    rc, line, err = last(vm, "accept", "a", "--bin", GOOD, check=False)
    expect(rc == 0, f"accepted and started: {line[:240]}")
    time.sleep(8)
    vm.guest("later-sync")
    time.sleep(40)
    state = js(vm, "recovery-state")
    log = peer(vm)
    say("  peer log:\n" + "\n".join("    " + l for l in log.splitlines()[-12:]))
    expect(state["appRunning"] and state["workerRunning"], f"the resumed app and worker run on the copy: {state}")
    expect("A-ACCESS" not in log, "the job Rust finished is not sent again: the peer never saw the first account's token")
    expect("STALE-B-REFRESH" not in log, "the account Rust rotated makes no refresh with the stale token")
    expect(state["accounts"][USER_B] == "error" and state["accounts"][USER_A] == "active", f"that account waits for reconnect: {state['accounts']}")
    expect(state["jobs"][SEND][0] == "completed", f"the finished job shows completed in the copy: {state['jobs'][SEND]}")
    held = state["jobs"][UNSURE]
    expect(held[0] == "created" and held[1] == "", f"the uncertain job waits and was never started: {held}")
    vm.guest("reset-recovery", "a")
    expect(vm.guest("digest").stdout.decode().strip() == saved, "the original data is unchanged after acceptance (independent digest)")


def controls(vm):
    say("== control runs: one protection cut each; the matching case must go wrong")
    saved = vm.guest("digest").stdout.decode().strip()
    for cut, check in (
            ("skip-mark", lambda log, st: "A-ACCESS" in log),
            ("skip-pause", lambda log, st: "STALE-B-REFRESH" in log),
            ("skip-hold", lambda log, st: st["jobs"][UNSURE][0] != "created" or st["jobs"][UNSURE][1] != "")):
        vm.guest("peer-on")
        report, state = run_variant(vm, cut, GOOD, BIN + f"moss-docker-export-{cut}")
        log = peer(vm)
        say("  peer log:\n" + "\n".join("    " + l for l in log.splitlines()[-8:]))
        expect(check(log, state), f"control {cut}: the matching case goes wrong ({state['jobs'] if 'jobs' in state else state})")
        vm.guest("reset-recovery", "a")
    # Created with a restart policy and left running, the clones come back after a reboot.
    rc, line, err = last(vm, "prepare", "a", "--bin", BIN + "moss-docker-export-restart-always", check=False)
    expect(rc == 0, "control restart-always: prepare with restart policy always")
    vm.reboot()
    time.sleep(10)
    rs = js(vm, "recovery-state")
    expect(rs["appRunning"] or rs["workerRunning"], f"control restart-always: an old app container runs after a reboot before acceptance: {rs}")
    vm.guest("reset-recovery", "a")
    # Last: the original volumes shared with the copy. The marks land in the original.
    rc, line, err = last(vm, "prepare", "a", "--bin", BIN + "moss-docker-export-share-original", check=False)
    expect(rc == 0, f"control share-original: prepare shares the original volumes: {line[:120]}")
    rc, line, err = last(vm, "accept", "a", "--bin", BIN + "moss-docker-export-share-original", check=False)
    say(f"  share-original accept: rc={rc} {line[:200]} {err[-300:]}")
    vm.guest("reset-recovery", "a")
    expect(vm.guest("digest").stdout.decode().strip() != saved, "control share-original: the original data changed (the independent digest differs)")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--vm", type=Path, required=True)
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--only", choices=["guard", "controls"])
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if sys.platform != "linux":
        raise RuntimeError("Linux only")
    scratch = args.vm / "bin"
    if not args.no_build:
        build(scratch)
    vm = Guest(args.vm)
    expect(vm.run("true", check=False, timeout=20).returncode == 0, "the task-owned VM answers")
    if not args.no_build:
        ship(vm, scratch)
    try:
        if args.only != "controls":
            guard(vm)
        if args.only != "guard":
            if args.only == "controls":
                setup(vm)
            controls(vm)
    finally:
        if not args.keep:
            vm.guest("peer-off", check=False)
            vm.guest("teardown", check=False)
    say("phase8_rollback_reconcile: PASS; the recovery copy worked with every protection in, and each cut protection let its case go wrong")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"phase8_rollback_reconcile: FAIL: {error}", file=sys.stderr)
        sys.exit(1)
