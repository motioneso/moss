//! Append-only boundary records. Updates stay fenced until durable activation.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    path::Path,
};

pub struct Journal(File);
impl Journal {
    pub fn create(path: &Path) -> Result<Self> {
        let file = moss_backup::create_private_file(path)?;
        file.sync_all()?;
        sync_parent(path)?;
        Ok(Self(file))
    }
    pub fn record(&mut self, step: &str, data: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&json!({"step":step,"data":data}))?;
        bytes.push(b'\n');
        self.0.write_all(&bytes)?;
        self.0.sync_all()?;
        // A barrier only: CI kills the process externally at the durable boundary.
        if std::env::var("MOSS_UPDATE_PAUSE_STEP").as_deref() == Ok(step) {
            if let Some(marker) = std::env::var_os("MOSS_UPDATE_PAUSE_FILE") {
                moss_backup::test_pause(
                    Path::new(&marker),
                    &serde_json::to_string(&json!({"step":step,"pid":std::process::id()}))?,
                )
                .map_err(anyhow::Error::msg)?;
            }
        }
        Ok(())
    }
    pub fn resume(path: &Path) -> Result<(Self, Vec<Value>)> {
        let bytes = fs::read(path)?;
        // A power loss can leave an incomplete final append. No action was authorized by it.
        let end = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let records = bytes[..end]
            .split(|b| *b == b'\n')
            .filter(|b| !b.is_empty())
            .map(serde_json::from_slice)
            .collect::<Result<Vec<Value>, _>>()?;
        // Windows append-only access cannot truncate a torn tail. The update lock keeps this
        // cursor exclusive; open for ordinary writes and seek past the complete records.
        let mut file = fs::OpenOptions::new().read(true).write(true).open(path)?;
        file.set_len(end as u64)?;
        file.sync_all()?;
        file.seek(SeekFrom::End(0))?;
        Ok((Self(file), records))
    }
}

pub fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => sync_parent(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub fn select(programs: &Path, install: &Path) -> Result<()> {
    let selector = programs.join("current.next");
    remove(&selector)?;
    write_new(
        &selector,
        install
            .file_name()
            .context("Missing version")?
            .as_encoded_bytes(),
    )?;
    #[cfg(windows)]
    keystore::replace_private_file(&selector, &programs.join("current"))?;
    #[cfg(not(windows))]
    rename(&selector, &programs.join("current"))?;
    sync_parent(&programs.join("current"))
}
pub fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(
        path.parent()
            .ok_or_else(|| anyhow::anyhow!("Missing parent"))?,
    )?
    .sync_all()?;
    #[cfg(windows)]
    let _ = path;
    Ok(())
}
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = moss_backup::create_private_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    sync_parent(path)
}
pub fn rename(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to)?;
    sync_parent(from)?;
    sync_parent(to)
}
/// Activation is a durable boundary, never inferred from a changed selector.
pub fn require_activation(path: &Path) -> Result<()> {
    let text = fs::read_to_string(path)?;
    let activated = text
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .any(|r| r["step"] == "activated");
    ensure!(
        activated,
        "Activation must be recorded before consumers start"
    );
    Ok(())
}
