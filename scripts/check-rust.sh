#!/usr/bin/env bash
# Format-checks and type-checks every Rust workspace (each folder with its own Cargo.lock).
# Reports all failures before exiting. Pass --fmt-only to skip compiling.
set -uo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${MOSS_BUILD_ROOT:-$HOME/.cache}/moss-check-rust}"
toolchain=+1.95.0

failed=()
for lock in $(git ls-files '*Cargo.lock'); do
  manifest="$(dirname "$lock")/Cargo.toml"
  cargo $toolchain fmt --all --manifest-path "$manifest" --check || failed+=("fmt $manifest")
  [ "${1:-}" = --fmt-only ] && continue
  cargo $toolchain check --quiet --locked --all-targets --workspace --manifest-path "$manifest" ||
    failed+=("check $manifest")
done

if [ "${#failed[@]}" -gt 0 ]; then
  printf 'Rust check failed: %s\n' "${failed[@]}" >&2
  exit 1
fi
echo "Rust check passed."
