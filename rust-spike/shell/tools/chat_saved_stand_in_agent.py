#!/usr/bin/env python3
"""Stand-in for the Claude program in the live chat proof. Speaks the same stream protocol
for plain text turns and answers each one with a numbered line. No network, no credentials."""
import json
import sys

turn = 0
for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    kind = message.get("type")
    if kind == "control_request":
        print(json.dumps({"type": "control_response", "response": {"subtype": "success", "request_id": message["request_id"], "response": {}}}), flush=True)
    elif kind == "user":
        turn += 1
        replayed = "<conversation>" in line and "hello from the proof" in line
        reply = f"Stand-in reply {turn}: I heard you. Replay: {'yes' if replayed else 'no'}."
        print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": reply}]}}), flush=True)
        print(json.dumps({"type": "result", "is_error": False, "result": reply}), flush=True)
