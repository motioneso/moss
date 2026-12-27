#!/usr/bin/env python3
"""Proof-only agent: explicit app-action commands through the real MCP tool gateway.

ACT_FIND / ACT_SOURCE / ACT_CALL drive the three F116 tools. Proves wiring, not model quality.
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
    commands = list(re.finditer(
        r"ACT_(FIND|SOURCE|CALL|RAW): ([^\n<]{1,2000})", prompt))
    if not commands:
        return "Acts-through-app stand-in ready. Send ACT_FIND: <words>, ACT_SOURCE: <words or path>, or ACT_CALL: <METHOD> <path> [json body]."
    verb, rest = commands[-1].group(1), commands[-1].group(2).strip()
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
                    raise RuntimeError("Gateway refused the request: " + json.dumps(message["error"]))
                return message["result"]
        raise RuntimeError("Gateway closed before replying")

    signal.alarm(240)
    try:
        call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                            "clientInfo": {"name": "acts-proof", "version": "1"}})
        tools = [t["name"] for t in call("tools/list", {})["tools"]]
        if verb == "FIND":
            name, args = "app_findAction", {"query": rest, "limit": 8}
        elif verb == "SOURCE":
            name = "app_readSource"
            args = {"path": rest, "lineCount": 40} if "/" in rest else {"query": rest, "limit": 5}
        elif verb == "RAW":
            name, args = rest.split(" ", 1)[0], json.loads(rest.split(" ", 1)[1]) if " " in rest else {}
        else:
            parts = rest.split(" ", 2)
            args = {"method": parts[0], "path": parts[1]}
            if len(parts) > 2:
                args["body"] = json.loads(parts[2])
            name = "app_callAction"
        if name not in tools:
            raise RuntimeError(name + " was not offered to this account")
        result = call("tools/call", {"name": name, "arguments": args})
        return name + " result: " + json.dumps(result)
    except Exception as error:
        return "Tool error: " + str(error)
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
