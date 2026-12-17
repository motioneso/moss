//! Native check of the shared policy, including output and failure status preservation.
#![cfg(windows)]

use moss_launcher::runtime::quiet_command;

#[test]
fn child_probe() {
    if std::env::var_os("MOSS_CONSOLE_PROBE").is_none() {
        return;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleWindow() -> isize;
    }
    // SAFETY: this queries the calling process and takes no arguments.
    println!("console={}", unsafe { GetConsoleWindow() });
    eprintln!("probe stderr");
    std::process::exit(7);
}

#[test]
fn helper_has_no_console_and_keeps_output_and_exit_status() {
    let output = quiet_command(std::env::current_exe().unwrap())
        .args(["--exact", "child_probe", "--nocapture"])
        .env("MOSS_CONSOLE_PROBE", "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(7));
    assert!(String::from_utf8_lossy(&output.stdout).contains("console=0"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("probe stderr"));
}
