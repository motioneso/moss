//! M1 disk encryption result. Shows what the install check found for the data folder.
//! "On" needs a verified result and a protection claim. Anything else never earns it.
use bundled_db::at_rest::{Report, Status};
use serde_json::{json, Value};
use std::path::Path;

/// The screen state for one result.
pub fn state(status: Status, claim_protection: bool, message: &str) -> Value {
    let shown = match status {
        Status::Verified if claim_protection => "on",
        Status::Off => "off",
        _ => "unknown",
    };
    json!({"screen":"disk","disk":shown,"message":message})
}

pub fn from_report(report: &Report) -> Value {
    state(report.status, report.claim_protection, &report.message)
}

/// Reads the JSON the install check emits (`moss-db at-rest`).
pub fn from_json(report: &Value) -> Value {
    let status = match report["status"].as_str() {
        Some("verified") => Status::Verified,
        Some("off") => Status::Off,
        _ => Status::Unknown,
    };
    state(
        status,
        report["claim_protection"].as_bool().unwrap_or(false),
        report["message"].as_str().unwrap_or(""),
    )
}

/// Checks the folder that holds the new server's data, plus swap and crash dumps.
pub fn check(data: &Path) -> Value {
    let paths = vec![("Data folder".to_string(), data.to_path_buf())];
    #[cfg(target_os = "linux")]
    let report = bundled_db::at_rest::linux::report(&paths, Ok(None), &[]);
    #[cfg(target_os = "macos")]
    let report = bundled_db::at_rest::macos::report(&paths);
    #[cfg(windows)]
    let report = bundled_db::at_rest::windows::report(&paths);
    from_report(&report)
}

/// Opens the operating system's disk encryption settings. Failure to open is not an error
/// the person can act on, so it is ignored.
pub fn open_settings() {
    #[cfg(target_os = "macos")]
    let command = (
        "open",
        vec!["x-apple.systempreferences:com.apple.preference.security"],
    );
    #[cfg(windows)]
    let command = (
        "cmd",
        vec!["/C", "start", "", "ms-settings:deviceencryption"],
    );
    #[cfg(target_os = "linux")]
    let command = ("xdg-open", vec!["settings://privacy"]);
    let _ = moss_launcher::runtime::quiet_command(command.0)
        .args(command.1)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_needs_verified_and_a_claim() {
        assert_eq!(state(Status::Verified, true, "")["disk"], "on");
        assert_eq!(state(Status::Verified, false, "")["disk"], "unknown");
        assert_eq!(state(Status::Unknown, true, "")["disk"], "unknown");
        assert_eq!(state(Status::Off, true, "")["disk"], "off");
    }

    #[test]
    fn json_report_maps_the_same_way() {
        let on = json!({"status":"verified","claim_protection":true,"message":"x"});
        assert_eq!(from_json(&on)["disk"], "on");
        let no_claim = json!({"status":"verified","claim_protection":false,"message":"x"});
        assert_eq!(from_json(&no_claim)["disk"], "unknown");
        assert_eq!(from_json(&json!({"status":"off"}))["disk"], "off");
        assert_eq!(from_json(&json!({}))["disk"], "unknown");
    }
}
