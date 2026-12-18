#!/usr/bin/env python3
"""Fail if a settings id or route is missing from the JS-686 inventory.

Checks three sources against the spec text:
  - app map settings ids (CORE_APP_SETTINGS, plus Rust screens under /settings)
  - module manifest settings ids (modules/*/moss.module.json)
  - Rust settings routes (app frame, standalone pages, network sharing)

Run from anywhere: python3 docs/superpowers/specs/mockups/rust-settings/check_inventory.py
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[5]
SPEC = ROOT / "docs/superpowers/specs/2026-12-16-rust-settings-and-confirmations-design.md"


def app_map_ids():
    text = (ROOT / "packages/shared/src/app-map-core.ts").read_text()
    start = text.index("export const CORE_APP_SETTINGS")
    end = text.index("export const CORE_APP_ERRORS")
    ids = set(re.findall(r'\bid: "([a-z0-9.-]+)"', text[start:end]))
    for block in re.findall(r'\{\s*id: "([a-z0-9-]+)"[^{}]*?path: "(/settings[^"]*)"', text):
        ids.add(block[0])
    return {i for i in ids if not i.startswith("core.")}


def manifest_ids():
    ids = set()
    for path in sorted((ROOT / "modules").glob("*/moss.module.json")):
        for item in json.loads(path.read_text()).get("settings") or []:
            if isinstance(item, dict) and item.get("id"):
                ids.add(item["id"])
    return ids


def rust_routes():
    sources = [
        "rust-spike/shell/ui/src/frame.rs",
        "rust-spike/shell/app/src/main.rs",
        "rust-spike/network/src/web.rs",
        "rust-spike/shell/app/src/backups.rs",
        "rust-spike/shell/app/src/updates.rs",
    ]
    routes = set()
    for rel in sources:
        path = ROOT / rel
        if path.exists():
            routes |= set(re.findall(r'"(/settings/[a-z][a-z/-]*)"', path.read_text()))
    return {r.rstrip("/") for r in routes}


def main():
    spec = SPEC.read_text()
    missing = []
    for label, items in (
        ("app map id", app_map_ids()),
        ("manifest id", manifest_ids()),
        ("Rust route", rust_routes()),
    ):
        for item in sorted(items):
            if f"`{item}`" not in spec:
                missing.append(f"{label}: {item}")
    if missing:
        print("Missing from the inventory:")
        print("\n".join(f"  {m}" for m in missing))
        return 1
    print("Inventory covers every settings id and route.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
