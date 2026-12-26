//! Keeps OpenCode from installing its plugin package at startup.
//!
//! OpenCode 1.18.29 installs `@opencode-ai/plugin` from npm into every config folder it loads and
//! has no setting to turn that off. The install can hold a full core and leave a turn unanswered.
//! OpenCode skips a folder that has `node_modules` and a lock file naming the package, so Moss
//! writes both. Moss loads no OpenCode plugins, so nothing needs the package itself.

use std::io::ErrorKind;
use std::path::Path;

const LOCK_FILE: &str = "package-lock.json";
const LOCK: &str = r#"{"packages":{"":{"dependencies":{"@opencode-ai/plugin":"*"}}}}"#;

/// Marks `folder` as already installed, creating it if needed. `staging` must be on the same disk
/// and outside the agent's reach.
///
/// The agent can write to `folder`, so links found there are replaced and never followed.
pub(crate) fn mark_installed(folder: &Path, staging: &Path) -> std::io::Result<()> {
    real_folder(folder)?;
    real_folder(&folder.join("node_modules"))?;
    let lock = folder.join(LOCK_FILE);
    if std::fs::symlink_metadata(&lock).is_ok_and(|m| m.is_dir()) {
        std::fs::remove_dir_all(&lock)?;
    }
    let staged = staging.join("opencode-package-lock.new");
    std::fs::write(&staged, LOCK)?;
    std::fs::rename(&staged, &lock)
}

fn real_folder(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => return Ok(()),
        Ok(_) => std::fs::remove_file(path)?,
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::create_dir(path)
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
        mark_installed(&folder, dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);

        std::fs::remove_file(folder.join(LOCK_FILE)).unwrap();
        symlink(outside.join(LOCK_FILE), folder.join(LOCK_FILE)).unwrap();
        mark_installed(&folder, dir.path()).unwrap();

        assert_eq!(
            std::fs::read_to_string(outside.join(LOCK_FILE)).unwrap(),
            "theirs"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join(LOCK_FILE)).unwrap(),
            LOCK
        );
    }
}
