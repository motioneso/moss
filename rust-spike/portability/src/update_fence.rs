//! Durable refusal while an instance is being replaced. Only the updater clears this marker.
use std::{fs, io, path::Path};

pub const FILE: &str = "update-fenced";
pub const ERROR: &str =
    "app_update_in_progress: Moss is updating. Changes are refused until the update finishes.";

pub fn check(instance: &Path) -> io::Result<()> {
    match fs::symlink_metadata(instance.join(FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(io::Error::other(ERROR)),
    }
}
