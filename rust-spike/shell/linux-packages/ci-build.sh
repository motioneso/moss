#!/bin/bash
# Disposable CI only: build the real programs, pinned PG bundle and unsigned packages.
set -euo pipefail
: "${GITHUB_ACTIONS:?This release build belongs in disposable CI}"
: "${RUNNER_TEMP:?}"
: "${CARGO_TARGET_DIR:?}"
: "${RUSTUP_HOME:?}"
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_INCREMENTAL=0
export PATH="$HOME/.cargo/bin:$PATH"
repo=$(pwd)
work="$RUNNER_TEMP/linux-packages"
mkdir -p "$work/out"
# PostgreSQL appends /postgresql to share and extension-library directories only
# when the full prefix contains neither "postgres" nor "pgsql" (Makefile.global).
# Keep the Phase 1 layout required by stage-install.py, and fail before compiling
# the app if a runner path changes that selection.
pg_bundle="$work/pg"
case "$pg_bundle" in
  *postgres*|*pgsql*)
    echo "The package build needs a neutral PostgreSQL build prefix" >&2
    exit 1
    ;;
esac
python3 rust-spike/bundled-db/tools/build-pg-bundle.py --scratch "$work/pg-build" --out "$pg_bundle"
for required in share/postgresql/extension/vector.control lib/postgresql/vector.so lib/postgresql/moss_nodump.so; do
  test -f "$pg_bundle/$required"
done
rust-spike/shell/build.sh "$work/dist"
cargo +1.95.0 build --locked --release --manifest-path rust-spike/shell/Cargo.toml -p moss-launcher --example instance-fixture
cp "$CARGO_TARGET_DIR/release/examples/instance-fixture" "$work/out/instance-fixture"
cargo +1.95.0 build --locked --release --manifest-path rust-spike/update-switch/Cargo.toml
python3 rust-spike/shell/tools/stage-install.py --updater "$CARGO_TARGET_DIR/release/moss-update" --dist "$work/dist" --postgres "$pg_bundle" --out "$work/staged"
if [ "${MOSS_PACKAGE_DISTRO:?}" = fedora ]; then
  python3 rust-spike/shell/linux-packages/build.py --staged "$work/staged" --version 7.0.0 --format rpm --out "$work/out"
  rpm -qp --scripts "$work/out/"*.rpm
  rpm -qp --requires "$work/out/"*.rpm
else
  python3 rust-spike/shell/linux-packages/build.py --staged "$work/staged" --version 7.0.0 --format deb --out "$work/out"
  dpkg-deb --info "$work/out/"*.deb
  # Upstream releases use a moving tag. The checked digest, not the tag, is the pin.
  # An upstream replacement must fail until the input is deliberately requalified.
  python3 "$repo/rust-spike/shell/linux-packages/fetch-appimage-runtime.py" --out "$work/appimage-runtime"
  python3 rust-spike/shell/linux-packages/build.py --staged "$work/staged" --version 7.0.0 --format appimage \
    --appimage-runtime "$work/appimage-runtime" \
    --appimage-runtime-sha256 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46 \
    --out "$work/out"
  # Extraction proves the container format, not desktop startup or portability.
  mkdir "$work/extracted"
  (cd "$work/extracted" && "$work/out/Moss-7.0.0-x86_64.AppImage" --appimage-extract)
  test -f "$work/extracted/squashfs-root/usr/lib/moss-launcher/seed/7.0.0/moss-app"
fi
