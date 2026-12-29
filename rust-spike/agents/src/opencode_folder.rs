//! Keeps OpenCode from installing its plugin package at startup.
//!
//! OpenCode 1.18.29 installs `@opencode-ai/plugin` from npm into every config folder it loads and
//! has no setting to turn that off. The install can hold a full core and leave a turn unanswered.
//! OpenCode skips a folder that has `node_modules` and a lock file naming the plugin and every
//! package in `package.json`, so Moss writes both. Moss loads no OpenCode plugins, so nothing
//! needs the packages themselves.

use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use serde_json::{json, Map, Value};

const PLUGIN: &str = "@opencode-ai/plugin";
const LOCK_FILE: &str = "package-lock.json";
const PACKAGE_FILE: &str = "package.json";
const PACKAGE_FILE_LIMIT: u64 = 1024 * 1024;

/// Marks `folder` as already installed, creating it if needed.
///
/// The agent can write to `folder`, so links found there are replaced and never followed.
pub(crate) fn mark_installed(folder: &Path) -> std::io::Result<()> {
    real_folder(folder)?;
    real_folder(&folder.join("node_modules"))?;
    let lock = folder.join(LOCK_FILE);
    match std::fs::symlink_metadata(&lock) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(&lock)?,
        Ok(_) => remove_link_or_file(&lock)?,
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let content = json!({"packages": {"": {"dependencies": wanted(folder)}}});

    // `create_new` fails if the agent puts a link here first.
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)?
        .write_all(content.to_string().as_bytes())
}

/// Every package OpenCode looks for in the lock file.
fn wanted(folder: &Path) -> Map<String, Value> {
    let package = read_package(&folder.join(PACKAGE_FILE)).unwrap_or_default();
    let mut names = Map::from_iter([(PLUGIN.to_string(), json!("*"))]);
    for group in [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ] {
        if let Some(listed) = package[group].as_object() {
            names.extend(listed.keys().map(|name| (name.clone(), json!("*"))));
        }
    }
    names
}

fn read_package(path: &Path) -> Option<Value> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(PACKAGE_FILE_LIMIT)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

fn real_folder(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => return Ok(()),
        Ok(_) => remove_link_or_file(path)?,
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::create_dir(path)
}

/// Windows removes a link to a folder with `remove_dir`.
fn remove_link_or_file(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path).or_else(|e| std::fs::remove_dir(path).map_err(|_| e))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn links_left_by_the_agent_are_replaced_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let (outside, folder) = (dir.path().join("outside"), dir.path().join("opencode"));
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join(LOCK_FILE), "theirs").unwrap();

        symlink(&outside, &folder).unwrap();
        mark_installed(&folder).unwrap();
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);

        std::fs::remove_file(folder.join(LOCK_FILE)).unwrap();
        symlink(outside.join(LOCK_FILE), folder.join(LOCK_FILE)).unwrap();
        mark_installed(&folder).unwrap();

        assert_eq!(
            std::fs::read_to_string(outside.join(LOCK_FILE)).unwrap(),
            "theirs"
        );
        let lock = std::fs::read_to_string(folder.join(LOCK_FILE)).unwrap();
        assert!(lock.contains(PLUGIN));
    }

    #[test]
    fn a_linked_package_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let (outside, folder) = (dir.path().join("theirs.json"), dir.path().join("opencode"));
        std::fs::write(&outside, r#"{"dependencies":{"private-name":"1"}}"#).unwrap();
        std::fs::create_dir(&folder).unwrap();
        symlink(&outside, folder.join(PACKAGE_FILE)).unwrap();

        mark_installed(&folder).unwrap();

        let lock = std::fs::read_to_string(folder.join(LOCK_FILE)).unwrap();
        assert!(!lock.contains("private-name"));
    }
}
