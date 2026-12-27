#!/usr/bin/env python3
"""Stand-in for the Claude program in the live chat proof. Speaks the same stream protocol
for plain text turns and answers each one with a numbered line. No network, no credentials."""
import json
import sys

def texts(value):
    """Every piece of text inside a message, in order."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [t for v in value for t in texts(v)]
    if isinstance(value, dict):
        return [t for v in value.values() for t in texts(v)]
    return []


def report(message):
    """What this session was handed, for the summary proof. Empty unless the text carries a
    marker the proof planted, so the saved-chat proof's replies are unchanged."""
    text = "\n".join(texts(message.get("message")))
    if "WHAT-DID-I-HAND-OVER" not in text:
        return ""
    summary = text.split("<prior-context>", 1)[1].split("</prior-context>", 1)[0] if "<prior-context>" in text else ""
    rest = text.split("</prior-context>", 1)[1] if "</prior-context>" in text else text
    return (
        f" Summary block: {'yes' if summary else 'no'}."
        f" Early fact in summary: {'yes' if 'EARLY-FACT-TEAL' in summary else 'no'}."
        f" Early fact in replayed turns: {'yes' if 'EARLY-FACT-TEAL' in rest else 'no'}."
        f" Newest turn replayed: {'yes' if 'NEWEST-TURN-MARK' in rest else 'no'}."
        f" Handed tokens: {-(-len(text) // 4)}."
    )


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
        reply = f"Stand-in reply {turn}: I heard you. Replay: {'yes' if replayed else 'no'}.{report(message)}"
        print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": reply}]}}), flush=True)
        print(json.dumps({"type": "result", "is_error": False, "result": reply}), flush=True)
