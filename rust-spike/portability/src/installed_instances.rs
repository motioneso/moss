//! Installed-instance inventory and generation checks, shared by app and service startup.
//! Registration is frozen while an update prepares the entire shared-program cohort.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
pub const BINDING: &str = "program-generation.json";
pub const ERROR_CODE: &str = "app_update_generation_mismatch";
pub const ERROR: &str = "This server needs a verified update. Keep its data and update all servers using this copy of Moss.";
fn refused() -> io::Error {
    io::Error::other(format!("{ERROR_CODE}: {ERROR}"))
}
fn json_file(path: &Path) -> io::Result<Value> {
    serde_json::from_slice(&fs::read(path)?).map_err(|_| refused())
}
fn write(path: &Path, value: &Value) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    #[cfg(unix)]
    fs::File::open(path.parent().ok_or_else(refused)?)?.sync_all()?;
    Ok(())
}
/// Inventory identity is canonical; Windows database roots need ordinary drive paths.
fn canonical(path: &Path) -> io::Result<PathBuf> {
    let real = path.canonicalize()?;
    #[cfg(windows)]
    if matches!(real.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::VerbatimDisk(_)))
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let ordinary: Vec<u16> = real.as_os_str().encode_wide().skip(4).collect();
        return Ok(PathBuf::from(std::ffi::OsString::from_wide(&ordinary)));
    }
    Ok(real)
}
/// Development payloads have no installed-version contract.
pub fn installation(install: &Path) -> io::Result<Option<(PathBuf, String)>> {
    let install = canonical(install)?;
    let Some(versions) = install
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "versions"))
    else {
        return Ok(None);
    };
    let root = versions.parent().ok_or_else(refused)?.to_path_buf();
    let version = install
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(refused)?
        .to_owned();
    Ok(Some((root, version)))
}
fn entry(root: &Path, instance: &Path) -> PathBuf {
    root.join("instances").join(format!(
        "{:x}.json",
        Sha256::digest(instance.to_string_lossy().as_bytes())
    ))
}
pub fn freeze(root: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(root.join("instances.lock"))?;
    if !crate::file_lock::try_exclusive(&file)? {
        return Err(io::Error::other(crate::update_fence::ERROR));
    }
    Ok(file)
}
/// Called only before the database of a newly-created instance exists.
pub fn register(install: &Path, instance: &Path) -> io::Result<()> {
    let Some((root, version)) = installation(install)? else {
        return Ok(());
    };
    let _freeze = freeze(&root)?;
    let instance = canonical(instance)?;
    if fs::read_to_string(root.join("current"))?.trim() != version {
        return Err(refused());
    }
    if instance.join(BINDING).exists() {
        check(install, &instance, false)?;
    }
    write_registration(&root, &version, &instance, &instance)
}
/// Bind an explicitly restored generation before publication. The caller holds the returned
/// inventory freeze until the restore publishes, so an update cannot miss this new server.
pub fn prepare_restore(
    install: &Path,
    staged: &Path,
    destination: &Path,
) -> io::Result<Option<fs::File>> {
    let Some((root, version)) = installation(install)? else {
        return Ok(None);
    };
    let freeze = freeze(&root)?;
    if destination.exists() || fs::read_to_string(root.join("current"))?.trim() != version {
        return Err(refused());
    }
    let parent = canonical(destination.parent().ok_or_else(refused)?)?;
    let instance = parent.join(destination.file_name().ok_or_else(refused)?);
    write_registration(&root, &version, &instance, staged)?;
    Ok(Some(freeze))
}
fn write_registration(
    root: &Path,
    version: &str,
    instance: &Path,
    folder: &Path,
) -> io::Result<()> {
    let dir = root.join("instances");
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&dir)?;
    }
    #[cfg(windows)]
    fs::create_dir_all(&dir)?;
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(refused());
    }
    write(
        &folder.join(BINDING),
        &json!({"programs":root,"version":version,"instance":instance}),
    )?;
    // A failed restore leaves a nonexistent inventory entry; cohort() ignores it.
    write(&entry(root, instance), &json!(instance))
}
/// Every installed start checks the recorded generation before starting or migrating a DB.
/// Only the updater may use a fenced, staged directory with the original instance identity.
pub fn check(install: &Path, folder: &Path, updating: bool) -> io::Result<()> {
    let Some((root, version)) = installation(install)? else {
        return Ok(());
    };
    let binding = json_file(&folder.join(BINDING)).map_err(|_| refused())?;
    let instance = PathBuf::from(binding["instance"].as_str().ok_or_else(refused)?);
    if binding["programs"] != json!(root)
        || binding["version"] != version
        || json_file(&entry(&root, &instance)).map_err(|_| refused())? != json!(instance)
    {
        return Err(refused());
    }
    if updating {
        if !folder.join(crate::update_fence::FILE).is_file() {
            return Err(refused());
        }
    } else {
        crate::update_fence::check(folder)?;
        if canonical(folder)? != instance
            || fs::read_to_string(root.join("current"))?.trim() != version
        {
            return Err(refused());
        }
    }
    Ok(())
}
/// Caller holds freeze through activation. Missing entries are deleted folders, never adopted data.
pub fn cohort(install: &Path, target: &Path) -> io::Result<Vec<PathBuf>> {
    let (root, _) = installation(install)?.ok_or_else(refused)?;
    let target = canonical(target)?;
    let mut members = Vec::new();
    for item in fs::read_dir(root.join("instances"))? {
        let item = item?;
        if !item.file_type()?.is_file() {
            return Err(refused());
        }
        let path = PathBuf::from(json_file(&item.path())?.as_str().ok_or_else(refused)?);
        match canonical(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
            Ok(real) if real != path || item.path() != entry(&root, &path) => return Err(refused()),
            _ => {}
        }
        check(install, &path, false)?;
        if !path.join("network.json").is_file() || !path.join("database").is_dir() {
            return Err(refused());
        }
        members.push(path);
    }
    members.sort();
    members.dedup();
    if !members.contains(&target) {
        return Err(refused());
    }
    members.retain(|p| p != &target);
    members.insert(0, target);
    Ok(members)
}
pub fn stage(install: &Path, staged: &Path) -> io::Result<()> {
    let (root, version) = installation(install)?.ok_or_else(refused)?;
    let mut binding = json_file(&staged.join(BINDING))?;
    if binding["programs"] != json!(root) || !staged.join(crate::update_fence::FILE).is_file() {
        return Err(refused());
    }
    binding["version"] = json!(version);
    write(&staged.join(BINDING), &binding)
}
