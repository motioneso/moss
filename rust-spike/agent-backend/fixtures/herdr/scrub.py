#!/usr/bin/env python3
"""Turns raw recorded frames into a shareable fixture. Every string comes from an allowlist or is replaced.
Usage: scrub.py <raw.jsonl> <out.jsonl>   (raw frames from record.ts; never commit the raw file)"""
import json, re, sys

raw = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
hello = next(f for f in raw if f["type"] == "hello")
snap = [f for f in raw if f["type"] == "snapshot"][-1]["snapshot"]
chats = [f["chat"] for f in raw if f["type"] == "chat"]

mach = {}
def m(name):
    return mach.setdefault(name, f"machine-{chr(97+len(mach))}")
space = {}
for i, p in enumerate(snap["places"]):
    space[p["id"]] = f"space-{i+1}"
chat_keys = {c["key"] for c in chats}
want_tasks = [t for t in snap["tasks"] if t.get("agent") and t["agent"]["chat"] in chat_keys]
by_status = {}
for t in snap["tasks"]:
    if t in want_tasks: continue
    by_status.setdefault(t["status"], []).append(t)
picked = list(want_tasks)
for st, ts in by_status.items():
    picked += ts[:3]
tref = {}
for i, t in enumerate(picked):
    tref[t["id"]] = f"T-{i+1}"
keymap = {}
for p in snap["places"]:
    keymap[p["chat"]] = f"p:{space[p['id']]}"
for t in picked:
    if t.get("agent"): keymap[t["agent"]["chat"]] = f"{tref[t['id']]}/worker"

out_places = []
for p in snap["places"]:
    w = p.get("where") or ""
    sid = space[p["id"]]
    out_places.append({"id": sid, "name": f"Space {sid[6:]}", "machine": m(p["machine"]), "chat": keymap[p["chat"]],
        "status": p["status"], "where": f"~/{sid}" if w.startswith("~") else f"/srv/{sid}",
        "assistantTab": {"live": bool(p.get("assistantTab", {}).get("live"))}})
out_tasks = []
for t in picked:
    o = {"id": tref[t["id"]], "name": f"Task title {tref[t['id']][2:]}", "status": t["status"], "place": space[t["place"]]}
    if t.get("sub"): o["sub"] = f"Status line {tref[t['id']][2:]}"
    for k in ("at", "doneAt"):
        if t.get(k): o[k] = t[k]
    if t.get("report", {}).get("progress") is not None: o["report"] = {"progress": t["report"]["progress"]}
    if t.get("facts"): o["facts"] = f"Facts line {tref[t['id']][2:]}"
    if t.get("agent"): o["agent"] = {"chat": keymap[t["agent"]["chat"]]}
    out_tasks.append(o)
# The live data held no needs-you or queued task, so these two rows are written by hand.
out_tasks.append({"id": "T-900", "name": "Synthetic needs-you task", "status": "need", "place": "space-1", "sub": "Waiting on a decision"})
out_tasks.append({"id": "T-901", "name": "Synthetic queued task", "status": "queued", "place": "space-1"})
if not any(t["status"] == "ready" for t in out_tasks):
    out_tasks.append({"id": "T-902", "name": "Synthetic ready task", "status": "ready", "place": "space-1", "agent": {"chat": "T-902/worker"}})
out_machines = [{"id": f"m:{m(x['machine'])}", "machine": m(x["machine"]), "name": "This computer" if x.get("here") else "Remote machine",
                 "status": x["status"], **({"here": True} if x.get("here") else {})} for x in snap["machines"]]
out_art = [{"id": f"art-{i+1}", "title": f"Artifact {i+1}", "place": space.get(a["place"], "space-1"), "at": a["at"], "by": f"T-{i+1} agent"}
           for i, a in enumerate(snap["artifacts"][:3])]
snap_out = {"machines": out_machines, "places": out_places, "tasks": out_tasks, "artifacts": out_art}

def msg(i, mm):
    o = {"id": re.sub(r"[A-Z]+-\d+", "T-1", mm["id"]), "who": mm["who"]}
    if mm.get("at"): o["at"] = mm["at"]
    if mm.get("file"): o["file"] = {"name": "file.txt", "path": "/x/file.txt"}
    elif mm.get("asked"): o["asked"] = mm["asked"]
    elif mm.get("news"): o["news"] = {"task": "T-1", "ref": "T-1", "mark": "other", "what": "update", "text": f"News line {i}"}
    elif mm.get("card"): o["card"] = {"title": "Card"}
    if mm.get("brief"): o["brief"] = {"label": "Task brief"}
    if mm.get("text") is not None: o["text"] = f"Message text {i}"
    return o
out_chats = []
for c in chats:
    msgs = c["messages"]
    keep = msgs[:8] + msgs[-8:] if len(msgs) > 16 else msgs
    out_chats.append({"key": keymap[c["key"]], "cli": c.get("cli", "claude"), "working": False,
                      "finished": bool(c.get("finished")), "messages": [msg(i, x) for i, x in enumerate(keep)]})
# Hand-written chats: one streaming turn, one with a file and a card.
out_chats.append({"key": "T-902/worker", "cli": "claude", "working": True, "messages": [
    {"id": "u1", "who": "you", "text": "Synthetic request", "at": 1700000000000},
    {"id": "a2", "who": "agent", "text": "Synthetic partial reply", "at": 1700000001000}]})
out_chats[0]["messages"] += [{"id": "f9", "who": "you", "file": {"name": "a.txt", "path": "/x/a.txt"}, "at": 1700000002000},
                              {"id": "c9", "who": "agent", "card": {"title": "Card"}}]
frames = [{"type": "hello", "version": hello["version"]}, {"type": "snapshot", "snapshot": snap_out}] + [{"type": "chat", "chat": c} for c in out_chats]
open(sys.argv[2], "w").write("\n".join(json.dumps(f) for f in frames) + "\n")
