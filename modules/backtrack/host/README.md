# Backtrack host tests

Ordinary native tests need no built component. The `package` target requires the
`package-tests` feature and an existing component file in `BACKTRACK_COMPONENT_WASM`.
Enabling that feature without a component stops at one setup error before tests run.

From `~/Jarv1s`, with `CARGO_TARGET_DIR` already exported to task-owned scratch:

```sh
BACKTRACK_GUEST_TARGET_DIR="$CARGO_TARGET_DIR/guest" \
  modules/backtrack/tools/build-component.sh "$CARGO_TARGET_DIR/module.wasm"
BACKTRACK_COMPONENT_WASM="$CARGO_TARGET_DIR/module.wasm" \
  cargo +1.95.0 test --locked --offline --manifest-path modules/backtrack/host/Cargo.toml \
  --features package-tests --test package
```

This package-only command uses no database. The full installed-package/database gate
remains `modules/backtrack/tools/check.sh`, run only through `scripts/run-gate.sh`.
It builds both Backtrack and Memory prerequisites and enables the package tests.
