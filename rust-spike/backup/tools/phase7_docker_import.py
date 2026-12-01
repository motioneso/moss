#!/usr/bin/env python3
"""phase7_docker_import: published Docker source, native offline import, real worker canary.

Only generated fixture keys/words/data enter the disposable source artifact. Never feed a user
archive to these test-only binaries. Native macOS/Windows runs exercise the source-verification
port; Linux repeats with a live throwaway source and actual Docker fencing checks.
"""
import argparse
import json
import os
import secrets
import shutil
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
EXE = ".exe" if os.name == "nt" else ""


def build():
    subprocess.run(["cargo", "+1.95.0", "build", "--locked", "--manifest-path",
                    str(REPO / "rust-spike/Cargo.toml"), "-p", "moss-backup", "--bins"], check=True)


def binary():
    return Path(os.environ["CARGO_TARGET_DIR"]) / "debug" / ("docker-import-fixture" + EXE)


def source_archive(work, output, consume=None):
    from phase7_docker_export import Stack, command, expect
    work.mkdir(parents=True)
    output.mkdir(parents=True)
    stack = Stack(work)
    try:
        stack.setup()
        runtime = json.loads(stack.file.read_text())["services"]["app"]["environment"]
        seed = command([binary(), "seed"], data=json.dumps(runtime).encode()).stdout
        stack.sql(seed.decode())
        second = "24da8cd7-d1ef-4d4a-a7a0-595ace14f001"
        attachment = os.urandom(16384)
        command(["docker", "exec", "-i", stack.container("app"), "sh", "-c",
                 f"mkdir -p /data/vaults/{second}; cat > /data/vaults/{second}/attachment.bin"], data=attachment)
        app, worker, db = [stack.container(s) for s in ("app", "worker", "postgres")]
        plan = {"project": stack.project, "database": "jarv1s", "postgres": db,
                "writers": [app, worker], "externalSupervisorsDisabled": True,
                "credentialsNotCarried": [{"kind": "fixture-cli-session", "reason": "sign in again on the new computer"}],
                "mounts": [{"container": app, "target": "/data/vaults", "archive": "vault", "disposition": "transferred"},
                           {"container": worker, "target": "/data/vaults", "disposition": "reconstructed", "reason": "same source vault"}]}
        archive = work / "move.mossbak"
        result, words = stack.run_export(plan, archive)
        expect(result.returncode == 0 and bool(words), "published Docker source exports with test recovery words in a private pipe")
        stack.assert_fenced([app, worker, db])
        shutil.copyfile(archive, output / "move.mossbak")
        (output / "words").write_bytes(words)
        (output / "words").chmod(0o600)
        # Only synthetic bytes are archived for native-platform CI. No Compose file/environment
        # or private subprocess diagnostic is uploaded or printed.
        if consume:
            consume(output, True)
    finally:
        stack.close()


def prove(source, scratch, postgres, live=False):
    env = dict(os.environ, PHASE7_IMPORT_FREE_BYTES=str(shutil.disk_usage(scratch.parent).free))
    if live:
        env["PHASE7_IMPORT_LIVE_SOURCE"] = "1"
    else:
        env.pop("PHASE7_IMPORT_LIVE_SOURCE", None)
    # Diagnostics contain only fixed assertions and existing redacted backend errors.
    result = subprocess.run([binary(), "prove", source, scratch, postgres, REPO], env=env, timeout=1200)
    if result.returncode:
        raise AssertionError(f"native import runner exited {result.returncode}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--make-source", type=Path)
    parser.add_argument("--source", type=Path, default=os.environ.get("PHASE7_IMPORT_SOURCE"))
    parser.add_argument("--live-source", action="store_true")
    parser.add_argument("--postgres", type=Path, default=os.environ.get("PHASE7_BACKUP_POSTGRES"))
    parser.add_argument("--scratch", type=Path, default=os.environ.get("PHASE7_IMPORT_SCRATCH"))
    args = parser.parse_args()
    if not os.environ.get("RUSTUP_HOME") or not os.environ.get("CARGO_TARGET_DIR"):
        parser.error("explicit RUSTUP_HOME and task-owned CARGO_TARGET_DIR are required")
    if not args.scratch:
        parser.error("--scratch is required")
    scratch = args.scratch.resolve()
    if scratch.exists():
        parser.error("choose a new scratch folder; the runner never deletes a caller's existing folder")
    scratch.mkdir(parents=True)
    try:
        if not args.no_build:
            build()
        if args.make_source:
            source_archive(scratch / "source-stack", args.make_source.resolve())
        else:
            if not args.postgres:
                parser.error("--postgres is required")
            # macOS uses the preceding restore runner's tested disposable Keychain wrapper.
            keychain = None
            original_home = os.environ.get("HOME")
            if sys.platform == "darwin":
                from phase7_restore_new_machine import MacKeychain, machine_env
                env = machine_env(scratch / "keychain-home")
                os.environ.update(env)
                keychain = MacKeychain(env)
            try:
                if args.live_source:
                    source_archive(scratch / "source-stack", scratch / "live-source",
                                   lambda source, live: prove(source, scratch / "proof", args.postgres.resolve(), live))
                elif args.source:
                    prove(args.source.resolve(), scratch / "proof", args.postgres.resolve())
                else:
                    parser.error("--source or --live-source is required")
            finally:
                if keychain:
                    keychain.close()
                if original_home is not None:
                    os.environ["HOME"] = original_home
    finally:
        shutil.rmtree(scratch)


if __name__ == "__main__":
    main()
