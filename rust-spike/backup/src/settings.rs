//! Install-wide backup controls. An unreadable saved choice never falls back to another folder.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const FILE: &str = "backup-settings.json";
#[derive(Clone)]
pub struct Settings {
    pub folder: Option<PathBuf>,
    pub hour: Option<u32>,
    pub last_day: Option<u64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: None,
            hour: Some(3),
            last_day: None,
        }
    }
}
impl Settings {
    pub fn json(&self, instance: &Path) -> Value {
        json!({"folder":self.folder.clone().unwrap_or_else(|| instance.join(crate::BACKUPS_FOLDER)),
            "hour":self.hour, "keep":"7 daily, 4 weekly", "lastDay":self.last_day})
    }
    pub fn save(&self, instance: &Path) -> Result<(), String> {
        let path = instance.join(FILE);
        let temporary = instance.join("backup-settings.tmp");
        let _ = std::fs::remove_file(&temporary);
        use std::io::Write;
        let mut file =
            crate::create_private_file(&temporary).map_err(|_| "backup settings unavailable")?;
        file.write_all(self.json(instance).to_string().as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| "backup settings unavailable")?;
        drop(file);
        keystore::replace_private_file(&temporary, &path)
            .map_err(|_| "backup settings unavailable")?;
        #[cfg(unix)]
        std::fs::File::open(instance)
            .and_then(|f| f.sync_all())
            .map_err(|_| "backup settings unavailable")?;
        Ok(())
    }
}
pub fn read(instance: &Path) -> Result<Settings, String> {
    let bytes = match std::fs::read(instance.join(FILE)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(_) => return Err("backup settings unavailable".into()),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "backup settings damaged")?;
    let folder = value["folder"]
        .as_str()
        .map(PathBuf::from)
        .ok_or("backup settings damaged")?;
    let hour = if value["hour"].is_null() {
        None
    } else {
        Some(
            value["hour"]
                .as_u64()
                .filter(|h| [3, 23].contains(h))
                .ok_or("backup settings damaged")? as u32,
        )
    };
    Ok(Settings {
        folder: Some(folder),
        hour,
        last_day: value["lastDay"].as_u64(),
    })
}
/// Only an existing real directory outside the instance may be selected. The operator owns it;
/// Moss puts this instance's archives in its own child, never mixes them with another instance.
pub fn choose_folder(instance: &Path, parent: &Path) -> Result<PathBuf, String> {
    if !parent.is_absolute() || !std::fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir()) {
        return Err("backup folder unavailable".into());
    }
    let parent = parent
        .canonicalize()
        .map_err(|_| "backup folder unavailable")?;
    let root = instance
        .canonicalize()
        .map_err(|_| "backup folder unavailable")?;
    if parent.starts_with(&root) || root.starts_with(&parent) {
        return Err("choose an independent backup folder".into());
    }
    use sha2::{Digest, Sha256};
    let identity = hex::encode(Sha256::digest(root.to_string_lossy().as_bytes()));
    let folder = parent.join(format!("moss-{}", &identity[..16]));

    Ok(folder)
}

/// Copy the encrypted archives and ledger before selecting a new folder. The source is
/// retained; a failed copy never changes the saved folder. Caller holds the operation lock.
pub fn relocate(instance: &Path, parent: &Path, saved: &mut Settings) -> Result<(), String> {
    let destination = choose_folder(instance, parent)?;
    let source = crate::backups_dir(instance)?;
    if destination == source {
        return Ok(());
    }
    if destination.exists() {
        return Err("backup folder already exists".into());
    }
    let staging =
        destination.with_extension(format!("copy-{}", hex::encode(rand::random::<[u8; 8]>())));
    crate::create_private_dir(&staging).map_err(|_| "backup folder unavailable")?;
    let copy = crate::ledger::update(instance, |_| {
        for entry in std::fs::read_dir(&source).map_err(|_| "backup folder unavailable")? {
            let entry = entry.map_err(|_| "backup folder unavailable")?;
            if entry.file_name() == "ledger.lock" {
                continue;
            }
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                return Err("backup folder contains an unexpected entry".into());
            }
            use std::io::Write;
            let mut input =
                std::fs::File::open(entry.path()).map_err(|_| "backup folder unavailable")?;
            let mut output = crate::create_private_file(&staging.join(entry.file_name()))
                .map_err(|_| "backup folder unavailable")?;
            std::io::copy(&mut input, &mut output)
                .and_then(|_| output.flush())
                .and_then(|_| output.sync_all())
                .map_err(|_| "backup folder unavailable")?;
        }
        std::fs::rename(&staging, &destination).map_err(|_| "backup folder unavailable")?;
        saved.folder = Some(destination.clone());
        saved.save(instance)
    });
    if copy.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    copy
}
