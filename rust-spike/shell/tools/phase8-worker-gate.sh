#!/usr/bin/env bash
# Proof (c) with its control. Builds the server twice: as shipped, and with the worker route cut.
set -euo pipefail
cd "$(dirname "$0")/../../.."
[[ "${JARVIS_GATE_RUN:-}" == 1 ]] || { echo 'Use scripts/run-gate.sh' >&2; exit 4; }
: "${CARGO_HOME:?Use task-owned Rust directories}"
: "${RUSTUP_HOME:?Use task-owned Rust directories}"
: "${CARGO_TARGET_DIR:?Use task-owned Rust directories}"
main=rust-spike/shell/app/src/shell_routes.rs
line='        .route("/service-worker.js", get(service_worker))'
[[ "$(grep -cxF "$line" $main)" == 1 ]] || { echo "worker route line not found exactly once" >&2; exit 5; }
build() { nice -n 10 cargo +1.95.0 build --offline --locked --manifest-path rust-spike/shell/Cargo.toml -p moss-server; }
cargo +1.95.0 build --offline --locked --manifest-path rust-spike/network/Cargo.toml --bin moss-network
build
cp "$CARGO_TARGET_DIR/debug/moss-server" "$CARGO_TARGET_DIR/moss-server-good"
saved=$(mktemp)
cp "$main" "$saved"
trap 'cp "$saved" "$main"; rm -f "$saved"' EXIT
grep -vxF "$line" $main > "$main.cut" && mv "$main.cut" $main
build
cp "$CARGO_TARGET_DIR/debug/moss-server" "$CARGO_TARGET_DIR/moss-server-cut"
cp "$saved" "$main"
PHASE8_SERVER="$CARGO_TARGET_DIR/moss-server-good" pnpm exec tsx rust-spike/shell/tools/phase8-worker-live.ts
PHASE8_CONTROL=1 PHASE8_SERVER="$CARGO_TARGET_DIR/moss-server-cut" pnpm exec tsx rust-spike/shell/tools/phase8-worker-live.ts
