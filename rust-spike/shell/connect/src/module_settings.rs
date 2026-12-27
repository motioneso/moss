//! The module settings file every server carries. A server made by the app and a server moved
//! from Docker both get it from here.
use moss_network::config::private_write;
use serde_json::Value;
use std::path::Path;

pub const MODULES_FILE: &str = "modules.json";

/// The secret-free settings. A server made by the app adds its database addresses and keys;
/// a moved server keeps those in its carried key bundle. `folder` is the server folder as it
/// will be at run time.
pub fn module_settings(folder: &Path) -> serde_json::Map<String, Value> {
    let mut settings = serde_json::Map::new();
    settings.insert(
        "data".into(),
        folder.join("modules").to_string_lossy().into(),
    );
    settings.insert(
        "notes_base".into(),
        folder.join("notes").to_string_lossy().into(),
    );
    settings
}

/// Writes the secret-free settings into `into`, owner-only. `folder` is where the server will
/// live once `into` is in place.
pub fn write_module_settings(into: &Path, folder: &Path) -> Result<(), String> {
    let text = Value::Object(module_settings(folder)).to_string();
    private_write(&into.join(MODULES_FILE), text.as_bytes())
}
