//! Finder, a Start menu entry or a double-click starts the launcher with no arguments.
//! That must open the app, exactly as `moss-app` does.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

fn install() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("moss-plain-{}", uuid::Uuid::new_v4()));
    let version = root.join("versions/1.0.0");
    std::fs::create_dir_all(&version).unwrap();
    let root = root.canonicalize().unwrap();
    std::fs::write(root.join("current"), "1.0.0").unwrap();
    std::fs::copy(
        env!("CARGO_BIN_EXE_moss-launcher"),
        root.join("moss-launcher"),
    )
    .unwrap();
    let app = root.join("versions/1.0.0/moss-app");
    std::fs::write(
        &app,
        "#!/bin/sh\necho \"started $*\" > \"$(dirname \"$0\")/../../marker\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
    root
}

fn run(args: &[&str]) -> (std::process::ExitStatus, Option<String>) {
    let root = install();
    let status = std::process::Command::new(root.join("moss-launcher"))
        .args(args)
        .stdin(std::process::Stdio::null())
        .status()
        .unwrap();
    let marker = std::fs::read_to_string(root.join("marker")).ok();
    std::fs::remove_dir_all(root).unwrap();
    (status, marker)
}

#[test]
fn no_arguments_opens_the_app() {
    let (status, marker) = run(&[]);
    assert!(status.success());
    assert_eq!(marker.as_deref(), Some("started \n"));
}

#[test]
fn moss_app_still_opens_the_app() {
    let (status, marker) = run(&["moss-app"]);
    assert!(status.success());
    assert_eq!(marker.as_deref(), Some("started \n"));
}

#[test]
fn a_finder_process_serial_argument_opens_the_app() {
    let (status, marker) = run(&["-psn_0_12345"]);
    assert!(status.success());
    assert_eq!(marker.as_deref(), Some("started \n"));
}

#[test]
fn an_unknown_action_is_still_refused() {
    let (status, marker) = run(&["nonsense", "/tmp/x"]);
    assert!(!status.success());
    assert!(marker.is_none());
}
