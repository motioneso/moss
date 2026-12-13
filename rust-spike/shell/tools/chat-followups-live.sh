#!/usr/bin/env bash
# Live proof for queueing the follow-up jobs after a saved turn. Run through scripts/run-gate.sh. Needs a built
# dist (rust-spike/shell/build.sh) in CHAT_SAVED_DIST and a task-owned CARGO_TARGET_DIR.
# CHAT_FOLLOWUPS_CONTROL=off runs against a server built without the queue calls.
set -euo pipefail
cd "$(dirname "$0")/../../.."
[[ "${JARVIS_GATE_RUN:-}" == 1 ]] || { echo 'Use scripts/run-gate.sh' >&2; exit 4; }
: "${CARGO_TARGET_DIR:?Use a task-owned target}"
source rust-spike/shell/tools/chat-live-setup.sh
export CARGO_BUILD_JOBS=4
cargo +1.95.0 build --offline --locked --manifest-path rust-spike/network/Cargo.toml --bin moss-network
cargo +1.95.0 build --offline --locked --manifest-path rust-spike/agents/Cargo.toml --bins
exec pnpm exec tsx rust-spike/shell/tools/chat-followups-live.ts
