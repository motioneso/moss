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
            "icons/wellness.svg".into(),
            include_bytes!("../../icons/wellness.svg").to_vec(),
        ),
        ("LICENSE".into(), std::fs::read(root.join("LICENSE"))?),
        ("NOTICE".into(), include_bytes!("../../NOTICE").to_vec()),
        (
            "CHANGELOG.md".into(),
            include_bytes!("../../CHANGELOG.md").to_vec(),
        ),
    ]);
    let ui: [(&str, &[u8]); 27] = [
        ("index.html", include_bytes!("../../ui/index.html")),
        ("app.mjs", include_bytes!("../../ui/app.mjs")),
        ("api.mjs", include_bytes!("../../ui/api.mjs")),
        ("hero.mjs", include_bytes!("../../ui/hero.mjs")),
        ("core.mjs", include_bytes!("../../ui/core.mjs")),
        ("html.mjs", include_bytes!("../../ui/html.mjs")),
        ("today.mjs", include_bytes!("../../ui/today.mjs")),
        ("history.mjs", include_bytes!("../../ui/history.mjs")),
        ("trends.mjs", include_bytes!("../../ui/trends.mjs")),
        (
            "checkin-modal.mjs",
            include_bytes!("../../ui/checkin-modal.mjs"),
        ),
        ("meds-form.mjs", include_bytes!("../../ui/meds-form.mjs")),
        ("meds-view.mjs", include_bytes!("../../ui/meds-view.mjs")),
        ("wellness.css", include_bytes!("../../ui/wellness.css")),
        (
            "wellness-history.css",
            include_bytes!("../../ui/wellness-history.css"),
        ),
        (
            "wellness-checkin.css",
            include_bytes!("../../ui/wellness-checkin.css"),
        ),
        ("settings.html", include_bytes!("../../ui/settings.html")),
        ("settings.mjs", include_bytes!("../../ui/settings.mjs")),
        ("settings.css", include_bytes!("../../ui/settings.css")),
        ("dom.mjs", include_bytes!("../../ui/dom.mjs")),
        ("insights.mjs", include_bytes!("../../ui/insights.mjs")),
        ("notes.mjs", include_bytes!("../../ui/notes.mjs")),
        ("export.mjs", include_bytes!("../../ui/export.mjs")),
        (
            "wellness-extra.css",
            include_bytes!("../../ui/wellness-extra.css"),
        ),
        (
            "guest-bridge.mjs",
            include_bytes!("../../ui/guest-bridge.mjs"),
        ),
        (
            "today-rail.html",
            include_bytes!("../../ui/today-rail.html"),
        ),
        ("today-rail.mjs", include_bytes!("../../ui/today-rail.mjs")),
        ("today-rail.css", include_bytes!("../../ui/today-rail.css")),
    ];
    for (name, bytes) in ui {
        files.insert(format!("ui/{name}"), bytes.to_vec());
    }
    for path in &manifest.database.migrations {
        let bytes = if let Some(frozen) = moss_module_host::legacy::entry("wellness", path) {
            let bytes = std::fs::read(root.join("packages/wellness").join(path))?;
            anyhow::ensure!(
                frozen.raw == moss_module_host::trust::digest(&bytes),
                "Legacy Wellness SQL changed"
            );
            bytes
        } else {
            let bytes = std::fs::read(root.join("modules/wellness").join(path))?;
            anyhow::ensure!(
                path == "sql/0373_wellness_medication_reminders.sql"
                    && moss_module_host::trust::digest(&bytes)
                        == "f601f9f176c7d15b731461ea668d68490cce99e2af6d86ca756d7bd33af9235f",
                "Wellness migration bytes changed"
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
