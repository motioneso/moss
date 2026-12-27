#!/usr/bin/env python3
"""Build a deterministic read-only public source pack (`source.pack`, F116).

Format (`MOSSSPK1`, all integers little-endian):
  8B  magic = b"MOSSSPK1"
  u32 version_len + version UTF-8 bytes
  u32 entry_count
  u64 payload_start_offset
  Repeated `entry_count` times (sorted lexicographically by POSIX relative path):
    u16 path_len + path UTF-8 bytes
    u64 offset (relative to payload_start_offset)
    u32 length
  Payload: concatenated LF-normalized UTF-8 file contents.
"""
import argparse
import json
from pathlib import Path
import re
import struct


MAGIC = b"MOSSSPK1"
ALLOWED_EXTENSIONS = {
    ".rs",
    ".ts",
    ".json",
    ".sql",
    ".css",
    ".html",
    ".js",
    ".mjs",
    ".wit",
}
EXCLUDED_SEGMENTS = {
    "target",
    "node_modules",
    ".git",
    ".claude",
    ".superpowers",
    "dist",
    "coverage",
    "tests",
    "test",
    "benches",
    "examples",
    "fixtures",
    "fixture",
    "proof",
    "proofs",
    "tools",
    "scratch",
    "secrets",
    "keys",
    "certs",
    "standins",
    "cutover",
    "__pycache__",
}
EXCLUDED_FILE_SUFFIXES = (
    "_test.rs",
    "_tests.rs",
    ".test.ts",
    ".spec.ts",
    ".pem",
    ".key",
    ".pk8",
    ".p12",
    ".pfx",
    ".crt",
    ".der",
    ".mosspkg",
    ".sig",
)
SECRET_PATTERNS = (
    re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----"),
    re.compile(r"\bsk-ant-(?:api|oat)[A-Za-z0-9_-]{20,}"),
    re.compile(r"\bsk-proj-[A-Za-z0-9_-]{20,}"),
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{30,}"),
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),
)


def strip_trailing_rust_test_mod(text: str) -> str:
    marker = "\n#[cfg(test)]\nmod tests"
    idx = text.rfind(marker)
    if idx == -1:
        return text
    brace = text.find("{", idx + len(marker))
    if brace == -1:
        return text
    depth = 0
    in_str = False
    esc = False
    end_idx = -1
    for pos in range(brace, len(text)):
        ch = text[pos]
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                end_idx = pos
                break
    if end_idx != -1 and text[end_idx + 1 :].strip() == "":
        return text[: idx + 1]
    return text


def is_allowed_path(rel_posix: str) -> bool:
    parts = rel_posix.split("/")
    if any(not part or part.startswith(".") or part in EXCLUDED_SEGMENTS for part in parts):
        return False
    name = parts[-1]
    if any(name.endswith(sfx) for sfx in EXCLUDED_FILE_SUFFIXES):
        return False
    ext = Path(name).suffix
    if ext not in ALLOWED_EXTENSIONS:
        return False
    if parts[0] == "rust-spike":
        return "src" in parts[1:-1]
    if parts[0] == "modules" and len(parts) >= 3:
        if len(parts) == 3 and name == "moss.module.json":
            return True
        return "src" in parts[2:-1]
    if rel_posix.startswith("packages/shared/src/app-map") and name.endswith(".ts"):
        return True
    return False


def read_repo_version(repo: Path) -> str:
    pkg = repo / "package.json"
    if pkg.is_file():
        try:
            v = json.loads(pkg.read_text(encoding="utf-8")).get("version")
            if isinstance(v, str) and v.strip():
                return v.strip()
        except (OSError, ValueError):
            pass
    return "0.0.0"


def collect_sources(repo: Path) -> list[tuple[str, bytes]]:
    roots = [
        repo / "rust-spike",
        repo / "modules",
        repo / "packages/shared/src",
    ]
    collected: dict[str, bytes] = {}
    for root in roots:
        if not root.is_dir():
            continue
        for file in sorted(root.rglob("*")):
            if file.is_symlink() or not file.is_file():
                continue
            rel = file.relative_to(repo).as_posix()
            if not is_allowed_path(rel):
                continue
            raw = file.read_bytes()
            try:
                text = raw.decode("utf-8")
            except UnicodeDecodeError:
                continue
            text = text.replace("\r\n", "\n").replace("\r", "\n")
            if rel.endswith(".rs"):
                text = strip_trailing_rust_test_mod(text)
            for pat in SECRET_PATTERNS:
                if pat.search(text):
                    raise ValueError(f"Refusing to pack secret or private key material in {rel}")
            encoded = text.encode("utf-8")
            if len(encoded) > 2_000_000:
                continue
            collected[rel] = encoded
    return sorted(collected.items(), key=lambda item: item[0])


def build_pack(repo: Path, out: Path, version: str | None = None) -> None:
    repo = repo.resolve()
    ver_bytes = (version or read_repo_version(repo)).encode("utf-8")
    entries = collect_sources(repo)

    dir_blobs: list[bytes] = []
    payload_blobs: list[bytes] = []
    offset = 0
    for rel, content in entries:
        path_bytes = rel.encode("utf-8")
        if len(path_bytes) > 65535:
            raise ValueError(f"Source path too long: {rel}")
        dir_blobs.append(
            struct.pack("<H", len(path_bytes))
            + path_bytes
            + struct.pack("<QI", offset, len(content))
        )
        payload_blobs.append(content)
        offset += len(content)

    dir_section = b"".join(dir_blobs)
    header_len = len(MAGIC) + 4 + len(ver_bytes) + 4 + 8
    payload_start = header_len + len(dir_section)
    header = (
        MAGIC
        + struct.pack("<I", len(ver_bytes))
        + ver_bytes
        + struct.pack("<IQ", len(entries), payload_start)
    )

    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_name(f".{out.name}.tmp")
    tmp.write_bytes(header + dir_section + b"".join(payload_blobs))
    tmp.replace(out)


def read_pack_index(pack_path: Path) -> list[tuple[str, int, int]]:
    data = pack_path.read_bytes()
    if not data.startswith(MAGIC):
        raise ValueError("Invalid source.pack magic")
    pos = len(MAGIC)
    (ver_len,) = struct.unpack_from("<I", data, pos)
    pos += 4 + ver_len
    entry_count, payload_start = struct.unpack_from("<IQ", data, pos)
    pos += 12
    index: list[tuple[str, int, int]] = []
    for _ in range(entry_count):
        (path_len,) = struct.unpack_from("<H", data, pos)
        pos += 2
        rel = data[pos : pos + path_len].decode("utf-8")
        pos += path_len
        off, length = struct.unpack_from("<QI", data, pos)
        pos += 12
        index.append((rel, payload_start + off, length))
    return index


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo",
        type=Path,
        default=Path(__file__).resolve().parents[3],
        help="Repository root",
    )
    parser.add_argument("--out", type=Path, required=True, help="Output source.pack path")
    parser.add_argument("--version", type=str, default=None, help="Optional version tag")
    args = parser.parse_args()
    build_pack(args.repo, args.out.resolve(), version=args.version)


if __name__ == "__main__":
    main()
