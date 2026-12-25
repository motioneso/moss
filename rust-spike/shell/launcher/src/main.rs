//! Small stable entrypoint: no window, server implementation or private data in this program.
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::PathBuf;
fn run() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if let Some(refusal) = std::env::current_exe()
        .ok()
        .and_then(|exe| moss_launcher::translocation_refusal(&exe))
    {
        moss_launcher::notify_translocation();
        return Err(refusal);
    }
    let mut args = std::env::args_os().skip(1);
    // Finder, a shortcut or a double-click passes no action: open the app.
    // Older macOS also passes a process-serial argument (-psn_...), which is no action either.
    let mut first = args.next();
    if first
        .as_ref()
        .is_some_and(|a| a.to_string_lossy().starts_with("-psn_"))
    {
        first = None;
    }
    let action = first.unwrap_or_else(|| "moss-app".into());
    let exe_folder = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("Missing launcher folder")?
        .to_owned();
    // Inside Moss.app the launcher sits in Contents/MacOS while the program
    // versions live in Contents/Resources/programs.
    let root = if exe_folder.join("current").is_file() {
        exe_folder.clone()
    } else if exe_folder.join("../Resources/programs/current").is_file() {
        exe_folder.join("../Resources/programs")
    } else {
        exe_folder
    };
    // Recover before resolving the instance folder: a crash can leave it between renames.
    if (action == "service-run"
        || action == "service-start"
        || action == "moss-app"
        || action == "moss-server")
        && root.join("update-pending.json").exists()
    {
        let pending: serde_json::Value = serde_json::from_slice(
            &std::fs::read(root.join("update-pending.json"))
                .map_err(|_| "app_update_recovery_needed")?,
        )
        .map_err(|_| "app_update_recovery_needed")?;
        let updater = pending["updater"]
            .as_str()
            .ok_or("app_update_recovery_needed")?;
        let status = moss_launcher::runtime::quiet_command(updater)
            .arg("recover")
            .arg(&root)
            .stdin(std::process::Stdio::null())
            .status()
            .map_err(|_| "app_update_recovery_needed")?;
        if !status.success() {
            return Err("app_update_recovery_needed: Keep both clusters and ask the owner to recover this server.".into());
        }
    }
    let install = if root.join("current").is_file() {
        moss_launcher::current(&root)?
    } else {
        root
    };
    if action == "moss-app" || action == "moss-server" {
        let name = action.to_str().ok_or("Invalid program")?;
        let status = moss_launcher::runtime::command(&install, name)
            .args(args)
            .status()
            .map_err(|e| e.to_string())?;
        std::process::exit(status.code().unwrap_or(1));
    }
    let folder = PathBuf::from(args.next().ok_or("A service needs an instance folder")?);
    if args.next().is_some() {
        return Err("Unexpected service arguments".into());
    }
    match action.to_str() {
        Some("service-start") => {
            moss_launcher::service::reset_failure(&folder)?;
            moss_launcher::service::start(&install, &folder)
        }
        Some("service-stop") => moss_launcher::service::stop(&install, &folder),
        Some("service-run") => moss_launcher::service::run(&install, &folder),
        Some("service-remove") => moss_launcher::service::remove(&install, &folder),
        _ => Err("Unknown Moss launcher action".into()),
    }
}
fn main() {
    if let Err(error) = run() {
        eprintln!("Moss service: {error}");
        std::process::exit(1);
    }
}
