//! Durable refusal while an instance is being replaced. Only the updater clears this marker.
use std::{fs, io, path::Path};

pub const PROTOCOL: &str = "moss-update-fence-v2-cohort";
pub const CONSUMERS: &str = "update-consumers.lock";
pub const FILE: &str = "update-fenced";
pub const ERROR: &str =
    "app_update_in_progress: Moss is updating. Changes are refused until the update finishes.";

/// Written when an import is rolled back to the old app. A retired instance never starts again.
pub const RETIRED: &str = "instance-retired";
pub const RETIRED_ERROR: &str =
    "app_import_rolled_back: This Moss copy was rolled back to the old app and cannot start again.";

pub fn check(instance: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(instance).is_ok_and(|m| m.is_dir()) {
        return Err(io::Error::other(ERROR));
    }
    if fs::symlink_metadata(instance.join(RETIRED)).is_ok() {
        return Err(io::Error::other(RETIRED_ERROR));
    }
    match fs::symlink_metadata(instance.join(FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(io::Error::other(ERROR)),
    }
}

/// Every server and one-shot child holds this guard until it exits. The updater drains
/// these shared holders before capture. A queued start checks the persistent marker again.
pub fn consumer(instance: &Path) -> io::Result<fs::File> {
    check(instance)?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(instance.join(CONSUMERS))?;
    if !crate::file_lock::try_shared(&file)? {
        return Err(io::Error::other(ERROR));
    }
    check(instance)?;
    Ok(file)
}
