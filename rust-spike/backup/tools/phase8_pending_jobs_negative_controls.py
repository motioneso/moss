#!/usr/bin/env python3
"""Negative controls for phase8_pending_jobs: remove one guard at a time and require the proof to fail.

Each control edits the source, runs the full proof (which rebuilds both binaries), and checks that the
run exits non-zero with the expected assertion as its last line. Sources are restored in finally.
No bypass switch ships in the product code.
"""
import os
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
BACKUP = REPO / "rust-spike/backup/src/import/pending.rs"
RELEASE = REPO / "rust-spike/platform/jobs/src/import.rs"
RUNNER = Path(__file__).resolve().parent / "phase8_pending_jobs.py"

CONTROLS = [
    ("completion receipt ignored", BACKUP,
     "        _ if facts.receipt => (",
     "        _ if false && facts.receipt => (",
     "receipt_pending lands as suppressed"),
    ("in-flight non-idempotent job made ready", BACKUP,
     "        _ => (\n            NeedsReconciliation,",
     "        _ => (\n            ReadyOnActivation,",
     "in_flight_non_idempotent lands as needs-reconciliation"),
    ("unknown kind kept as ready history", BACKUP,
     "        return Ok((\n            VisibleHistory,\n            \"no Rust job kind yet",
     "        return Ok((\n            Suppressed,\n            \"no Rust job kind yet",
     "no_rust_kind lands as visible-history"),
    ("a job silently vanishes", BACKUP,
     "ORDER BY j.id\";",
     "ORDER BY j.id LIMIT 9\";",
     "every source job has exactly one import record"),
    ("payload kept on every row", BACKUP,
     "&stored_params(disposition, &data)",
     "&params(&data).to_string()",
     "only jobs that will run keep a payload"),
    ("receipt matches on key alone", BACKUP,
     "\n       AND c.singleton_key = j.singleton_key AND c.start_after = j.start_after AND c.data = j.data",
     "\n       AND c.singleton_key = j.singleton_key",
     "reused_key_pending lands as ready-on-activation"),
    ("release ignores disposition", RELEASE,
     "WHERE disposition = 'ready-on-activation' AND released_job_id IS NULL",
     "WHERE released_job_id IS NULL",
     "pending_jobs_fixture operation failed"),
    ("second import duplicates", BACKUP,
     " ON CONFLICT (source_installation, source_job_id) DO NOTHING\",",
     "\",",
     "a second import adds no duplicate record"),
    ("release uses a fresh key each time", RELEASE,
     ".enqueue(actor, &name, payload, ready.source_job_id, at)",
     ".enqueue(actor, &name, payload, Uuid::new_v4(), at)",
     "releasing again adds no duplicate job"),
]


def main():
    scratch = sys.argv[1:] and ["--scratch", sys.argv[1]] or []
    if scratch:
        Path(sys.argv[1]).mkdir(parents=True, exist_ok=True)
    def prove():
        return subprocess.run([sys.executable, "-I", str(RUNNER), *scratch],
                              capture_output=True, text=True, env=os.environ)
    baseline = prove()
    if baseline.returncode:
        raise RuntimeError("the unmodified pending-jobs proof must pass before mutation controls")
    print("ok: unmodified pending-jobs proof passes before mutation controls", flush=True)
    saved = {p: p.read_text() for p in {c[1] for c in CONTROLS}}
    failed = False
    try:
        for name, path, old, new, expected in CONTROLS:
            if os.environ.get("ONLY") and os.environ["ONLY"] not in name:
                continue
            if saved[path].count(old) != 1:
                raise RuntimeError(f"control '{name}' no longer matches the source")
            path.write_text(saved[path].replace(old, new))
            run = prove()
            path.write_text(saved[path])
            lines = (run.stdout + run.stderr).strip().splitlines()
            last = lines[-1] if lines else ""
            caught = run.returncode != 0 and expected in last
            print(f"{'ok' if caught else 'NOT CAUGHT'}: control '{name}' makes the proof fail (exit {run.returncode}); last line: {last[:160]}", flush=True)
            failed |= not caught
    finally:
        for path, text in saved.items():
            path.write_text(text)
    if failed:
        sys.exit(1)
    print("phase8_pending_jobs_negative_controls: PASS; sources restored", flush=True)


if __name__ == "__main__":
    main()
