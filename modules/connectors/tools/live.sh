#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
# A shared box sets MOSS_BUILD_LOCK so builds queue. The function reaches the child build scripts.
if [[ -n "${MOSS_BUILD_LOCK:-}" ]]; then
  cargo() { flock "$MOSS_BUILD_LOCK" "$(type -P cargo)" "$@"; }
  export -f cargo
fi
[[ "${JARVIS_GATE_RUN:-}" == 1 ]] || { echo 'Use scripts/run-gate.sh' >&2; exit 4; }
: "${CARGO_TARGET_DIR:=${MOSS_BUILD_ROOT:-/tmp}/moss-connectors-host}"
export CARGO_TARGET_DIR
export CARGO_BUILD_JOBS=4
export CONNECTORS_UI_DIR="${CONNECTORS_UI_DIR:-$CARGO_TARGET_DIR/connectors-ui/web}"
modules/connectors/tools/build-ui.sh
# The sync writes through Email and Calendar, and Calendar needs Tasks, so all three are installed.
tasks_out="$CARGO_TARGET_DIR/tasks-pkg"
mkdir -p "$tasks_out"
TASKS_GUEST_TARGET_DIR="$CARGO_TARGET_DIR/tasks-guest" bash modules/tasks/tools/build-component.sh "$tasks_out/module.wasm"
cargo +1.95.0 run --locked --offline --manifest-path modules/tasks/tools/Cargo.toml --bin tasks-pack -- \
  "$tasks_out/module.wasm" "$CARGO_TARGET_DIR/tasks.mosspkg"
export JS220_TASKS_PACKAGE="$CARGO_TARGET_DIR/tasks.mosspkg"
export CALENDAR_UI_DIR="${CALENDAR_UI_DIR:-$CARGO_TARGET_DIR/calendar-ui/web}"
modules/calendar/tools/build-ui.sh
cguest="$CARGO_TARGET_DIR/calendar-guest-pkg"
CARGO_TARGET_DIR="$cguest" RUSTFLAGS='-C link-arg=--import-memory -C link-arg=--initial-memory=2097152 -C link-arg=--max-memory=67108864' \
  cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/calendar/src/Cargo.toml
CARGO_TARGET_DIR="$cguest" cargo +1.95.0 run --locked --offline --manifest-path modules/calendar/host/Cargo.toml --bin calendar-package -- \
  "$cguest/wasm32-unknown-unknown/release/moss_calendar.wasm" "$CARGO_TARGET_DIR/calendar.mosspkg"
export JS181_CALENDAR_PACKAGE="$CARGO_TARGET_DIR/calendar.mosspkg"
export EMAIL_UI_DIR="${EMAIL_UI_DIR:-$CARGO_TARGET_DIR/email-ui/web}"
modules/email/tools/build-ui.sh
eguest="$CARGO_TARGET_DIR/email-guest"
CARGO_TARGET_DIR="$eguest" RUSTFLAGS='-C link-arg=--import-memory -C link-arg=--initial-memory=2097152 -C link-arg=--max-memory=67108864' \
  cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/email/src/Cargo.toml
CARGO_TARGET_DIR="$eguest" cargo +1.95.0 run --locked --offline --manifest-path modules/email/host/Cargo.toml --bin email-package -- \
  "$eguest/wasm32-unknown-unknown/release/moss_email.wasm" "$CARGO_TARGET_DIR/email.mosspkg"
export JS225_EMAIL_PACKAGE="$CARGO_TARGET_DIR/email.mosspkg"
guest="$CARGO_TARGET_DIR/connectors-guest"
CARGO_TARGET_DIR="$guest" RUSTFLAGS='-C link-arg=--import-memory -C link-arg=--initial-memory=2097152 -C link-arg=--max-memory=67108864' \
  cargo +1.95.0 build --locked --offline --release --lib --target wasm32-unknown-unknown --manifest-path modules/connectors/src/Cargo.toml
CARGO_TARGET_DIR="$guest" cargo +1.95.0 run --locked --offline --manifest-path modules/connectors/host/Cargo.toml --bin connectors-package -- \
  "$guest/wasm32-unknown-unknown/release/moss_connectors.wasm" "$CARGO_TARGET_DIR/connectors.mosspkg"
export JS224_CONNECTORS_PACKAGE="$CARGO_TARGET_DIR/connectors.mosspkg"
pnpm exec tsx modules/connectors/tools/live-gate.ts
