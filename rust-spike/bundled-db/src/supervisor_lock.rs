//! The canonical per-install supervisor lock, shared by the Unix supervisor and Windows
//! layout qualification. This does not authenticate a PID or implement Windows Stop.

use crate::layout::Layout;
use std::fs::File;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// Keeps the lock handle and its layout alive until the supervisor exits. In particular,
/// Windows ancestor pins must not disappear when the caller drops its Layout.
pub struct InstallLock {
    _file: File,
    _layout: Layout,
}

/// How long to wait out programs that are only checking whether a supervisor runs.
const READER_WAIT: Duration = Duration::from_secs(2);

/// Refuses at once when another supervisor holds the lock. Publish the PID only after acquiring
/// the OS lock, and never truncate another supervisor's PID on contention. A PID is diagnostic,
/// not process identity.
pub fn lock(layout: &Layout) -> Result<InstallLock, String> {
    let clock = Instant::now();
    let mut file = loop {
        if let Some(file) = try_lock(layout)? {
            break file;
        }
        if clock.elapsed() > READER_WAIT {
            return Err("lock file: status checks kept it busy".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A request already here was meant for an earlier supervisor. One for this supervisor can
    // only come after its PID is published below.
    let _ = std::fs::remove_file(layout.run.join(crate::stop_request::NAME));
    file.set_len(0)
        .and_then(|_| file.write_all(std::process::id().to_string().as_bytes()))
        .map_err(|e| format!("lock file: {e}"))?;
    Ok(InstallLock {
        _file: file,
        _layout: layout.clone(),
    })
}

/// `None` means the lock is held only by `status` or `stop`, which share it for a moment to look
/// for a supervisor. A shared lock succeeds beside them and fails beside a supervisor.
fn try_lock(layout: &Layout) -> Result<Option<File>, String> {
    let mut file = layout
        .open_supervisor_lock()
        .map_err(|e| format!("lock file: {e}"))?;
    if !portability::file_lock::try_exclusive(&file).map_err(|e| format!("lock file: {e}"))? {
        if portability::file_lock::try_shared(&file).map_err(|e| format!("lock file: {e}"))? {
            return Ok(None);
        }
        let mut holder = String::new();
        let _ = (&mut file).take(32).read_to_string(&mut holder);
        // A lock file is not an authenticated message. Only include a numeric PID in errors.
        let pid = holder.trim().parse::<u32>().ok();
        return Err(format!(
            "another supervisor (pid {}) is already running this install",
            pid.map(|pid| pid.to_string())
                .unwrap_or_else(|| "unknown".into())
        ));
    }
    Ok(Some(file))
}

impl InstallLock {
    /// Windows state replacement requires the same supervisor lock for the whole write.
    /// The guard always writes to its own pinned layout, never a separately supplied path.
    #[cfg(windows)]
    pub fn write_state(&self, bytes: &[u8]) -> std::io::Result<()> {
        self._layout.write_state(bytes)
    }
}

#[cfg(test)]
mod tests;
