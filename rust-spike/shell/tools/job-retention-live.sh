#!/usr/bin/env bash
# Live proof for finished-job deletion. Run through scripts/run-gate.sh. Builds the release
# server with the real default module bundle (no web build), then runs the proof against it.
set -euo pipefail
cd "$(dirname "$0")/../../.."
[[ "${JARVIS_GATE_RUN:-}" == 1 ]] || { echo 'Use scripts/run-gate.sh' >&2; exit 4; }
: "${CARGO_TARGET_DIR:?Use a task-owned target}"
: "${RUSTUP_HOME:?Set RUSTUP_HOME to a rustup home that has the wasm32 targets}"
export CARGO_BUILD_JOBS=4
scratch=$(mktemp -d "$CARGO_TARGET_DIR/native-bundle.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
python3 rust-spike/shell/tools/build-native-bundle.py "$scratch/bundle"
export MOSS_COMPILED_BUNDLE="$scratch/bundle/release/compiled_bundle.rs"
test -s "$MOSS_COMPILED_BUNDLE"
nice -n 10 cargo +1.95.0 build --release --offline --locked --manifest-path rust-spike/shell/Cargo.toml -p moss-server
cargo +1.95.0 build --offline --locked --release --manifest-path rust-spike/network/Cargo.toml --bin moss-network
exec pnpm exec tsx rust-spike/shell/tools/job-retention-live.ts
