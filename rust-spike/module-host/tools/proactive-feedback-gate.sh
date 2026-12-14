#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
if [[ "${JARVIS_GATE_RUN:-}" != 1 ]]; then
  echo 'Refusing database work outside scripts/run-gate.sh' >&2
  exit 4
fi
# The workspace rules and the downstream host must not share an unhashed rlib.
: "${CARGO_TARGET_DIR:?Use a task-owned target}"
rules_target="$CARGO_TARGET_DIR/usefulness-rules"
# The pure rules natively and in WebAssembly, then the database proof with TypeScript in the loop.
CARGO_TARGET_DIR="$rules_target" cargo +1.95.0 test --locked --offline --manifest-path rust-spike/Cargo.toml -p usefulness-rules
CARGO_TARGET_DIR="$rules_target" cargo +1.95.0 build --locked --offline --release --manifest-path rust-spike/Cargo.toml -p usefulness-rules --target wasm32-unknown-unknown
USEFULNESS_RULES_WASM="$rules_target/wasm32-unknown-unknown/release/usefulness_rules.wasm" \
  cargo +1.95.0 test --locked --offline --manifest-path rust-spike/module-host/Cargo.toml --test usefulness_rules_wasm -- --include-ignored --nocapture
pnpm exec tsx rust-spike/module-host/tools/proactive-feedback-gate.ts
