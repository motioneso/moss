#!/usr/bin/env python3
"""Scratch-HOME herdr-task stand-in.

Under an isolated scratch HOME the real herdr-task refuses to call hc (to protect the real
window), and its hc calls would point at the real service anyway. This wrapper keeps the
scratch task store true for the actions the scratch herdr service and scratch agents use:
start, resume, ready, accept, comment, reject, hold, unhold. Its hc calls (hc run) use the scratch env it
is given. Every other read-only command is delegated to the real herdr-task with --snapshot
when needed so it never asks hc.
"""
import glob
import json
import os
import pwd
import subprocess
import sys
import time

args = sys.argv[1:]
verb = args[0] if args else ""
HOME = os.environ.get("HOME", "")
REAL_HOME = pwd.getpwuid(os.getuid()).pw_dir
REAL = os.path.join(REAL_HOME, ".local", "bin", "herdr-task")
CLAUDE = os.path.join(HOME, "bin", "claude")
TASKS = os.path.join(HOME, ".herdr", "tasks")


def stores():
    return sorted(glob.glob(os.path.join(TASKS, "*.json")))


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def save(path, data):
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
    os.replace(tmp, path)


def ref_of(data, t):
    if t.get("ref"):
        return t["ref"]
    prefix = data.get("prefix", "")
    return f"{prefix}-{t['id']}" if prefix else str(t["id"])


def find(ref=None, me=None):
    for path in stores():
        try:
            data = load(path)
        except Exception:
            continue
        if not isinstance(data.get("tasks"), list):
            continue
        for t in data["tasks"]:
            if ref is not None and ref_of(data, t) == ref:
                return path, data, t
            if me and any(a.get("address") == me for a in t.get("agents", [])):
                return path, data, t
            if me and t.get("id") is not None and os.environ.get("HERDR_TASK_ID") == str(t.get("id")):
                return path, data, t
    return None, None, None


def flag(name, default=None):
    if name in args:
        i = args.index(name)
        if i + 1 < len(args):
            return args[i + 1]
    return default


def positional():
    out = []
    i = 1
    while i < len(args):
        a = args[i]
        if a == "--":
            out.extend(args[i + 1:])
            break
        if a.startswith("--"):
            if "=" not in a and a not in ("--now", "--here", "--worktree", "--json", "--bg"):
                i += 1
            i += 1
            continue
        out.append(a)
        i += 1
    return out


def launch(path, data, t):
    folder = data.get("folder") or t.get("folder") or HOME
    space = t.get("space") or data.get("space") or ""
    prefix = data.get("prefix", "")
    key = t.get("key") or (f"{data.get('name', 'scratch')}#{t['id']}")
    model = flag("--model") or t.get("model") or "claude-haiku-5-5"
    name = f"w{t['id']}-{int(time.time() * 1000) % 100000}"
    cmd = ["hc", "run", "--json", "--bg", "--no-parent", "--name", name, "--cwd", folder,
           "--label", f"herdr.task={key}"]
    if space:
        cmd += ["--label", f"herdr.space={space}"]
    cmd += ["--", CLAUDE, "--model", model, "--effort", "low"]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    addr = ""
    try:
        j = json.loads(r.stdout)
        addr = j.get("address") or j.get("terminal") or ""
    except Exception:
        addr = r.stdout.strip().split()[-1] if r.stdout.strip() else ""
    if not addr:
        print(json.dumps({"error": (r.stderr or r.stdout).strip() or "hc run failed"}))
        sys.exit(1)
    t.setdefault("agents", []).append({
        "address": addr, "agent": "claude",
        "argv": [CLAUDE, "--model", model, "--effort", "low"],
        "at": int(time.time() * 1000),
    })
    t["state"] = "running"
    t.pop("ready_at", None)
    t.pop("summary", None)
    t["model"] = model
    save(path, data)
    prompt = t.get("prompt") or ""
    if prompt:
        time.sleep(4)
        subprocess.run(["hc", "send", addr, prompt], capture_output=True, text=True, timeout=30)
    return addr


def now():
    return int(time.time() * 1000)


if verb in ("start", "resume"):
    pos = positional()
    ref = pos[0] if pos else None
    path, data, t = find(ref=ref)
    if not t:
        print(json.dumps({"error": "task not found"}))
        sys.exit(1)
    addr = launch(path, data, t)
    print(json.dumps({"ok": True, "ref": ref_of(data, t), "terminal": addr, "state": "running"}))

elif verb in ("ready", "accept", "comment", "reject", "done"):
    pos = positional()
    ref = pos[0] if pos else None
    me = os.environ.get("HC_TERMINAL_ID")
    path, data, t = find(ref=ref) if ref else (None, None, None)
    if not t and me:
        path, data, t = find(me=me)
    if not t:
        # a task's own agent may say ready with no id and the env var set under another name
        path, data, t = find(ref=ref)
    if not t and not ref:
        for p in stores():
            try:
                d = load(p)
            except Exception:
                continue
            for x in d.get("tasks", []):
                if x.get("state") in ("running", "queued", "todo") and x.get("space"):
                    path, data, t = p, d, x
                    break
            if t:
                break
    if not t:
        print(json.dumps({"error": "task not found"}))
        sys.exit(1)
    if verb == "ready":
        t["state"] = "ready"
        t["ready_at"] = now()
        t["summary"] = " ".join((flag("--summary") or "done").split())
        if flag("--details"):
            t["details"] = flag("--details")
        if flag("--proof"):
            t["proof"] = {"id": flag("--proof"), "title": "Proof"}
    elif verb in ("accept", "done"):
        t["state"] = "done"
        t["done_at"] = t["accepted_at"] = now()
    elif verb == "comment":
        text = " ".join(pos) if pos else (flag("--text") or "")
        t.setdefault("notes", []).append({"at": now(), "by": "person", "text": "Comment: " + text})
    elif verb == "reject":
        text = " ".join(pos) if pos else (flag("--text") or "")
        t.setdefault("notes", []).append({"at": now(), "by": "person", "text": "Send back: " + text})
        t["state"] = "running"
        t.pop("ready_at", None)
    save(path, data)
    print(json.dumps({"ok": True, "ref": ref_of(data, t), "state": t.get("state")}))

elif verb in ("hold", "unhold"):
    pos = positional()
    path, data, t = find(ref=pos[0] if pos else None)
    if not t:
        print(json.dumps({"error": "task not found"}))
        sys.exit(1)
    if verb == "hold":
        t["on_hold"] = now()
    else:
        t.pop("on_hold", None)
    save(path, data)
    print(json.dumps({"ok": True, "ref": ref_of(data, t), "state": t.get("state")}))

elif verb == "list" and "--json" in args:
    folder = flag("--folder") or os.getcwd()
    tasks = []
    for path in stores():
        try:
            data = load(path)
        except Exception:
            continue
        if not isinstance(data.get("tasks"), list):
            continue
        if os.path.realpath(data.get("folder", "")) != os.path.realpath(folder):
            continue
        for t in data["tasks"]:
            x = dict(t)
            x.setdefault("ref", ref_of(data, t))
            tasks.append(x)
    print(json.dumps({"folder": folder, "tasks": tasks}))

else:
    if verb == "show" and "--snapshot" not in args:
        cut = args.index("--") if "--" in args else len(args)
        args.insert(cut, "--snapshot")
    os.execv(REAL, ["herdr-task"] + args)
