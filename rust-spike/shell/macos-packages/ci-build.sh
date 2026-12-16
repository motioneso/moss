#!/bin/bash
# Disposable CI only: build the real programs, pinned PG bundle and macOS package.
set -euo pipefail
: "${GITHUB_ACTIONS:?This release build belongs in disposable CI}"
: "${RUNNER_TEMP:?}"
: "${CARGO_TARGET_DIR:?}"
: "${RUSTUP_HOME:?}"
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_INCREMENTAL=0
# The bundle declares macOS 13 as its floor. Native dependencies build against
# the runner SDK, so the link step must use the same floor or it refuses their
# version symbols.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"
# The bundled ONNX runtime checks the OS version with a compiler helper that
# the Rust link step does not add on its own. Hand the linker that library.
clang_dir=$(dirname "$(xcrun --find clang)")
rt_lib=$(find "$clang_dir/../lib/clang" -name 'libclang_rt.osx.a' -print -quit)
test -n "$rt_lib"
# Scoped to the Mac target, so the wasm web build never sees this argument.
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="-C link-arg=$rt_lib"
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
test -f "$pg_bundle/share/postgresql/extension/vector.control"
# Loadable modules are .dylib on macOS.
for module in vector moss_nodump; do
  test -f "$pg_bundle/lib/postgresql/$module.dylib"
done
rust-spike/shell/build.sh "$work/dist"
# The Mac parity run (phase 8 part 6c) needs the fixture that creates a test instance.
cargo build --locked --release --manifest-path rust-spike/shell/Cargo.toml -p moss-launcher --example instance-fixture
cp "$CARGO_TARGET_DIR/release/examples/instance-fixture" "$work/out/instance-fixture"
cargo build --locked --release --manifest-path rust-spike/update-switch/Cargo.toml
python3 rust-spike/shell/tools/stage-install.py --updater "$CARGO_TARGET_DIR/release/moss-update" --dist "$work/dist" --postgres "$pg_bundle" --out "$work/staged"
python3 rust-spike/shell/macos-packages/build.py --staged "$work/staged" --version 7.0.0 --out "$work/out"
test -d "$work/out/Moss.app"
test -f "$work/out/Moss-7.0.0.dmg"
codesign --verify --strict --deep "$work/out/Moss.app"
echo "Built ad-hoc-signed Moss.app and Moss-7.0.0.dmg"
