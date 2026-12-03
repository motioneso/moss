//! Per-instance package preparation, shared by new-server setup and first-run restore.
use std::path::Path;

/// Called only after the destination and its chosen port exist, before first server start.
/// Linux packages preload their firewalld service here; development installs have no helper.
/// Other platforms register their sign-in service on start and authorize firewall access in
/// Sharing. Runtime sharing never invokes this package installer or reloads firewalld.
pub fn install(folder: &Path, port: u16) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use std::{path::PathBuf, process::Stdio};
        let failed = "Moss could not finish this computer's setup.";
        let helper = Path::new("/usr/libexec/moss-package-install");
        if helper.is_file() {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
                .ok_or(failed)?;
            let status = std::process::Command::new("pkexec")
                .arg(helper)
                .arg("--instance")
                .arg(folder)
                .arg("--port")
                .arg(port.to_string())
                .arg("--config")
                .arg(config)
                .stdin(Stdio::null())
                .status()
                .map_err(|_| failed)?;
            if !status.success() {
                return Err(failed.into());
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (folder, port);
    Ok(())
}
