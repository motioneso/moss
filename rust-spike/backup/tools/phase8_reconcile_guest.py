#!/usr/bin/env python3
"""Runs inside the phase8_rollback_reconcile VM. Not meant for a developer's own computer.

Builds on phase8_rollback_guest.py (same state file, same stack, same import and freeze steps).
Extra commands:
  source-recon        like source, but the old app and worker reach a recording fake Google peer, and two
                      connector accounts and three queued jobs are planted before the export
  peer-on | peer-off  the recording HTTPS peer (a systemd unit; log in /var/tmp/p8r/peer.log)
  peer-log            print the peer log
  rust-plant NAME     Rust finishes the send job, is part-way through another, and rotates one token
  prepare NAME --bin B | accept NAME --bin B   the two recovery steps (accept reads the digest from prepare)
  reset-recovery NAME remove the recovery copy and put the receipt back to fenced
  later-sync          queue one more sync job for the second account, like the next scheduled sweep
  recovery-state      JSON about the recovery copy: planted job rows, account statuses, containers
  originals           JSON: are any of the old containers running
  reboot-check NAME   try every way to start an old container; print what started
"""
import json
import os
import subprocess
import sys
import time
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import phase8_rollback_guest as g  # noqa: E402
from phase8_rollback_guest import BIN, ROOT, Stack, command, dest, expect, load, old_digest, save, sh  # noqa: E402

PEER = ROOT / "peer.py"
PEER_LOG = ROOT / "peer.log"
HOSTS = ["oauth2.googleapis.com", "www.googleapis.com", "gmail.googleapis.com"]
USER_A = "14da8cd7-d1ef-4d4a-a7a0-595ace14f001"
USER_B = "24da8cd7-d1ef-4d4a-a7a0-595ace14f001"
SEND_JOB = "7a000000-0000-4000-8000-000000000001"
UNSURE_JOB = "7a000000-0000-4000-8000-000000000002"
PEER_SOURCE = r'''
import json, ssl, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
LOG = sys.argv[1]
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def note(self, what):
        with open(LOG, "a") as f:
            f.write(f"{time.time():.1f} {what}\n")
    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_POST(self):
        n = int(self.headers.get("content-length") or 0)
        body = self.rfile.read(n).decode()
        if self.path.startswith("/token"):
            refresh = [p.split("=", 1)[1] for p in body.split("&") if p.startswith("refresh_token=")]
            self.note(f"refresh {refresh[0] if refresh else '-'}")
            if refresh and refresh[0].startswith("STALE"):
                return self.reply(400, {"error": "invalid_grant"})
            return self.reply(200, {"access_token": "REFRESHED-ACCESS", "expires_in": 3600, "token_type": "Bearer"})
        self.note(f"post {self.path} {self.headers.get('authorization', '-')}")
        self.reply(200, {})
    def do_GET(self):
        self.note(f"get {self.path.split('?')[0]} {self.headers.get('authorization', '-')}")
        self.reply(200, {"items": [], "messages": [], "resultSizeEstimate": 0})
srv = ThreadingHTTPServer(("0.0.0.0", 443), H)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(sys.argv[2], sys.argv[3])
srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
srv.serve_forever()
'''


def peer_on():
    PEER.write_text(PEER_SOURCE)
    cert, key = ROOT / "peer.crt", ROOT / "peer.key"
    if not cert.exists():
        sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", cert, "-days", "2", "-subj", "/CN=peer",
           "-addext", "subjectAltName=" + ",".join(f"DNS:{h}" for h in HOSTS))
    PEER_LOG.write_text("")
    sh("sudo", "systemctl", "stop", "p8r-peer.service", check=False)
    sh("sudo", "systemd-run", "--unit", "p8r-peer", "--property=Restart=always", "/usr/bin/python3", "-I", PEER, PEER_LOG, cert, key)
    time.sleep(2)
    print("peer-on: ok", flush=True)


def peer_off():
    sh("sudo", "systemctl", "stop", "p8r-peer.service", check=False)
    sh("sudo", "systemctl", "reset-failed", "p8r-peer.service", check=False)


def secrets_script(key, rotate):
    return f'''
import {{ createConnectorSecretCipher }} from "/app/packages/connectors/src/crypto.ts";
const c = createConnectorSecretCipher();
const base = {{ kind: "google-oauth", clientId: "synthetic-client", clientSecret: "synthetic-secret",
  grantedScopes: ["https://www.googleapis.com/auth/calendar", "https://www.googleapis.com/auth/gmail.modify"] }};
const far = new Date(Date.now() + 86400e3 * 30).toISOString();
const past = new Date(Date.now() - 86400e3).toISOString();
console.log(JSON.stringify({{
  a: c.encryptJson({{ ...base, accessToken: "A-ACCESS", refreshToken: "A-REFRESH", tokenExpiry: far }}),
  b: c.encryptJson({{ ...base, accessToken: "B-OLD-ACCESS", refreshToken: "STALE-B-REFRESH", tokenExpiry: past }}),
  rotated: c.encryptJson({{ ...base, accessToken: "B-NEW-ACCESS", refreshToken: "ROTATED-B-REFRESH", tokenExpiry: far }}),
}}));
'''


def envelopes(state):
    cfg = json.loads(Path(state["compose"]).read_text())
    key = cfg["services"]["app"]["environment"]["JARVIS_CONNECTOR_SECRET_KEY"]
    script = ROOT / "enc.ts"
    script.write_text(secrets_script(key, False))
    r = sh("docker", "run", "--rm", "-w", "/app", "-v", f"{script}:/app/enc.ts:ro", "-e", f"JARVIS_CONNECTOR_SECRET_KEY={key}",
           "--entrypoint", "node_modules/.bin/tsx", state["image"], "enc.ts")
    script.unlink()
    return json.loads(r.stdout.decode().strip().splitlines()[-1])


def plant(stack, state):
    """Two Google accounts and three queued old-app jobs, written while the old app and worker are stopped."""
    env = envelopes(state)
    state["rotated"] = env["rotated"]
    sql = f"""
INSERT INTO app.connector_accounts(id, provider_id, owner_user_id, scopes, status, encrypted_secret)
 VALUES ('1a000000-0000-4000-8000-00000000000a','google','{USER_A}', ARRAY['https://www.googleapis.com/auth/calendar'], 'active', $j${json.dumps(env['a'])}$j$::jsonb),
        ('1a000000-0000-4000-8000-00000000000b','google','{USER_B}', ARRAY['https://www.googleapis.com/auth/calendar'], 'active', $j${json.dumps(env['b'])}$j$::jsonb);
INSERT INTO pgboss.job(id, name, data, state, retry_count, retry_limit, start_after)
 VALUES ('{SEND_JOB}', 'connectors.google-sync', '{{"actorUserId":"{USER_A}","kind":"google-sync","trigger":"manual"}}', 'created', 0, 2, now() - interval '1 hour'),
        ('{UNSURE_JOB}', 'connectors.google-sync', '{{"actorUserId":"{USER_A}","kind":"google-sync","trigger":"manual"}}', 'retry', 1, 3, now() - interval '1 hour');
"""
    stack.sql(sql)


def source_recon():
    ROOT.mkdir(exist_ok=True)
    scratch = ROOT / ("stack-" + uuid.uuid4().hex[:8])
    scratch.mkdir(mode=0o755)
    stack = Stack(scratch)
    stack.extra_env = {"NODE_TLS_REJECT_UNAUTHORIZED": "0"}
    stack.extra_hosts = [f"{h}:host-gateway" for h in HOSTS]
    stack.setup()
    runtime = json.loads(stack.file.read_text())["services"]["app"]["environment"]
    seed = command([BIN / "docker-import-fixture", "seed"], data=json.dumps(runtime).encode()).stdout
    stack.sql(seed.decode())
    second = USER_B
    command(["docker", "exec", "-i", stack.container("app"), "sh", "-c",
             f"mkdir -p /data/vaults/{second}; cat > /data/vaults/{second}/attachment.bin"], data=os.urandom(16384))
    app, worker, db = (stack.container(s) for s in ("app", "worker", "postgres"))
    command(["docker", "stop", app, worker])
    state = {"project": stack.project, "scratch": str(scratch), "compose": str(stack.file), "ids": [app, worker, db],
             "port": stack.port, "image": os.environ.get("PHASE7_DOCKER_IMAGE", "ghcr.io/motioneso/moss:edge")}
    plant(stack, state)
    plan = {"project": stack.project, "database": "jarv1s", "postgres": db, "writers": [app, worker],
            "externalSupervisorsDisabled": True,
            "credentialsNotCarried": [{"kind": "fixture-cli-session", "reason": "sign in again on the new computer"}],
            "mounts": [{"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                       {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same source vault"}]}
    state["digest"] = old_digest(state)
    archive = scratch / "move.mossbak"
    result, words = stack.run_export(plan, archive)
    if result.returncode:
        raise RuntimeError("export refused: " + json.loads(result.stdout).get("error", "unknown"))
    src = ROOT / "src"
    g.shutil_rm(src)
    src.mkdir()
    (src / "move.mossbak").write_bytes(archive.read_bytes())
    (src / "words").write_bytes(words)
    (src / "words").chmod(0o600)
    state["receipt"] = str(archive.with_suffix(".fence.json"))
    receipt = json.loads(Path(state["receipt"]).read_text())
    expect("originalDigest" in receipt, "the receipt records the old data digest")
    save(state)
    print("source-recon: ok", flush=True)


def old_psql(sql, db=None):
    state = load()
    return sh("docker", "exec", "-i", db or state["ids"][2], "psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", "jarv1s", data=sql.encode()).stdout.decode().strip()


def rust_plant(name):
    state = load()
    envfile = ROOT / "rotated.json"
    envfile.write_text(json.dumps(state["rotated"]))
    r = sh(BIN / "docker-import-fixture", "rust-plant", dest(name), g.PG, envfile, SEND_JOB, UNSURE_JOB, USER_B, check=False)
    envfile.unlink()
    if r.returncode:
        print(r.stderr.decode()[-600:], file=sys.stderr)
        raise RuntimeError("rust-plant failed")
    print("rust-plant: ok " + r.stdout.decode().strip()[-200:], flush=True)


def recovery_names(state=None):
    f = json.loads(Path(g.load()["receipt"]).read_text())
    short = f["originalDigest"]["databaseContainer"][:12]
    return {k: f"moss-recovery-{short}-{k}" for k in ("db", "app", "worker")}


def run_bin(binary, *args):
    r = sh(binary, *args, check=False)
    out = r.stdout.decode().strip().splitlines()
    print(out[-1] if out else json.dumps({"ok": False, "error": r.stderr.decode()[-300:]}), flush=True)
    sys.exit(0 if r.returncode == 0 else 3)


def prepare(name, binary):
    state = load()
    r = sh(binary, "reconcile-prepare", state["receipt"], "--instance", dest(name), "--install", g.INSTALL, check=False)
    out = r.stdout.decode().strip().splitlines()
    line = out[-1] if out else json.dumps({"ok": False, "error": r.stderr.decode()[-300:]})
    print(line, flush=True)
    sys.exit(0 if r.returncode == 0 else 3)


def accept(name, binary):
    state = load()
    work = json.loads((dest(name) / "rollback-reconcile.json").read_text())
    run_bin(binary, "reconcile-accept", state["receipt"], "--instance", dest(name), "--install", g.INSTALL, "--digest", work["digest"])


def reset_recovery(name):
    state = load()
    names = recovery_names()
    sh("sh", "-c", "docker rm -f " + " ".join(names.values()) + " 2>/dev/null; docker network rm moss-recovery-" + names["db"].split("-")[2]
       + " 2>/dev/null; docker volume ls -q --filter name=moss-recovery | xargs -r docker volume rm -f", check=False)
    (dest(name) / "rollback-reconcile.json").unlink(missing_ok=True)
    g.refence(state)
    print("reset-recovery: ok", flush=True)


def later_sync():
    names = recovery_names()
    sql = (f"INSERT INTO pgboss.job(id, name, data, state, retry_limit, start_after) VALUES ('{uuid.uuid4()}', 'connectors.google-sync', "
           f"'{{\"actorUserId\":\"{USER_B}\",\"kind\":\"google-sync\",\"trigger\":\"manual\"}}', 'created', 0, now());")
    sh("docker", "exec", "-i", names["db"], "psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", "jarv1s", data=sql.encode())
    print("later-sync: ok", flush=True)


def recovery_state():
    names = recovery_names()
    db = names["db"]
    running = lambda n: sh("docker", "inspect", "-f", "{{.State.Running}}", n, check=False).stdout.strip() == b"true"  # noqa: E731
    out = {"appRunning": running(names["app"]), "workerRunning": running(names["worker"])}
    if running(db):
        q = lambda s: sh("docker", "exec", "-i", db, "psql", "-XAt", "-U", "postgres", "-d", "jarv1s", "-c", s).stdout.decode().strip()  # noqa: E731
        out["jobs"] = {r.split("|")[0]: r.split("|")[1:] for r in q("SELECT id, state, coalesce(started_on::text,''), start_after::text FROM pgboss.job WHERE id IN ('%s','%s')" % (SEND_JOB, UNSURE_JOB)).splitlines()}
        out["accounts"] = {r.split("|")[0]: r.split("|")[1] for r in q("SELECT owner_user_id, status FROM app.connector_accounts").splitlines()}
    print(json.dumps(out), flush=True)


def originals():
    state = load()
    run = [c for c in state["ids"] if sh("docker", "inspect", "-f", "{{.State.Running}}", c, check=False).stdout.strip() == b"true"]
    print(json.dumps({"running": len(run)}), flush=True)


def reboot_check():
    state = load()
    # Docker start policies apply at daemon start; report what is running now.
    originals()


def main():
    c = sys.argv[1]
    rest = sys.argv[2:]
    bin_ = rest[rest.index("--bin") + 1] if "--bin" in rest else None
    name = rest[0] if rest and not rest[0].startswith("--") else None
    if c == "source-recon":
        source_recon()
    elif c == "peer-on":
        peer_on()
    elif c == "peer-off":
        peer_off()
    elif c == "peer-log":
        print(PEER_LOG.read_text() if PEER_LOG.exists() else "", end="")
    elif c == "rust-plant":
        rust_plant(name)
    elif c == "prepare":
        prepare(name, bin_)
    elif c == "accept":
        accept(name, bin_)
    elif c == "reset-recovery":
        reset_recovery(name)
    elif c == "later-sync":
        later_sync()
    elif c == "recovery-state":
        recovery_state()
    elif c == "originals":
        originals()
    elif c == "reboot-check":
        reboot_check()
    elif c == "teardown":
        peer_off()
        sh("sh", "-c", "docker ps -aq --filter label=moss-recovery=1 | xargs -r docker rm -f; docker network ls -q --filter name=moss-recovery | xargs -r docker network rm; "
           "docker volume ls -q --filter name=moss-recovery | xargs -r docker volume rm -f", check=False)
        g.teardown()
    else:
        g.main()


if __name__ == "__main__":
    main()
