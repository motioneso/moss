//! Package construction from the built component and the immutable legacy SQL.
use anyhow::Result;
use moss_module_host::{archive, manifest::Manifest};
use std::{collections::BTreeMap, path::Path};

pub fn manifest() -> Result<Manifest> {
    Ok(serde_json::from_str(include_str!(
        "../../moss.module.json"
    ))?)
}
pub fn files(root: &Path, component: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    let manifest = manifest()?;
    manifest.validate(&"0.1.0".parse()?)?;
    let mut files = BTreeMap::from([
        ("moss.module.json".into(), serde_json::to_vec(&manifest)?),
        ("code/module.wasm".into(), component.to_vec()),
        (
            "icons/backtrack.svg".into(),
            include_bytes!("../../icons/backtrack.svg").to_vec(),
        ),
        ("LICENSE".into(), std::fs::read(root.join("LICENSE"))?),
        ("NOTICE".into(), include_bytes!("../../NOTICE").to_vec()),
        (
            "CHANGELOG.md".into(),
            include_bytes!("../../CHANGELOG.md").to_vec(),
        ),
    ]);
    for (name, bytes) in [
        (
            "index.html",
            include_bytes!("../../ui/index.html").as_slice(),
        ),
        ("app.mjs", include_bytes!("../../ui/app.mjs")),
        ("view.mjs", include_bytes!("../../ui/view.mjs")),
        ("api.mjs", include_bytes!("../../ui/api.mjs")),
        (
            "guest-bridge.mjs",
            include_bytes!("../../ui/guest-bridge.mjs"),
        ),
        ("backtrack.css", include_bytes!("../../ui/backtrack.css")),
    ] {
        files.insert(format!("ui/{name}"), bytes.to_vec());
    }
    for path in &manifest.database.migrations {
        let bytes = if let Some(frozen) = moss_module_host::legacy::entry("backtrack", path) {
            let bytes = std::fs::read(root.join("packages/backtrack").join(path))?;
            anyhow::ensure!(
                frozen.raw == moss_module_host::trust::digest(&bytes),
                "Legacy Backtrack SQL changed"
            );
            bytes
        } else {
            let bytes = std::fs::read(root.join("modules/backtrack").join(path))?;
            let pinned = match path.as_str() {
                "sql/0367_backtrack_index_marks.sql" => {
                    "cdaaf18395aa2795715df27dedf1c5e2b4668c8f3c05bec86674598fb8daace3"
                }
                _ => "",
            };
            anyhow::ensure!(
                moss_module_host::trust::digest(&bytes) == pinned,
                "Backtrack migration bytes changed: {path}"
            );
            bytes
        };
        files.insert(path.clone(), bytes);
    }
    Ok(files)
}
pub fn pack(root: &Path, component: &[u8]) -> Result<Vec<u8>> {
    archive::pack(&files(root, component)?)
}
