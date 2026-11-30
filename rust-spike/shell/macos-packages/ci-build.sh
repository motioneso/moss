#!/bin/bash
# Disposable CI only: build the real programs, pinned PG bundle and macOS package.
set -euo pipefail
: "${GITHUB_ACTIONS:?This release build belongs in disposable CI}"
: "${RUNNER_TEMP:?}"
: "${CARGO_TARGET_DIR:?}"
: "${RUSTUP_HOME:?}"
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_INCREMENTAL=0
export PATH="$HOME/.cargo/bin:$PATH"
work="$RUNNER_TEMP/mac-packages"
mkdir -p "$work/out"
pg_bundle="$work/pg"
case "$pg_bundle" in
  *postgres*|*pgsql*)
    echo "The package build needs a neutral PostgreSQL build prefix" >&2
    exit 1
    ;;
esac
python3 rust-spike/bundled-db/tools/build-pg-bundle.py --scratch "$work/pg-build" --out "$pg_bundle"
for required in share/postgresql/extension/vector.control lib/postgresql/vector.so lib/postgresql/moss_nodump.so; do
  # The macOS bundle keeps the shared-library layout the stage step checks.
  if [ ! -f "$pg_bundle/$required" ]; then
    ls "$pg_bundle/lib/postgresql" >&2 || true
    echo "Missing packaged PostgreSQL file: $required" >&2
    exit 1
  fi
done
rust-spike/shell/build.sh "$work/dist"
python3 rust-spike/shell/tools/stage-install.py --dist "$work/dist" --postgres "$pg_bundle" --out "$work/staged"
python3 rust-spike/shell/macos-packages/build.py --staged "$work/staged" --version 7.0.0 --out "$work/out"
test -d "$work/out/Moss.app"
test -f "$work/out/Moss-7.0.0.dmg"
codesign --verify --strict --deep "$work/out/Moss.app"
echo "Built ad-hoc-signed Moss.app and Moss-7.0.0.dmg"
