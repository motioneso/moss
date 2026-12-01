//! Append-only boundary records. Updates stay fenced until durable activation.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Write,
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
        Ok(())
    }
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
