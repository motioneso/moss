#!/usr/bin/env python3
"""Proof-only agent for the batched approval proof. BATCH_REJECT_ALL lists the pending
commitment suggestions through the real MCP tool gateway, then sends one reject call per
suggestion at the same time, as a model making parallel calls would.
"""
import json
import os
import re
import signal
import subprocess
import sys


def deadline(_signal, _frame):
    raise TimeoutError("bridge proof gateway deadline")


def texts(value):
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [text for item in value for text in texts(item)]
    if isinstance(value, dict):
        return [text for item in value.values() for text in texts(item)]
    return []


def tool_reply(prompt):
    mode = next((m for m in ("BATCH_REJECT_SEQ", "BATCH_REJECT_MANY", "BATCH_REJECT_ALL") if m in prompt), None)
    if mode is None:
        return "Batch stand-in ready. Send BATCH_REJECT_ALL, BATCH_REJECT_SEQ or BATCH_REJECT_MANY."
    config = json.loads(sys.argv[sys.argv.index("--mcp-config") + 1])["mcpServers"]["moss"]
    gateway = subprocess.Popen(
        [config["command"], *config["args"]], env={**os.environ, **config["env"]},
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    pending = {}

    def send(number, method, params):
        gateway.stdin.write(json.dumps({"jsonrpc": "2.0", "id": number,
                                       "method": method, "params": params}) + "\n")
        gateway.stdin.flush()

    def wait_for(numbers):
        results = {}
        for line in gateway.stdout:
            message = json.loads(line)
            number = message.get("id")
            if number in numbers:
                results[number] = message
                if len(results) == len(numbers):
                    return results
        raise RuntimeError("Gateway closed before replying")

    signal.alarm(900)
    try:
        send(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                               "clientInfo": {"name": "batch-proof", "version": "1"}})
        wait_for({1})
        send(2, "tools/call", {"name": "commitments_list", "arguments": {}})
        listing = wait_for({2})[2]
        ids = list(dict.fromkeys(re.findall(
            r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", json.dumps(listing))))
        if mode == "BATCH_REJECT_MANY":
            send(100, "tools/call", {"name": "commitments_rejectMany", "arguments": {"candidateIds": ids}})
            done = wait_for({100}) if ids else {}
        elif mode == "BATCH_REJECT_SEQ":
            # One call at a time, each waiting for its answer, as a model does.
            done = {}
            for n, candidate in enumerate(ids, start=100):
                send(n, "tools/call", {"name": "commitments_reject", "arguments": {"candidateId": candidate}})
                done.update(wait_for({n}))
        else:
            for n, candidate in enumerate(ids, start=100):
                send(n, "tools/call", {"name": "commitments_reject", "arguments": {"candidateId": candidate}})
            done = wait_for(set(range(100, 100 + len(ids)))) if ids else {}
        refused = sum(1 for m in done.values() if "error" in m or m.get("result", {}).get("isError"))
        return f"Batch result: asked to reject {len(ids)} suggestions; {len(ids) - refused} done, {refused} refused."
    finally:
        signal.alarm(0)
        gateway.stdin.close()
        try:
            gateway.wait(timeout=5)
        except subprocess.TimeoutExpired:
            gateway.kill()
            gateway.wait()


def main():
    signal.signal(signal.SIGALRM, deadline)
    for line in sys.stdin:
        message = json.loads(line)
        if message.get("type") == "control_request":
            print(json.dumps({"type": "control_response", "response": {
                "subtype": "success", "request_id": message["request_id"], "response": {}}}), flush=True)
        elif message.get("type") == "user":
            reply = tool_reply("\n".join(texts(message.get("message"))))
            print(json.dumps({"type": "assistant", "message": {"content": [
                {"type": "text", "text": reply}]}}), flush=True)
            print(json.dumps({"type": "result", "is_error": False, "result": reply}), flush=True)


if __name__ == "__main__":
    main()
