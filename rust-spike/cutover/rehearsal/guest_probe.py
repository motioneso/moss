#!/usr/bin/env python3
"""guest_probe: try to reach the public internet from inside a VM. Prints one JSON line.

Only addresses that should never be reachable from the isolated rehearsal network are tried.
Exit 0 always; the host reads `reached`.
"""
import json
import socket
import sys

TARGETS = [("1.1.1.1", 443), ("8.8.8.8", 53), ("9.9.9.9", 443)]


def tcp(host, port):
    try:
        with socket.create_connection((host, port), timeout=4):
            return True
    except OSError:
        return False


def dns():
    try:
        socket.setdefaulttimeout(4)
        socket.getaddrinfo("example.com", 443)
        return True
    except OSError:
        return False


def main():
    tries = {f"{h}:{p}": tcp(h, p) for h, p in TARGETS}
    tries["dns"] = dns()
    print(json.dumps({"reached": any(tries.values()), "tries": tries}))


if __name__ == "__main__":
    main()
    sys.exit(0)
