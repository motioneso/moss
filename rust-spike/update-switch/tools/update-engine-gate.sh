#!/usr/bin/env bash
# Required CI suite for the updater: its tests, the signed switch journey and the trial start cases.
set -euo pipefail
cd "$(dirname "$0")/../../.."
work="${RUNNER_TEMP:?Disposable CI only}/update-engine"
export CARGO_BUILD_JOBS=4
if [ -z "${PHASE7_BACKUP_POSTGRES:-}" ]; then
  python3 rust-spike/bundled-db/tools/build-pg-bundle.py --scratch "$work/pg-build" --out "$work/pg"
  rm -rf "$work/pg-build/build"
  export PHASE7_BACKUP_POSTGRES="$work/pg"
fi
cargo +1.95.0 test --locked --manifest-path rust-spike/update-switch/Cargo.toml
python3 rust-spike/update-switch/tools/phase7_update_switch.py --scratch "$work/switch"
python3 rust-spike/update-switch/tools/phase7_update_rollback.py --no-build --case trial --scratch "$work/trial"
