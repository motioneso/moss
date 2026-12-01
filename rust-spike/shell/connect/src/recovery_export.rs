//! Explicit desktop-only recovery-sheet export. Input never becomes a command argument.
use std::path::PathBuf;

#[cfg(target_os = "linux")]
fn choose() -> Option<PathBuf> {
    use gtk::prelude::*;
    let dialog = gtk::FileChooserDialog::new(
        Some("Save as file"),
        None::<&gtk::Window>,
        gtk::FileChooserAction::Save,
    );
    dialog.set_current_name("Moss recovery key.txt");
    dialog.add_buttons(&[
        ("Cancel", gtk::ResponseType::Cancel),
        ("Save as file", gtk::ResponseType::Accept),
    ]);
    let selected = (dialog.run() == gtk::ResponseType::Accept)
        .then(|| dialog.filename())
        .flatten();
    dialog.close();
    selected
}
#[cfg(any(target_os = "macos", windows))]
fn choose() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("osascript").args(["-e",
        "POSIX path of (choose file name with prompt \"Save as file\" default name \"Moss recovery key.txt\")"])
        .output().ok()?;
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("powershell.exe").creation_flags(0x0800_0000)
            .args(["-NoProfile", "-STA", "-Command", "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object System.Windows.Forms.SaveFileDialog; $d.FileName='Moss recovery key.txt'; if($d.ShowDialog() -eq 'OK'){[Console]::OutputEncoding=[Text.Encoding]::UTF8; Write-Output $d.FileName}"])
            .output().ok()?
    };
    if !result.status.success() {
        return None;
    }
    let path = String::from_utf8(result.stdout).ok()?;
    (!path.trim().is_empty()).then(|| path.trim().into())
}

pub fn save(words: &str) {
    use std::io::Write;
    let Some(path) = choose() else {
        return;
    };
    // Never overwrite an existing document. This is an explicit owner-held plaintext copy.
    #[cfg(windows)]
    let created = portability::windows_private::create_file(&path);
    #[cfg(not(windows))]
    let created = moss_backup::create_private_file(&path);
    if let Ok(mut file) = created {
        let written = file
            .write_all(words.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .and_then(|_| file.sync_all());
        if written.is_err() {
            drop(file);
            let _ = std::fs::remove_file(path);
        }
    }
}

pub fn settings() {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "linux")]
    let mut command = Command::new("gnome-control-center");
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg("x-apple.systempreferences:com.apple.Passwords");
        c
    };
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("explorer.exe");
        c.arg("ms-settings:signinoptions");
        c
    };
    if let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}
