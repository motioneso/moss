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

/// Why a folder cannot take this instance's backups. Each maps to one plain message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderProblem {
    /// Not a full path to an existing folder.
    NotFound,
    /// Inside Moss's own data, or holding it.
    InsideMoss,
    /// Backups already go there.
    Same,
    /// This instance's backup folder already exists there.
    HasBackups,
    NoSpace,
    NotWritable,
    /// A copied file did not match its original.
    Mismatch,
    Unavailable,
}

impl FolderProblem {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "app_backup_folder_missing",
            Self::InsideMoss => "app_backup_folder_inside",
            Self::Same => "app_backup_folder_same",
            Self::HasBackups => "app_backup_folder_taken",
            Self::NoSpace => "app_backup_disk_full",
            Self::NotWritable => "app_backup_permission",
            Self::Mismatch => "app_backup_copy_mismatch",
            Self::Unavailable => "app_backup_unavailable",
        }
    }

    fn from_io(error: &std::io::Error) -> Self {
        let full: &[i32] = if cfg!(windows) { &[39, 112] } else { &[28] };
        if error.raw_os_error().is_some_and(|n| full.contains(&n)) {
            Self::NoSpace
        } else if error.kind() == std::io::ErrorKind::PermissionDenied {
            Self::NotWritable
        } else {
            Self::Unavailable
        }
    }
}

/// What a move to a checked folder would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderCheck {
    /// The child folder that will hold the backups.
    pub destination: PathBuf,
    /// Backups to copy.
    pub count: u64,
    /// Bytes to copy, ledger included.
    pub bytes: u64,
    /// Free bytes on the chosen drive, when the system reports it.
    pub free: Option<u64>,
    /// The old folder is unreachable, so the new one starts empty.
    pub fresh: bool,
}

/// Room left beyond the copy itself, so a move never fills the drive to the last byte.
const SPARE_BYTES: u64 = 16 << 20;

/// Checks a chosen folder without changing anything except a short-lived write probe.
pub fn check_folder(instance: &Path, parent: &Path) -> Result<FolderCheck, FolderProblem> {
    if !parent.is_absolute() || !std::fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir()) {
        return Err(FolderProblem::NotFound);
    }
    let destination = choose_folder(instance, parent).map_err(|e| {
        if e.contains("independent") {
            FolderProblem::InsideMoss
        } else {
            FolderProblem::NotFound
        }
    })?;
    let source = crate::backups_dir(instance);
    if source.as_ref().is_ok_and(|source| *source == destination) {
        return Err(FolderProblem::Same);
    }
    if std::fs::symlink_metadata(&destination).is_ok() {
        return Err(FolderProblem::HasBackups);
    }
    let probe = parent.join(format!(
        ".moss-write-check-{}",
        hex::encode(rand::random::<[u8; 8]>())
    ));
    crate::create_private_file(&probe)
        .and_then(|file| file.sync_all())
        .map_err(|e| FolderProblem::from_io(&e))?;
    let _ = std::fs::remove_file(&probe);
    let (count, bytes, fresh) = match source {
        Ok(source) if source.is_dir() => {
            let (count, bytes) = measure(&source).map_err(|_| FolderProblem::Unavailable)?;
            (count, bytes, false)
        }
        // The default folder before the first backup holds nothing to copy.
        Ok(_) => (0, 0, false),
        Err(_) => (0, 0, true),
    };
    let free = portability::disk::free_bytes(parent).ok();
    if free.is_some_and(|free| free < bytes.saturating_add(SPARE_BYTES)) {
        return Err(FolderProblem::NoSpace);
    }
    Ok(FolderCheck {
        destination,
        count,
        bytes,
        free,
        fresh,
    })
}

/// Counts archives and totals the bytes a move copies.
fn measure(source: &Path) -> std::io::Result<(u64, u64)> {
    let (mut count, mut bytes) = (0, 0);
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_name() == "ledger.lock" {
            continue;
        }
        bytes += entry.metadata()?.len();
        if entry
            .file_name()
            .to_string_lossy()
            .ends_with(crate::ARCHIVE_SUFFIX)
        {
            count += 1;
        }
    }
    Ok((count, bytes))
}

/// Copies one file into a new owner-only file and flushes it to disk.
fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let mut input = std::fs::File::open(from)?;
    let mut output = crate::create_private_file(to)?;
    std::io::copy(&mut input, &mut output)?;
    output.flush()?;
    output.sync_all()
}

/// Length and SHA-256 of a file, read back from disk.
fn digest(path: &Path) -> std::io::Result<(u64, Vec<u8>)> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let length = std::io::copy(&mut file, &mut hasher)?;
    Ok((length, hasher.finalize().to_vec()))
}

/// The result of a finished move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub folder: PathBuf,
    pub count: u64,
    pub fresh: bool,
}

/// Copies the encrypted archives and ledger to a checked folder, then selects it. `progress`
/// hears (copied, total) after each archive. Every copy is read back and must match its
/// original before the folder changes. The source is retained; a failure never changes the
/// saved folder. Caller holds the operation lock, which every backup writer also takes.
pub fn relocate_with(
    instance: &Path,
    parent: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Moved, FolderProblem> {
    relocate_using(instance, parent, progress, &mut copy_file)
}

fn relocate_using(
    instance: &Path,
    parent: &Path,
    progress: &mut dyn FnMut(u64, u64),
    copy: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<Moved, FolderProblem> {
    let check = check_folder(instance, parent)?;
    let destination = check.destination.clone();
    if check.fresh {
        // An explicit Change folder can recover from a disconnected old drive.
        // Leave that drive's archives untouched and start in the chosen empty folder.
        crate::create_private_dir(&destination).map_err(|e| FolderProblem::from_io(&e))?;
        if let Err(problem) = select(instance, &destination, true) {
            let _ = std::fs::remove_dir(&destination);
            return Err(problem);
        }
        return Ok(Moved {
            folder: destination,
            count: 0,
            fresh: true,
        });
    }
    let source = crate::backups_dir(instance).map_err(|_| FolderProblem::Unavailable)?;
    clear_stale_copies(&destination);
    let staging =
        destination.with_extension(format!("copy-{}", hex::encode(rand::random::<[u8; 8]>())));
    let result = (|| {
        crate::create_private_dir(&staging).map_err(|e| FolderProblem::from_io(&e))?;
        let mut copied = 0;
        progress(0, check.count);
        if source.is_dir() {
            for entry in std::fs::read_dir(&source).map_err(|_| FolderProblem::Unavailable)? {
                let entry = entry.map_err(|_| FolderProblem::Unavailable)?;
                if entry.file_name() == "ledger.lock" {
                    continue;
                }
                if !entry.file_type().is_ok_and(|t| t.is_file()) {
                    return Err(FolderProblem::Unavailable);
                }
                let target = staging.join(entry.file_name());
                copy(&entry.path(), &target).map_err(|e| FolderProblem::from_io(&e))?;
                let original = digest(&entry.path()).map_err(|_| FolderProblem::Unavailable)?;
                let written = digest(&target).map_err(|_| FolderProblem::Mismatch)?;
                if original != written {
                    return Err(FolderProblem::Mismatch);
                }
                if entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(crate::ARCHIVE_SUFFIX)
                {
                    copied += 1;
                    progress(copied, check.count);
                }
            }
        }
        // The ledger lock keeps readers off the old folder while it stops being the selected one.
        let mut problem = FolderProblem::Unavailable;
        crate::ledger::update(instance, |_| {
            std::fs::rename(&staging, &destination).map_err(|_| "backup folder unavailable")?;
            if let Err(error) = select(instance, &destination, false) {
                problem = error;
                let _ = std::fs::remove_dir_all(&destination);
                return Err("backup settings unavailable".into());
            }
            Ok(())
        })
        .map_err(|_| problem)?;
        Ok(copied)
    })();
    match result {
        Ok(count) => Ok(Moved {
            folder: destination,
            count,
            fresh: false,
        }),
        Err(problem) => {
            let _ = std::fs::remove_dir_all(&staging);
            Err(problem)
        }
    }
}

/// Saves the new folder over freshly read settings, so a long move never undoes a schedule
/// change saved while it ran.
fn select(instance: &Path, folder: &Path, clear_problem: bool) -> Result<(), FolderProblem> {
    let mut saved = read(instance).map_err(|_| FolderProblem::Unavailable)?;
    saved.folder = Some(folder.to_path_buf());
    if clear_problem {
        saved.problem = None;
    }
    saved.save(instance).map_err(|_| FolderProblem::Unavailable)
}

/// Removes staging folders an interrupted earlier move left beside the destination.
fn clear_stale_copies(destination: &Path) {
    let (Some(parent), Some(name)) = (destination.parent(), destination.file_name()) else {
        return;
    };
    let prefix = format!("{}.copy-", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix)
            && entry.file_type().is_ok_and(|t| t.is_dir())
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Moves to `parent` without progress. Choosing the folder already in use changes nothing.
pub fn relocate(instance: &Path, parent: &Path, saved: &mut Settings) -> Result<(), String> {
    match relocate_with(instance, parent, &mut |_, _| {}) {
        Ok(_) => {}
        Err(FolderProblem::Same) => return Ok(()),
        Err(problem) => return Err(problem.code().into()),
    }
    *saved = read(instance)?;
    Ok(())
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
        saved.save(root.path()).unwrap();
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

    /// An instance with `n` archives in its default folder.
    fn with_archives(n: u64) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        crate::ledger::list(root.path()).unwrap();
        let source = root.path().join(crate::BACKUPS_FOLDER);
        for i in 0..n {
            fs::write(
                source.join(format!("b{i}{}", crate::ARCHIVE_SUFFIX)),
                format!("encrypted archive {i}"),
            )
            .unwrap();
        }
        root
    }

    #[test]
    fn a_move_reports_progress_for_each_backup_and_ends_in_the_new_folder() {
        let root = with_archives(3);
        let parent = tempfile::tempdir().unwrap();
        let check = check_folder(root.path(), parent.path()).unwrap();
        assert_eq!((check.count, check.fresh), (3, false));
        assert!(check.bytes > 0);
        let mut seen = Vec::new();
        let moved = relocate_with(root.path(), parent.path(), &mut |done, total| {
            seen.push((done, total))
        })
        .unwrap();
        assert_eq!(seen, vec![(0, 3), (1, 3), (2, 3), (3, 3)]);
        assert_eq!(moved.count, 3);
        assert_eq!(crate::backups_dir(root.path()).unwrap(), moved.folder);
        assert_eq!(
            fs::read(moved.folder.join(format!("b2{}", crate::ARCHIVE_SUFFIX))).unwrap(),
            b"encrypted archive 2"
        );
        assert_eq!(
            check_folder(root.path(), parent.path()),
            Err(FolderProblem::Same)
        );
    }

    #[test]
    fn a_bad_folder_says_why_and_changes_nothing() {
        let root = with_archives(1);
        let elsewhere = tempfile::tempdir().unwrap();
        let file = elsewhere.path().join("file");
        fs::write(&file, b"x").unwrap();
        let check = |parent: &Path| check_folder(root.path(), parent).map(|_| ());
        assert_eq!(
            check(&elsewhere.path().join("missing")),
            Err(FolderProblem::NotFound)
        );
        assert_eq!(check(Path::new("relative")), Err(FolderProblem::NotFound));
        assert_eq!(check(&file), Err(FolderProblem::NotFound));
        assert_eq!(check(root.path()), Err(FolderProblem::InsideMoss));
        let taken = choose_folder(root.path(), elsewhere.path()).unwrap();
        fs::create_dir(&taken).unwrap();
        assert_eq!(check(elsewhere.path()), Err(FolderProblem::HasBackups));
        assert_eq!(
            relocate_with(root.path(), elsewhere.path(), &mut |_, _| {}).map(|_| ()),
            Err(FolderProblem::HasBackups)
        );
        assert!(!root.path().join(FILE).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = tempfile::tempdir().unwrap();
            fs::set_permissions(locked.path(), fs::Permissions::from_mode(0o500)).unwrap();
            // A superuser can write anywhere, so the refusal only shows for a normal account.
            if fs::write(locked.path().join("probe"), b"x").is_err() {
                assert_eq!(check(locked.path()), Err(FolderProblem::NotWritable));
            }
            fs::set_permissions(locked.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
    }

    #[test]
    fn a_copy_that_does_not_match_is_never_reported_as_success() {
        let root = with_archives(2);
        let parent = tempfile::tempdir().unwrap();
        let destination = choose_folder(root.path(), parent.path()).unwrap();
        let mut progress = Vec::new();
        // The copy lands short by one byte, as a failing drive might leave it.
        let mut bad_copy = |from: &Path, to: &Path| -> std::io::Result<()> {
            let mut bytes = fs::read(from)?;
            bytes.pop();
            crate::create_private_file(to).and_then(|mut f| {
                use std::io::Write;
                f.write_all(&bytes)
            })
        };
        let result = relocate_using(
            root.path(),
            parent.path(),
            &mut |done, total| progress.push((done, total)),
            &mut bad_copy,
        );
        assert_eq!(result.map(|_| ()), Err(FolderProblem::Mismatch));
        assert_eq!(progress, vec![(0, 2)]);
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
        assert!(!root.path().join(FILE).exists());
        assert_eq!(
            crate::backups_dir(root.path()).unwrap(),
            root.path().join(crate::BACKUPS_FOLDER)
        );
    }

    #[test]
    fn an_interrupted_earlier_move_leaves_no_staging_behind() {
        let root = with_archives(1);
        let parent = tempfile::tempdir().unwrap();
        let destination = choose_folder(root.path(), parent.path()).unwrap();
        let stale = destination.with_extension("copy-0011223344556677");
        fs::create_dir(&stale).unwrap();
        fs::write(stale.join("partial"), b"half").unwrap();
        relocate_with(root.path(), parent.path(), &mut |_, _| {}).unwrap();
        assert!(!stale.exists());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_move_keeps_a_schedule_saved_after_it_started() {
        let root = with_archives(1);
        let parent = tempfile::tempdir().unwrap();
        let mut hour_changed = false;
        relocate_with(root.path(), parent.path(), &mut |done, _| {
            if done == 1 && !hour_changed {
                let mut saved = read(root.path()).unwrap();
                saved.hour = Some(23);
                saved.save(root.path()).unwrap();
                hour_changed = true;
            }
        })
        .unwrap();
        assert_eq!(read(root.path()).unwrap().hour, Some(23));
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
