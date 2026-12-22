#!/usr/bin/env python3
"""Private fake ufw for local module fixtures; never invokes an OS firewall."""
import sys
from pathlib import Path

args = sys.argv[1:]
root = Path(__file__).resolve().parent
if args == ["version"]:
    print("ufw module gate fixture")
elif args == ["show", "added"]:
    print("Added user rules")
    for rule in sorted(root.glob("rule-*.txt")):
        print(rule.read_text().strip())
else:
    remove = args[:2] == ["delete", "allow"]
    expected = ["delete", "allow", "in", "proto", "tcp", "to", "any", "port"] if remove else ["allow", "in", "proto", "tcp", "to", "any", "port"]
    if args[:len(expected)] != expected:
        sys.exit(2)
    rest = args[len(expected):]
    if not rest or not rest[0].isdigit() or not 5180 <= int(rest[0]) <= 5299:
        sys.exit(2)
    rule = root / ("rule-" + rest[0] + ".txt")
    if remove and len(rest) == 1:
        rule.unlink(missing_ok=True)
    elif not remove and len(rest) == 3 and rest[1] == "comment" and rest[2].startswith("moss-") and all(c.isascii() and (c.isalnum() or c in "-_.") for c in rest[2]):
        rule.write_text("ufw allow " + rest[0] + "/tcp comment '" + rest[2] + "'\n")
    else:
        sys.exit(2)
