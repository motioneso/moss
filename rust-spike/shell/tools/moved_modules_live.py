#!/usr/bin/env python3
"""Host proof that a moved install's first start installs the modules it was carrying.

Usage: moved_modules_live.py WORK INSTALL SERVER FIXTURE PORT

INSTALL is an unpacked install (moss-db, postgres, schema). SERVER is a moss-server built with
the real compiled bundle. FIXTURE is the launcher's instance-fixture example. Each case makes
a fresh instance with its own bundled database, drops the moved-modules marker beside it, starts
the real server with the real database program, signs the owner up and checks the result.

Cases
  moved     marker lists tasks, finance and meals. Finance and meals install, the marker goes,
            a module route answers and one job kind runs.
  control   no marker. Finance and meals stay uninstalled (the marker is what installs them).
  failing   the database program fails. Nothing installs and the marker stays. A restart with
            the real program installs them and clears the marker.
"""
import json
import os
import secrets
import shutil
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "rust-spike/cutover/parity"))
import parity_core as core  # noqa: E402

INSTALL = None
MARKER = "moved-modules.json"


def database(install, folder, verb):
    root = folder / "database"
    if verb == "up":
        log = open(folder / "database.log", "ab")
        proc = subprocess.Popen([install / "moss-db", "up", "--root", root, "--pg", install / "postgres",
                                 "--repo", install / "schema"], stdout=log, stderr=log, stdin=subprocess.DEVNULL)
        for _ in range(120):
            probe = subprocess.run([install / "moss-db", "credentials", "--module-install", "--root", root],
                                   capture_output=True)
            if probe.returncode == 0 and b"install_url" in probe.stdout:
                return proc
            time.sleep(1)
        raise AssertionError("database did not come up")
    subprocess.run([install / "moss-db", "stop", "--root", root], capture_output=True, timeout=60)


def start_server(server, folder, db_program, log):
    env = {"PATH": os.environ["PATH"], "MOSS_DB_PROGRAM": str(db_program), "HOME": str(folder / "home")}
    (folder / "home").mkdir(exist_ok=True)
    return subprocess.Popen([server, "serve", "--instance", str(folder), "--web", str(INSTALL / "web")], env=env,
                            stdout=log, stderr=log, stdin=subprocess.DEVNULL)


def catalog(client):
    status, body = client.call("GET", "/api/modules/catalog-view")
    if status != 200:
        return status, set()
    return status, {m["id"] for m in body["modules"] if m["installedVersion"] and m["enabled"]}


def wait_catalog(client, seconds):
    end = time.monotonic() + seconds
    status = 0
    while time.monotonic() < end:
        try:
            status, ids = catalog(client)
        except Exception:
            status, ids = 0, set()
        if status == 200 and ids:
            return ids
        time.sleep(2)
    return None


def make_instance(work, install, fixture, port, name, marker):
    folder = work / name
    subprocess.run([fixture, install, folder, str(port)], check=True, capture_output=True)
    if marker is not None:
        (folder / MARKER).write_text(json.dumps(marker))
    return folder


def case(work, install, server, fixture, port, name, marker, db_program):
    folder = make_instance(work, install, fixture, port, name, marker)
    db = database(install, folder, "up")
    log = open(folder / "server.log", "ab")
    proc = start_server(server, folder, db_program, log)
    ca = folder / "tls/certificate.pem"
    try:
        for _ in range(60):
            assert proc.poll() is None, "server exited at start"
            if (folder / "tls/certificate.pem").exists():
                try:
                    c = core.Client(f"https://localhost:{port}", ca)
                    if c.call("GET", "/api/hello")[0] == 200:
                        break
                except Exception:
                    pass
            time.sleep(1)
        acct = {"name": "Moved", "email": "moved@example.test", "password": secrets.token_urlsafe(24)}
        status, body = c.call("POST", "/api/auth/sign-up/email", acct)
        assert status == 200, f"sign-up returned HTTP {status}"
        return folder, c, proc, db, acct, ca
    except BaseException:
        proc.terminate()
        database(install, folder, "stop")
        raise


def finish(install, folder, proc, db):
    proc.terminate()
    try:
        proc.wait(30)
    except subprocess.TimeoutExpired:
        proc.kill()
    database(install, folder, "stop")
    db.wait(60)


def main(work, install, server, fixture, port):
    work, install, server, fixture = (Path(p).resolve() for p in (work, install, server, fixture))
    global INSTALL
    INSTALL = install
    real = install / "moss-db"
    results = []

    # moved
    folder, c, proc, db, _acct, _ca = case(work, install, server, fixture, port, "moved",
                                            ["tasks", "finance", "meals"], real)
    try:
        ids = wait_catalog(c, 300)
        assert ids, "moved: modules never came up"
        assert {"tasks", "finance", "meals"} <= ids, f"moved: installed set is {sorted(ids)}"
        assert not (folder / MARKER).exists(), "moved: marker was not cleared"
        results.append(f"moved: installed {sorted(ids)}; marker cleared")
        kinds = core.server_job_kinds(c)
        status, why = core.job_tasks_deferred_status(c, {})
        assert status == core.PASS, f"moved: job did not run: {why}"
        results.append(f"moved: tasks route answered, job kind tasks:tasks-deferred-status ran ({len(kinds)} kinds listed)")
        status, _body = c.call("GET", "/api/m/finance/accounts")
        results.append(f"moved: optional module finance route answers HTTP {status}")
    finally:
        finish(install, folder, proc, db)

    # control
    folder, c, proc, db, _acct, _ca = case(work, install, server, fixture, port, "control", None, real)
    try:
        ids = wait_catalog(c, 300)
        assert ids, "control: modules never came up"
        assert not ({"finance", "meals"} & ids), f"control: optional modules installed without the marker: {sorted(ids)}"
        results.append(f"control: no marker, installed {sorted(ids)} (finance and meals absent)")
    finally:
        finish(install, folder, proc, db)

    # failing, then a restart with the real program
    failing = work / "failing-db-program.sh"
    failing.write_text("#!/bin/sh\nexit 1\n")
    failing.chmod(0o700)
    folder, c, proc, db, acct, ca = case(work, install, server, fixture, port, "failing",
                                         ["finance", "meals"], failing)
    try:
        time.sleep(20)
        status, ids = catalog(c)
        assert status != 200 or not ({"finance", "meals"} & ids), "failing: modules installed with a failing database program"
        assert (folder / MARKER).exists(), "failing: marker was cleared after a failed install"
        results.append(f"failing: HTTP {status}, nothing installed, marker kept")
        proc.terminate()
        proc.wait(30)
        log = open(folder / "server.log", "ab")
        proc = start_server(server, folder, real, log)
        for _ in range(60):
            try:
                c = core.Client(f"https://localhost:{port}", ca)
                if c.call("GET", "/api/hello")[0] == 200:
                    break
            except Exception:
                pass
            time.sleep(1)
        s, _ = c.call("POST", "/api/auth/sign-in/email", {"email": acct["email"], "password": acct["password"]})
        assert s == 200, f"failing: sign-in after restart returned HTTP {s}"
        ids = wait_catalog(c, 300)
        assert ids and {"finance", "meals"} <= ids, f"failing: retry installed {sorted(ids or [])}"
        assert not (folder / MARKER).exists(), "failing: marker kept after the retry succeeded"
        results.append("failing: restart with the real program installed finance and meals and cleared the marker")
    finally:
        finish(install, folder, proc, db)

    print("\n".join(results))
    print("ALL PASS")


if __name__ == "__main__":
    main(*sys.argv[1:6])
