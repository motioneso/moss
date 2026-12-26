#!/bin/bash
# Usage: build.sh [out-dir]
# Builds the Leptos UI to wasm, runs wasm-bindgen through rust-spike/ui/bindgen, copies the
# current app's CSS, fonts and boot script, then builds the server (moss-server) and the desktop
# app (moss-app). The web build lands in <out-dir>/web next to both programs, where they look
# for it by default.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
: "${RUSTUP_HOME:?set RUSTUP_HOME to a rustup home that has the wasm32-unknown-unknown target (see README.md)}"
export RUSTUP_HOME
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/../target/shell}"
out="${1:-$CARGO_TARGET_DIR/dist}"
web="$out/web"
mkdir -p "$web"
# Every native build carries the real default packages. Published releases can supply their
# reviewed, signed compiled bundle; unsigned previews use a generated publisher key.
bundle_scratch=""
cleanup_bundle() { if [ -n "$bundle_scratch" ]; then rm -rf "$bundle_scratch"; fi; }
trap cleanup_bundle EXIT
if [ -z "${MOSS_COMPILED_BUNDLE:-}" ]; then
  mkdir -p "$CARGO_TARGET_DIR"
  bundle_scratch=$(mktemp -d "$CARGO_TARGET_DIR/native-bundle.XXXXXX")
  python3 tools/build-native-bundle.py "$bundle_scratch/bundle"
  export MOSS_COMPILED_BUNDLE="$bundle_scratch/bundle/release/compiled_bundle.rs"
fi
test -s "$MOSS_COMPILED_BUNDLE"
(cd ../ui/bindgen && cargo build --release --quiet)
cargo build --release --quiet -p moss-shell-ui --target wasm32-unknown-unknown
"$CARGO_TARGET_DIR/release/ui-bindgen" \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/moss-shell-ui.wasm" "$web" app
python3 assets/build-assets.py "$web"
python3 ../module-ui/build-assets.py "$web/module-shared"
cp assets/index.html "$web/index.html"
cargo build --release --quiet -p moss-server -p moss-app -p moss-launcher
# Every package in the compiled bundle must be inside the server, or first-start installs do nothing.
for digest in $(grep -o 'packages/[0-9a-f]\{64\}' "$MOSS_COMPILED_BUNDLE" | sed 's|packages/||' | sort -u); do
  grep -q -a -F "$digest" "$CARGO_TARGET_DIR/release/moss-server" || { echo "moss-server lacks bundled package $digest" >&2; exit 1; }
done
cp "$CARGO_TARGET_DIR/release/moss-server" "$CARGO_TARGET_DIR/release/moss-app" "$CARGO_TARGET_DIR/release/moss-launcher" "$out/"
PYTHONDONTWRITEBYTECODE=1 python3 tools/build-source-pack.py --out "$out/source.pack"
# The chat runner and the programs it launches. On Windows the runner and gateway are built
# by windows-packages/ci-build.ps1; on macOS and Windows there is no confinement helper yet
# (moss-confine is Linux Landlock only and exits 126 on other OSes).
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) ;;
  Darwin)
    (cd ../agents && cargo build --locked --release --quiet --bin moss-runner --bin moss-tool-gateway)
    for program in moss-runner moss-tool-gateway; do
      cp "$CARGO_TARGET_DIR/release/$program" "$out/" 2>/dev/null \
        || cp ../agents/target/release/$program "$out/"
    done
    ;;
  *)
    (cd ../agents && cargo build --locked --release --quiet --bin moss-runner --bin moss-tool-gateway --bin moss-confine)
    for program in moss-runner moss-tool-gateway moss-confine; do
      cp "$CARGO_TARGET_DIR/release/$program" "$out/" 2>/dev/null \
        || cp ../agents/target/release/$program "$out/"
    done
    ;;
esac
# The database supervisor the app uses to set up a local server (unix only).
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) ;;
  *)
    (cd ../bundled-db && cargo build --release --quiet)
    cp ../bundled-db/target/release/moss-db "$out/" 2>/dev/null \
      || cp "$CARGO_TARGET_DIR/release/moss-db" "$out/"
    ;;
esac
echo "built $out/moss-server, $out/moss-app and $web"
