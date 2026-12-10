#!/usr/bin/env bash
# Live proof that the data export carries the owner's private note files. Run through
# scripts/run-gate.sh. Needs a release build (rust-spike/shell/build.sh) in EXPORT_NOTES_DIST and
# a task-owned CARGO_TARGET_DIR.
set -euo pipefail
cd "$(dirname "$0")/../../.."
[[ "${JARVIS_GATE_RUN:-}" == 1 ]] || { echo 'Use scripts/run-gate.sh' >&2; exit 4; }
: "${CARGO_TARGET_DIR:?Use a task-owned target}"
: "${EXPORT_NOTES_DIST:?Set EXPORT_NOTES_DIST}"
export CARGO_BUILD_JOBS=4
cargo +1.95.0 build --offline --locked --manifest-path rust-spike/network/Cargo.toml --bin moss-network
exec pnpm exec tsx rust-spike/shell/tools/phase8-export-notes-live.ts
