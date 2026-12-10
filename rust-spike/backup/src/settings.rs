//! Install-wide backup controls. An unreadable saved choice never falls back to another folder.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const FILE: &str = "backup-settings.json";
#[derive(Clone)]
pub struct Settings {
    pub folder: Option<PathBuf>,
    pub hour: Option<u32>,
    pub last_day: Option<u64>,
    pub problem: Option<&'static str>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: None,
            hour: Some(3),
            last_day: None,
            problem: None,
        }
    }
}
impl Settings {
    pub fn json(&self, instance: &Path) -> Value {
        json!({"folder":self.folder.clone().unwrap_or_else(|| instance.join(crate::BACKUPS_FOLDER)),
            "hour":self.hour, "keep":"7 daily, 4 weekly", "lastDay":self.last_day,"problem":self.problem})
    }
    pub fn save(&self, instance: &Path) -> Result<(), String> {
        let path = instance.join(FILE);
        let temporary = instance.join("backup-settings.tmp");
        let _ = std::fs::remove_file(&temporary);
        use std::io::Write;
        let mut file =
            crate::create_private_file(&temporary).map_err(|_| "backup settings unavailable")?;
        let mut value = self.json(instance);
        // Keep the default relative to the instance. A saved absolute spelling can differ
        // from the canonical path used by capture (notably Windows' verbatim prefix).
        value["folder"] = json!(self.folder);
        file.write_all(value.to_string().as_bytes())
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
    let folder = match value.get("folder") {
        Some(Value::Null) => None,
        Some(Value::String(path)) => Some(PathBuf::from(path)),
        _ => return Err("backup settings damaged".into()),
    };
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
        folder,
        hour,
        last_day: value["lastDay"].as_u64(),
        problem: match value["problem"].as_str() {
            Some("app_keystore_locked") => Some("app_keystore_locked"),
            Some("app_keystore_unavailable") => Some("app_keystore_unavailable"),
            Some("app_backup_unavailable") => Some("app_backup_unavailable"),
            Some("app_backup_disk_full") => Some("app_backup_disk_full"),
            Some("app_backup_permission") => Some("app_backup_permission"),
            Some("app_backup_database") => Some("app_backup_database"),
            Some("app_backup_failed") => Some("app_backup_failed"),
            _ => None,
        },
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
    let source = crate::backups_dir(instance);
    if source.as_ref().is_ok_and(|source| destination == *source) {
        return Ok(());
    }
    if destination.exists() {
        return Err("backup folder already exists".into());
    }
    let source = match source {
        Ok(source) => source,
        Err(_) => {
            // An explicit Change folder can recover from a disconnected old drive.
            // Leave that drive's archives untouched and start in the chosen empty folder.
            crate::create_private_dir(&destination).map_err(|_| "backup folder unavailable")?;
            saved.folder = Some(destination.clone());
            saved.problem = None;
            if let Err(error) = saved.save(instance) {
                let _ = std::fs::remove_dir(&destination);
                return Err(error);
            }
            return Ok(());
        }
    };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn default_folder_survives_canonical_instance_path_before_first_backup() {
        let root = tempfile::tempdir().unwrap();
        let instance = root.path().join("instance");
        fs::create_dir(&instance).unwrap();
        // Windows canonicalization also changes the spelling by adding a verbatim prefix.
        // Use a portable spelling difference to exercise the same saved-default boundary.
        let alias = instance.join("..").join("instance");
        Settings::default().save(&alias).unwrap();
        let resolved = crate::resolve_instance(&alias).unwrap();
        assert!(!resolved.join(crate::BACKUPS_FOLDER).exists());
        assert!(crate::ledger::list(&resolved).unwrap().is_empty());
        assert!(resolved.join(crate::BACKUPS_FOLDER).is_dir());
    }

    #[test]
    fn damaged_saved_choice_never_falls_back_to_default_archives() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(FILE), b"{").unwrap();
        assert!(crate::backups_dir(root.path()).is_err());
        assert!(crate::ledger::list(root.path()).is_err());
        assert!(!root.path().join(crate::BACKUPS_FOLDER).exists());
    }

    #[test]
    fn missing_selected_folder_is_not_recreated_as_an_empty_store() {
        let root = tempfile::tempdir().unwrap();
        let drive = tempfile::tempdir().unwrap();
        crate::ledger::list(root.path()).unwrap();
        let mut saved = Settings::default();
        relocate(root.path(), drive.path(), &mut saved).unwrap();
        let selected = crate::backups_dir(root.path()).unwrap();
        fs::write(selected.join("fixture.mossbak"), b"encrypted fixture bytes").unwrap();
        let offline = drive.path().join("offline");
        fs::rename(&selected, &offline).unwrap();
        assert!(crate::ledger::list(root.path()).is_err());
        assert!(!selected.exists());
        let replacement = tempfile::tempdir().unwrap();
        relocate(root.path(), replacement.path(), &mut saved).unwrap();
        assert!(crate::ledger::list(root.path()).unwrap().is_empty());
        assert_ne!(crate::backups_dir(root.path()).unwrap(), selected);
        assert!(!selected.exists());
        assert_eq!(
            fs::read(offline.join("fixture.mossbak")).unwrap(),
            b"encrypted fixture bytes"
        );
    }

    #[test]
    fn relocation_keeps_original_archives_and_selects_complete_copy() {
        let root = tempfile::tempdir().unwrap();
        let parent = tempfile::tempdir().unwrap();
        let source = root.path().join(crate::BACKUPS_FOLDER);
        crate::ledger::list(root.path()).unwrap();
        fs::write(source.join("fixture.mossbak"), b"encrypted fixture bytes").unwrap();
        let mut saved = Settings {
            hour: None,
            ..Settings::default()
        };
        relocate(root.path(), parent.path(), &mut saved).unwrap();
        let selected = crate::backups_dir(root.path()).unwrap();
        assert_ne!(selected, source);
        assert_eq!(
            fs::read(selected.join("fixture.mossbak")).unwrap(),
            b"encrypted fixture bytes"
        );
        assert_eq!(
            fs::read(source.join("fixture.mossbak")).unwrap(),
            b"encrypted fixture bytes"
        );
        assert_eq!(read(root.path()).unwrap().hour, None);
        assert!(relocate(root.path(), parent.path(), &mut saved).is_ok());
    }

    #[test]
    fn failed_copy_keeps_saved_folder_and_does_not_publish_partial_archives() {
        let root = tempfile::tempdir().unwrap();
        let parent = tempfile::tempdir().unwrap();
        crate::ledger::list(root.path()).unwrap();
        fs::create_dir(root.path().join(crate::BACKUPS_FOLDER).join("unexpected")).unwrap();
        let mut saved = Settings::default();
        let destination = choose_folder(root.path(), parent.path()).unwrap();
        assert!(relocate(root.path(), parent.path(), &mut saved).is_err());
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
        assert!(!root.path().join(FILE).exists());
        assert_eq!(
            crate::backups_dir(root.path()).unwrap(),
            root.path().join(crate::BACKUPS_FOLDER)
        );
    }

    #[test]
    fn rejects_instance_and_ancestor_as_destination() {
        let root = tempfile::tempdir().unwrap();
        let child = root.path().join("instance");
        fs::create_dir(&child).unwrap();
        assert!(choose_folder(&child, root.path()).is_err());
        assert!(choose_folder(&child, &child).is_err());
    }
}
