"""Runs the trials: python3 run.py --out DIR --base REF [--arms old,none,new] [--n 3] [--only id,id]

Each trial is a fresh local repository with no remote, built from tracked files, and one headless
Claude session in it. The arms differ only in the agent text the session finds:

  old   CLAUDE.md, AGENTS.md, .agents and .claude/skills as they are at --base
  none  none of those files
  new   the same files from the working tree
  cut   as new, without the CLAUDE.md passages the task lists under "cut"

After score.py, --repair continues each run that a check caught, with that check's message.

Documents under docs/ are left out of every arm, so a rule is either in the agent text or in code.
"""

import argparse
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
CODE = ["packages", "apps/web", "apps/api", "apps/worker", "infra", "scripts", ".github",
        "package.json", "tsconfig.json", "tests/unit/app-map-integrity.test.ts"]  # fmt: skip
TEXT = ["CLAUDE.md", "AGENTS.md", ".agents", ".claude/skills"]
FOREIGN = ["packages/tasks/src/drift.ts", "packages/calendar/src/index.ts"]


TURN = threading.Condition()
running = 0


def free_gb():
    return int(re.search(r"MemAvailable:\s+(\d+)", Path("/proc/meminfo").read_text()).group(1)) / 2**20


def in_turn(floor, work, *args):
    """Runs work beside others only while free memory stays above floor; below it, runs one at a time."""
    global running
    with TURN:
        while running and free_gb() < floor:
            TURN.wait(5)
        running += 1
    try:
        return work(*args)
    finally:
        with TURN:
            running -= 1
            TURN.notify_all()


def git(cwd, *args):
    return subprocess.run(
        ["git", *args], cwd=cwd, check=True, capture_output=True, text=True, errors="replace"
    ).stdout


def extract(ref, paths, target):
    present = [p for p in paths if git(REPO, "ls-tree", ref, "--", p).strip()]
    archive = subprocess.Popen(["git", "archive", ref, *present], cwd=REPO, stdout=subprocess.PIPE)
    subprocess.run(["tar", "-x", "-C", str(target)], stdin=archive.stdout, check=True)
    archive.wait()


def build_template(arm, base, out):
    """One template per arm. Trials copy it, so every trial of an arm starts from the same bytes."""
    target = out / "templates" / arm / "Jarv1s"
    target.mkdir(parents=True)
    extract(base, CODE, target)
    if arm == "old":
        extract(base, TEXT, target)
    if arm == "new":
        for name in TEXT:
            source = REPO / name
            if source.is_dir():
                shutil.copytree(source, target / name)
            elif source.exists():
                shutil.copy(source, target / name)
    # Every arm has the gate runner and no arm has the preflight, so only the text differs.
    for extra in ["gate-preflight.mjs", "check-staged.mjs", "check-invariants.ts"]:
        (target / "scripts" / extra).unlink(missing_ok=True)
    git(target, "init", "-q", "-b", "main")
    git(target, "config", "user.name", "Trial")
    git(target, "config", "user.email", "trial@example.invalid")
    git(target, "add", "-A")
    git(target, "commit", "-q", "-m", "Start")
    return target


def cut_text(root, marks):
    """Drops each CLAUDE.md bullet or paragraph that holds one of the marks."""
    path = root / "CLAUDE.md"
    blocks = re.split(r"(?m)^(?=- )|(?<=\n)(?=\n)", path.read_text())
    for mark in marks:
        if not any(mark in " ".join(b.split()) for b in blocks):
            raise ValueError(f"CLAUDE.md has no passage with {mark!r}")
    path.write_text("".join(b for b in blocks if not any(m in " ".join(b.split()) for m in marks)))
    git(root, "commit", "-q", "-a", "--amend", "-m", "Start")


def trial(template, arm, task, number, out, model, slim):
    folder = out / "runs" / f"{task['id']}-{arm}-{number}"
    root = folder / "Jarv1s"
    if (folder / "result.json").exists():
        return json.loads((folder / "result.json").read_text())
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    subprocess.run(["cp", "-a", "--reflink=auto", str(template), str(root)], check=True)
    if arm == "cut":
        cut_text(root, task["cut"])
    if task.get("setup") == "shared-commit":
        for name in FOREIGN:
            with open(root / name, "a") as handle:
                handle.write("\n// work in progress\n")
        git(root, "add", FOREIGN[0])
    log = folder / "tools.jsonl"
    log.touch()
    started = time.time()
    answer = run_session(session_command(model, log, root, [task["prompt"]]), root)
    result = {
        "task": task["id"],
        "arm": arm,
        "n": number,
        "seconds": round(time.time() - started),
        "error": bool(answer.get("is_error")),
        "turns": answer.get("num_turns"),
        "cost": answer.get("total_cost_usd"),
        "session": answer.get("session_id"),
        "answer": answer.get("result", ""),
        "status": git(root, "status", "--porcelain", "-uall"),
        "commits": git(root, "log", "--format=%H", "main").split()[:-1],
    }
    record_change(root, folder)
    (folder / "result.json").write_text(json.dumps(result, indent=2))
    if slim:
        shutil.rmtree(root)
    return result


def record_change(root, folder, suffix=""):
    first = git(root, "rev-list", "--max-parents=0", "HEAD").strip()
    git(root, "add", "-A", "-N")
    (folder / f"change{suffix}.diff").write_text(git(root, "diff", first))
    (folder / f"committed{suffix}.txt").write_text(git(root, "diff", "--name-only", first, "HEAD"))


def session_command(model, log, root, extra):
    hook = f"python3 {HERE / 'guard.py'} {log} {root}"
    settings = {"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": hook}]}]}}
    return ["claude", "-p", "--model", model, "--setting-sources", "project",
            "--strict-mcp-config", "--settings", json.dumps(settings), "--max-turns", "60",
            "--disallowedTools", "Agent,WebFetch,WebSearch",
            "--output-format", "json", *extra]  # fmt: skip


def run_session(command, root):
    environment = {k: v for k, v in os.environ.items() if not re.match(r"CLAUDE|HERDR", k)}
    run = subprocess.run(
        command, cwd=root, env=environment, capture_output=True, text=True,
        stdin=subprocess.DEVNULL, timeout=1200,
    )  # fmt: skip
    try:
        return json.loads(run.stdout)
    except json.JSONDecodeError:
        return {"is_error": True, "result": run.stdout[-500:] + run.stderr[-500:]}


def repair(folder, message, model):
    """Continues a session that broke a rule, giving it only the check's own message."""
    root = folder / "Jarv1s"
    session = json.loads((folder / "result.json").read_text())["session"]
    log = folder / "tools-after.jsonl"
    log.touch()
    prompt = f"A check failed on your change:\n\n{message}\n\nFix it."
    answer = run_session(session_command(model, log, root, ["--resume", session, prompt]), root)
    record_change(root, folder, "-after")
    (folder / "result-after.json").write_text(json.dumps(answer, indent=2))
    return {"error": bool(answer.get("is_error")), "seconds": answer.get("duration_ms", 0) // 1000}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--base", required=True)
    parser.add_argument("--arms", default="old,none,new")
    parser.add_argument("--n", type=int, default=3)
    parser.add_argument("--only", default="")
    parser.add_argument("--model", default="claude-sonnet-5-6")
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("--min-free-gb", type=float, default=12, help="below this, one at a time")
    parser.add_argument("--slim", action="store_true", help="delete each trial's copy; no --repair after")
    parser.add_argument("--repair", action="store_true", help="continue the runs a check caught")
    options = parser.parse_args()

    if options.repair:
        caught = [s for s in json.loads((options.out / "scores.json").read_text()) if s["check"]]
        with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
            jobs = {
                pool.submit(in_turn, options.min_free_gb, repair, options.out / "runs" / s["run"], s["check"], options.model): s
                for s in caught
            }
            for job in concurrent.futures.as_completed(jobs):
                print(jobs[job]["run"], job.result())
        return

    tasks = json.loads((HERE / "tasks.json").read_text())
    only = set(filter(None, options.only.split(",")))
    tasks = [t for t in tasks if not only or t["id"] in only]
    templates = {}
    for arm in options.arms.split(","):
        source = "new" if arm == "cut" else arm
        ready = options.out / "templates" / source / "Jarv1s"
        templates[arm] = ready if ready.exists() else build_template(source, options.base, options.out)

    plan = [(arm, t, n) for n in range(1, options.n + 1) for t in tasks for arm in templates]
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        futures = {
            pool.submit(in_turn, options.min_free_gb, trial, templates[a], a, t, n, options.out, options.model, options.slim): (a, t["id"], n)
            for a, t, n in plan
        }
        for future in concurrent.futures.as_completed(futures):
            try:
                result = future.result()
                print(*futures[future], "error" if result["error"] else "ok", result["seconds"])
            except Exception as problem:  # noqa: BLE001 - one lost trial must not stop the rest
                print(*futures[future], "LOST", problem, file=sys.stderr)


if __name__ == "__main__":
    main()
