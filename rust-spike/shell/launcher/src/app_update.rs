//! Update helpers shared by the desktop app and the server. Both ask the installed updater for
//! the signed release, then run it and read progress from its journal. The updater decides
//! what is safe.
use moss_network::config::{private_read, private_write};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The six lines of the progress list, and the journal record that finishes each one.
pub const STEPS: [(&str, &str); 6] = [
    ("Downloaded", "downloaded"),
    ("Signature checked", "verified"),
    ("Backed up", "restored"),
    ("Updating your data", "migrated"),
    ("Checking", "checked"),
    ("Switching over", "activated"),
];

/// Written in the program folder so the server can show the same version row.
pub const CHECK_FILE: &str = "update-check.json";

const CHECK_LIMIT: Duration = Duration::from_secs(90);

/// How many progress lines are finished, given the journal's record names in order.
pub fn finished(records: &[String]) -> usize {
    STEPS
        .iter()
        .take_while(|(_, mark)| records.iter().any(|r| r == mark))
        .count()
}

pub fn message(code: &str) -> &'static str {
    match code {
        "app_update_failed_rolled_back" => "Update failed. Your previous version is running.",
        "app_update_recovery_needed" => "Moss needs your help to finish the update.",
        "app_update_verify_failed" => "This update is not signed by Moss.",
        "app_update_no_network" => {
            "Moss can't reach the internet. Check the connection and try again."
        }
        "app_update_feed_unavailable" => {
            "The update server isn't answering right now. Try again later."
        }
        "app_update_busy" => "Another update check or install is already running.",
        "app_update_not_set_up" => "Updates aren't set up on this server.",
        "app_update_plan_unwritable" => {
            "Moss can't save its update settings. Check that its program folder is writable."
        }
        "app_update_helper_missing" => {
            "The Moss updater program is missing or won't start. Reinstall Moss."
        }
        "app_update_timeout" => "The update check took too long. Try again.",
        "app_update_bad_reply" => "The updater gave an answer Moss couldn't read.",
        "app_update_check_failed" => {
            "Moss couldn't get a usable answer from the update server. Try again later."
        }
        _ => "Could not check for updates.",
    }
}

/// Maps the updater's stderr to one of its fixed public codes.
pub fn code_from(stderr: &str) -> &'static str {
    // A rate-limited or erroring feed is a temporary refusal, not a broken install.
    if stderr.contains("app_update_feed_skip") {
        return "app_update_feed_unavailable";
    }
    for code in [
        "app_update_failed_rolled_back",
        "app_update_verify_failed",
        "app_update_no_network",
        "app_update_check_failed",
        "app_update_busy",
    ] {
        if stderr.contains(code) {
            return code;
        }
    }
    "app_update_recovery_needed"
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub feed: String,
    /// Omit both `keyId` and `publicKey` for release builds to use Moss's pinned production key.
    #[serde(default)]
    pub key_id: Option<String>,
    /// File names inside the program folder, never paths.
    #[serde(default)]
    pub public_key: Option<String>,
    pub feed_ca: Option<String>,
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A refused check or install: a public code, plus a short reason for the local log.
#[derive(Debug, PartialEq)]
pub struct Failure {
    pub code: &'static str,
    pub reason: &'static str,
}

fn refuse(code: &'static str, reason: &'static str) -> Failure {
    Failure { code, reason }
}

#[derive(Clone)]
pub struct Updates {
    pub programs: PathBuf,
    pub install: PathBuf,
    pub instance: PathBuf,
}

impl Updates {
    /// An installed Moss keeps versions under a program folder. A copy run from a build
    /// folder has none, so no update is ever offered for it.
    pub fn new(install: &Path, instance: &Path) -> Option<Self> {
        let versions = install.parent()?;
        (versions.file_name()? == "versions").then(|| Self {
            programs: versions.parent().unwrap().to_path_buf(),
            install: install.to_path_buf(),
            instance: instance.to_path_buf(),
        })
    }

    pub fn current(&self) -> String {
        std::fs::read_to_string(self.programs.join("current"))
            .map(|v| v.trim().to_owned())
            .unwrap_or_default()
    }

    pub fn config(&self) -> Option<Config> {
        serde_json::from_slice::<Config>(&std::fs::read(self.programs.join("update.json")).ok()?)
            .ok()
            .filter(|c| {
                let trust_ok = match (&c.key_id, &c.public_key) {
                    (None, None) => true,
                    (Some(id), Some(key)) => !id.is_empty() && plain_name(key),
                    _ => false,
                };
                trust_ok && c.feed_ca.as_deref().is_none_or(plain_name)
            })
    }

    pub fn plan(&self, config: &Config) -> Result<PathBuf, String> {
        let plan = json!({
            "programs": self.programs,
            "instance": self.instance,
            "feed": config.feed,
            "keyId": config.key_id,
            "publicKey": config.public_key.as_ref().map(|n| self.programs.join(n)),
            "feedCa": config.feed_ca.as_ref().map(|n| self.programs.join(n)),
        });
        let path = self.programs.join("update-plan.json");
        private_write(
            &path,
            &serde_json::to_vec(&plan).map_err(|_| "Cannot write the update plan")?,
        )?;
        Ok(path)
    }

    fn updater(&self) -> PathBuf {
        self.install
            .join(format!("moss-update{}", std::env::consts::EXE_SUFFIX))
    }

    /// The row the Settings screens show.
    pub fn version_row(&self) -> Value {
        let saved = self.saved_check();
        let failed = saved["failed"].as_bool().unwrap_or(false);
        // Only the plain message leaves here, never the stored code or any raw text.
        let error =
            failed.then(|| message(saved["error"].as_str().unwrap_or("app_update_check_failed")));
        json!({
            "version": self.current(),
            "checkedAt": saved["checkedAt"],
            "latest": saved["latest"],
            "failed": saved["failed"],
            "checkError": error,
        })
    }

    /// Saves one check. A failed check keeps the last release it found and records the cause.
    pub fn save_check(&self, latest: Option<&str>, failure: Option<&str>) {
        let kept = match (latest, failure) {
            (None, Some(_)) => self.saved_check()["latest"].as_str().map(str::to_owned),
            _ => latest.map(str::to_owned),
        };
        let _ = private_write(
            &self.programs.join(CHECK_FILE),
            json!({"checkedAt": now(), "latest": kept, "failed": failure.is_some(),
                   "error": failure})
            .to_string()
            .as_bytes(),
        );
    }

    fn saved_check(&self) -> Value {
        private_read(&self.programs.join(CHECK_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null)
    }

    /// Asks the feed what it offers and saves the answer. Never stops or changes anything.
    pub fn run_check(&self) -> Result<String, Failure> {
        let result = self.ask_feed();
        match &result {
            Ok(version) => self.save_check(Some(version), None),
            Err(failure) => self.save_check(None, Some(failure.code)),
        }
        result
    }

    fn ask_feed(&self) -> Result<String, Failure> {
        let config = self.config().ok_or(refuse(
            "app_update_not_set_up",
            "this install has no update settings",
        ))?;
        let plan = self.plan(&config).map_err(|_| {
            refuse(
                "app_update_plan_unwritable",
                "the update plan could not be written",
            )
        })?;
        let mut child = crate::runtime::quiet_command(self.updater())
            .args(["check"])
            .arg(&plan)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| {
                refuse(
                    "app_update_helper_missing",
                    "the updater program could not be started",
                )
            })?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < CHECK_LIMIT => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(refuse(
                        "app_update_timeout",
                        "the updater timed out or could not be watched",
                    ));
                }
            }
        };
        let (stdout, stderr) = child
            .wait_with_output()
            .map(|o| {
                (
                    String::from_utf8_lossy(&o.stdout).into_owned(),
                    String::from_utf8_lossy(&o.stderr).into_owned(),
                )
            })
            .unwrap_or_default();
        if !status.success() {
            return Err(refuse(
                code_from(&stderr),
                "the updater exited with an error",
            ));
        }
        serde_json::from_str::<Value>(stdout.trim())
            .ok()
            .and_then(|v| v["version"].as_str().map(str::to_owned))
            .ok_or(refuse(
                "app_update_bad_reply",
                "the updater reply named no version",
            ))
    }

    fn journals(&self) -> Vec<PathBuf> {
        let Some(parent) = self.instance.parent() else {
            return Vec::new();
        };
        std::fs::read_dir(parent)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("update-"))
            .map(|e| e.path().join("journal.jsonl"))
            .collect()
    }

    fn records(path: &Path) -> Vec<String> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v["step"].as_str().map(str::to_owned))
            .collect()
    }

    /// Runs the updater and calls `progress` with the number of finished lines whenever it
    /// changes. Returns the version now current.
    pub fn run_apply(&self, mut progress: impl FnMut(usize)) -> Result<String, Failure> {
        let config = self.config().ok_or(refuse(
            "app_update_not_set_up",
            "this install has no update settings",
        ))?;
        let plan = self.plan(&config).map_err(|_| {
            refuse(
                "app_update_plan_unwritable",
                "the update plan could not be written",
            )
        })?;
        let before = self.journals();
        let mut child = crate::runtime::quiet_command(self.updater())
            .arg("apply")
            .arg(&plan)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| {
                refuse(
                    "app_update_helper_missing",
                    "the updater program could not be started",
                )
            })?;
        let mut shown = 0usize;
        progress(0);
        let status = loop {
            if let Some(path) = self.journals().into_iter().find(|p| !before.contains(p)) {
                let done = finished(&Self::records(&path));
                if done != shown {
                    shown = done;
                    progress(done);
                }
            }
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(150)),
                Err(_) => break None,
            }
        };
        let stderr = child
            .wait_with_output()
            .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
            .unwrap_or_default();
        match status {
            Some(status) if status.success() => {
                progress(STEPS.len());
                Ok(self.current())
            }
            _ => Err(refuse(
                code_from(&stderr),
                "the updater exited with an error",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn progress_follows_the_journal_in_order() {
        assert_eq!(finished(&names(&["preflight", "feed-received"])), 0);
        assert_eq!(finished(&names(&["downloaded"])), 1);
        assert_eq!(finished(&names(&["downloaded", "verified", "restored"])), 3);
        // A later step never counts when an earlier one is missing.
        assert_eq!(finished(&names(&["downloaded", "restored"])), 1);
    }

    #[test]
    fn each_code_has_its_own_message() {
        assert_eq!(
            message(code_from("app_update_failed_rolled_back: Keep")),
            "Update failed. Your previous version is running."
        );
        assert_eq!(
            message(code_from("app_update_recovery_needed: Keep")),
            "Moss needs your help to finish the update."
        );
        assert_eq!(
            message(code_from("app_update_verify_failed: Keep")),
            "This update is not signed by Moss."
        );
        assert_eq!(code_from("anything else"), "app_update_recovery_needed");
        assert_eq!(code_from("app_update_busy"), "app_update_busy");
        assert_eq!(
            code_from("app_update_feed_skip:503: Keep"),
            "app_update_feed_unavailable"
        );
        assert_eq!(
            code_from("app_update_no_network: Keep"),
            "app_update_no_network"
        );
    }

    #[test]
    fn every_refusal_code_has_a_plain_reason_of_its_own() {
        let codes = [
            "app_update_no_network",
            "app_update_feed_unavailable",
            "app_update_busy",
            "app_update_not_set_up",
            "app_update_plan_unwritable",
            "app_update_helper_missing",
            "app_update_timeout",
            "app_update_bad_reply",
            "app_update_verify_failed",
            "app_update_check_failed",
        ];
        let mut seen = std::collections::HashSet::new();
        for code in codes {
            let text = message(code);
            assert_ne!(
                text,
                message("anything else"),
                "{code} falls to the vague default"
            );
            assert!(seen.insert(text), "{code} repeats another reason");
            assert!(
                !text.contains(['/', '\\']) && !text.contains("http"),
                "{code}"
            );
        }
    }

    #[test]
    fn a_failed_check_keeps_the_release_it_already_found() {
        let root = std::env::temp_dir().join(format!("moss-update-keep-{}", uuid::Uuid::new_v4()));
        let install = root.join("versions/7.0.0");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(root.join("current"), "7.0.0\n").unwrap();
        let updates = Updates::new(&install, &root.join("instance")).unwrap();
        updates.save_check(Some("7.1.0"), None);
        updates.save_check(None, Some("app_update_no_network"));
        let row = updates.version_row();
        assert_eq!(row["latest"], "7.1.0");
        assert_eq!(row["failed"], true);
        assert_eq!(row["checkError"], message("app_update_no_network"));
        updates.save_check(Some("7.2.0"), None);
        let row = updates.version_row();
        assert_eq!(
            (row["latest"].as_str(), row["failed"].as_bool()),
            (Some("7.2.0"), Some(false))
        );
        assert!(row["checkError"].is_null());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_build_folder_is_never_updatable() {
        assert!(Updates::new(Path::new("/x/target/debug"), Path::new("/y")).is_none());
        assert!(Updates::new(Path::new("/x/programs/versions/7.0.0"), Path::new("/y")).is_some());
    }

    #[test]
    fn an_unconfigured_install_cannot_run_an_update() {
        let root = std::env::temp_dir().join(format!("moss-update-apply-{}", uuid::Uuid::new_v4()));
        let install = root.join("versions/7.0.0");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(root.join("current"), "7.0.0\n").unwrap();
        let updates = Updates::new(&install, &root.join("instance")).unwrap();
        let mut seen = Vec::new();
        let refused = updates.run_apply(|n| seen.push(n)).unwrap_err();
        assert_eq!(refused.code, "app_update_not_set_up");
        assert!(seen.is_empty(), "no progress before the updater starts");
        std::fs::remove_dir_all(root).unwrap();
    }
}
