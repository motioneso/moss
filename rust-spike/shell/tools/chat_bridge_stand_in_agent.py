#!/usr/bin/env python3
"""Proof-only agent: explicit Scratchpad commands through the real MCP tool gateway.

BRIDGE_READ reads the signed-in account's note. BRIDGE_APPEND: <one line> requests
an append, including the real approval flow. This proves wiring, not model quality.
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
    # Replayed history may contain older commands; only the latest command applies.
    commands = list(re.finditer(r"BRIDGE_READ|BRIDGE_APPEND: ([^\n<]{1,2000})", prompt))
    append = commands[-1].group(1) if commands else None
    if not commands:
        return "Bridge stand-in ready. Send BRIDGE_READ or BRIDGE_APPEND: <one line>."
    config = json.loads(sys.argv[sys.argv.index("--mcp-config") + 1])["mcpServers"]["moss"]
    gateway = subprocess.Popen(
        [config["command"], *config["args"]], env={**os.environ, **config["env"]},
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    sequence = 0

    def call(method, params):
        nonlocal sequence
        sequence += 1
        gateway.stdin.write(json.dumps({"jsonrpc": "2.0", "id": sequence,
                                       "method": method, "params": params}) + "\n")
        gateway.stdin.flush()
        for line in gateway.stdout:
            message = json.loads(line)
            if message.get("id") == sequence:
                if "error" in message:
                    raise RuntimeError("Bridge gateway refused the request")
                return message["result"]
        raise RuntimeError("Bridge gateway closed before replying")

    signal.alarm(240)
    try:
        call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                            "clientInfo": {"name": "bridge-proof", "version": "1"}})
        tools = call("tools/list", {})["tools"]
        name = "scratchpad_append" if append else "scratchpad_read"
        if not any(tool["name"] == name for tool in tools):
            raise RuntimeError("Scratchpad tool was not offered to this account")
        result = call("tools/call", {"name": name,
                                     "arguments": {"text": append.strip()} if append else {}})
        return "Bridge result: " + json.dumps(result)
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
