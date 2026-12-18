fn main() {
    println!("cargo:rerun-if-env-changed=BACKTRACK_COMPONENT_WASM");
    if std::env::var_os("CARGO_FEATURE_PACKAGE_TESTS").is_none() {
        return;
    }
    let ready = std::env::var_os("BACKTRACK_COMPONENT_WASM").is_some_and(|path| {
        let path = std::path::Path::new(&path);
        println!("cargo:rerun-if-changed={}", path.display());
        path.is_file()
    });
    assert!(
        ready,
        "Backtrack package tests require a built component. Run modules/backtrack/tools/build-component.sh <output.wasm>, then set BACKTRACK_COMPONENT_WASM to that file; the full database gate is modules/backtrack/tools/check.sh through scripts/run-gate.sh."
    );
}
