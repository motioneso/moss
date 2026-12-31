//! Runs the real `moss-confine` launcher on a program reached through a link, the way installers
//! lay out `bin/<name> -> versions/<n>`. Landlock checks the file the link points to.

#![cfg(target_os = "linux")]

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::process::Command;

use moss_agents::confine::{program_folder, status, Confinement, SYSTEM_READ};

#[test]
fn a_linked_program_starts_inside_the_confinement() {
    if !status().enforced {
        eprintln!("skipped: this kernel does not enforce Landlock");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let versions = dir.path().join("versions");
    let bin = dir.path().join("bin");
    let home = dir.path().join("home");
    for d in [&versions, &bin, &home] {
        std::fs::create_dir(d).unwrap();
    }
    let real = versions.join("1.0.0");
    std::fs::write(&real, "#!/bin/sh\necho started-inside\n").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).unwrap();
    let link = bin.join("agent");
    symlink(&real, &link).unwrap();

    let mut read: Vec<PathBuf> = SYSTEM_READ.iter().map(PathBuf::from).collect();
    read.extend(program_folder(&link));
    let confinement = Confinement {
        read,
        write: vec![home.clone()],
        launcher: PathBuf::from(env!("CARGO_BIN_EXE_moss-confine")),
        open_local_sockets: false,
    };
    let (launcher, args) = confinement.wrap(&link, &[]);
    let out = Command::new(launcher)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &home)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("started-inside"),
        "status {:?}, stdout {stdout:?}, stderr {stderr:?}",
        out.status
    );
}
