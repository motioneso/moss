#!/usr/bin/env python3
"""Stand-in for the Claude program in the live recall proof. Replies with what the prompt held."""
import json
import sys

for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    kind = message.get("type")
    if kind == "control_request":
        print(json.dumps({"type": "control_response", "response": {"subtype": "success", "request_id": message["request_id"], "response": {}}}), flush=True)
    elif kind == "user":
        has_block = "<memory>" in line
        reply = (
            f"Prompt held a memory block: {'yes' if has_block else 'no'}."
            f" Biscuit: {'yes' if 'Biscuit' in line else 'no'}."
            f" Mittens: {'yes' if 'Mittens' in line else 'no'}."
        )
        print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": reply}]}}), flush=True)
        print(json.dumps({"type": "result", "is_error": False, "result": reply}), flush=True)
