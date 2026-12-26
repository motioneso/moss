#!/usr/bin/env bash
# Staged runtime proof. Validate prerequisites before compiling or reserving a port.
set -euo pipefail
cd "$(dirname "$0")/../../.."
[[ "${JARVIS_GATE_RUN:-}" == 1 ]] || { echo 'Use scripts/run-gate.sh' >&2; exit 4; }
: "${CARGO_TARGET_DIR:?Set task-owned CARGO_TARGET_DIR}"
if [[ -z "${MOSS_CLEAN_INSTALL:-}" || ! -f "$MOSS_CLEAN_INSTALL/runtime/closure.json" ]]; then
  echo 'Set MOSS_CLEAN_INSTALL to a staged Linux runtime install containing runtime/closure.json (see rust-spike/shell/linux-packages/build.py).' >&2
  exit 4
fi
mkdir -p "$CARGO_TARGET_DIR"
if [[ -z "${MOSS_CLEAN_DATA:-}" ]]; then
  runtime_run=$(mktemp -d "$CARGO_TARGET_DIR/runtime-routing.XXXXXX")
  export MOSS_CLEAN_DATA="$runtime_run/data"
fi
if [[ -e "$MOSS_CLEAN_DATA" ]]; then
  echo 'MOSS_CLEAN_DATA must name a new, absent instance folder.' >&2
  exit 4
fi
runtime_port=""
trap 'if [[ -n "$runtime_port" ]]; then devports release "$runtime_port"; fi' EXIT
if [[ -z "${MOSS_PROOF_PORT:-}" ]]; then
  runtime_port=$(devports claim "runtime-routing-$$")
  export MOSS_PROOF_PORT="$runtime_port"
fi
nice -n 10 cargo +1.95.0 test -j 4 --manifest-path rust-spike/shell/Cargo.toml -p moss-app \
  runtime_proof::staged_runtime_provisions_starts_and_stops_local_server -- --ignored --nocapture
