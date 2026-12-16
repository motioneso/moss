//! M6 update states. Asks the installed updater for the signed release, then runs it and
//! reports progress from its journal. The updater, not this file, decides what is safe.
use moss_network::config::{private_read, private_write};
use safety_core::diag;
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
        _ => "Could not check for updates.",
    }
}

/// Maps the updater's stderr to one of its fixed public codes.
pub fn code_from(stderr: &str) -> &'static str {
    // A rate-limited or erroring feed is only a failed check for the person at the desktop.
    if stderr.contains("app_update_feed_skip") {
        return "app_update_check_failed";
    }
    for code in [
        "app_update_failed_rolled_back",
        "app_update_verify_failed",
        "app_update_check_failed",
        "app_update_busy",
    ] {
        if stderr.contains(code) {
            return if code == "app_update_busy" {
                "app_update_check_failed"
            } else {
                code
            };
        }
    }
    "app_update_recovery_needed"
}

/// What the app does with the result of a check.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// Offer the release, waiting for the person.
    Offer(String),
    /// Install it now because automatic updates are on.
    Install(String),
    /// Show the result (only for a check the person asked for).
    Show,
    Nothing,
}

pub fn next(state: &Value, manual: bool, automatic: bool) -> Next {
    match (state["status"].as_str(), state["version"].as_str()) {
        (Some("available"), Some(version)) if automatic => Next::Install(version.to_owned()),
        (Some("available"), Some(version)) => Next::Offer(version.to_owned()),
        _ if manual => Next::Show,
        _ => Next::Nothing,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    feed: String,
    /// Omit both `keyId` and `publicKey` for release builds to use Moss's pinned production key.
    #[serde(default)]
    key_id: Option<String>,
    /// File names inside the program folder, never paths.
    #[serde(default)]
    public_key: Option<String>,
    feed_ca: Option<String>,
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct Updates {
    programs: PathBuf,
    install: PathBuf,
    instance: PathBuf,
}

impl Updates {
    /// Prefer the open or last local server when it still exists. Otherwise discover an
    /// existing local server, including one published by first-run restore.
    pub fn for_server(
        install: &Path,
        store: &crate::store::Store,
        servers: &crate::store::Servers,
        current: Option<&str>,
    ) -> Option<Self> {
        current
            .into_iter()
            .chain(servers.last.as_deref())
            .find_map(|id| match store.find(servers, id) {
                Some(crate::store::Target::Local { folder, .. })
                    if folder.join("network.json").is_file() =>
                {
                    Self::new(install, &folder)
                }
                _ => None,
            })
            .or_else(|| Self::from_store(install, store, servers))
    }

    /// Anchor a shared-program update in an existing local server, including a first-run restore.
    pub fn from_store(
        install: &Path,
        store: &crate::store::Store,
        servers: &crate::store::Servers,
    ) -> Option<Self> {
        store
            .targets(servers)
            .into_iter()
            .find_map(|target| match target {
                crate::store::Target::Local { folder, .. } => Self::new(install, &folder),
                crate::store::Target::Remote(_) => None,
            })
    }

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

    fn config(&self) -> Option<Config> {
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

    fn plan(&self, config: &Config) -> Result<PathBuf, String> {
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
        let saved: Value = private_read(&self.programs.join(CHECK_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null);
        json!({
            "version": self.current(),
            "checkedAt": saved["checkedAt"],
            "latest": saved["latest"],
            "failed": saved["failed"],
        })
    }

    fn save_check(&self, latest: Option<&str>, failed: bool) {
        let _ = private_write(
            &self.programs.join(CHECK_FILE),
            json!({"checkedAt": now(), "latest": latest, "failed": failed})
                .to_string()
                .as_bytes(),
        );
    }

    /// Asks the feed what it offers. Never stops or changes anything.
    pub fn check(&self) -> Value {
        let current = self.current();
        let failed = |code: &str| {
            self.save_check(None, true);
            json!({"screen":"update-status","status":"error","current":current,
                   "code":code,"message":message(code)})
        };
        diag::step("app-update", "check-started");
        let Some(config) = self.config() else {
            diag::fail(
                "app-update",
                "check-failed",
                "this install has no update settings",
            );
            return failed("app_update_check_failed");
        };
        let Ok(plan) = self.plan(&config) else {
            diag::fail(
                "app-update",
                "check-failed",
                "the update plan could not be written",
            );
            return failed("app_update_check_failed");
        };
        let Ok(mut child) = moss_launcher::runtime::quiet_command(self.updater())
            .args(["check"])
            .arg(&plan)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        else {
            diag::fail(
                "app-update",
                "check-failed",
                "the updater program could not be started",
            );
            return failed("app_update_check_failed");
        };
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
                    diag::fail(
                        "app-update",
                        "check-failed",
                        "the updater timed out or could not be watched",
                    );
                    return failed("app_update_check_failed");
                }
            }
        };
        let output = child.wait_with_output().ok();
        let stdout = output
            .as_ref()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let stderr = output
            .as_ref()
            .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
            .unwrap_or_default();
        if !status.success() {
            let code = code_from(&stderr);
            diag::fail_with(
                "app-update",
                "check-failed",
                "the updater exited with an error",
                &[("code", code)],
            );
            return failed(code);
        }
        let version = serde_json::from_str::<Value>(stdout.trim())
            .ok()
            .and_then(|v| v["version"].as_str().map(str::to_owned));
        let Some(version) = version else {
            diag::fail(
                "app-update",
                "check-failed",
                "the updater reply named no version",
            );
            return failed("app_update_check_failed");
        };
        self.save_check(Some(&version), false);
        diag::note("app-update", "check-finished", &[("version", &version)]);
        let state = if version == current {
            "current"
        } else {
            "available"
        };
        json!({"screen":"update-status","status":state,"current":current,"version":version,
               "checkedAt": now()})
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

    /// Runs the updater and calls `progress` with the number of finished lines whenever
    /// it changes. Returns the final screen state.
    pub fn apply(&self, mut progress: impl FnMut(usize)) -> Value {
        let failed =
            |code: &str| json!({"screen":"update-failed","code":code,"message":message(code)});
        diag::step("app-update", "apply-started");
        let Some(config) = self.config() else {
            diag::fail(
                "app-update",
                "apply-failed",
                "this install has no update settings",
            );
            return failed("app_update_check_failed");
        };
        let Ok(plan) = self.plan(&config) else {
            diag::fail(
                "app-update",
                "apply-failed",
                "the update plan could not be written",
            );
            return failed("app_update_check_failed");
        };
        let before = self.journals();
        let Ok(mut child) = moss_launcher::runtime::quiet_command(self.updater())
            .arg("apply")
            .arg(&plan)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        else {
            diag::fail(
                "app-update",
                "apply-failed",
                "the updater program could not be started",
            );
            return failed("app_update_check_failed");
        };
        let mut shown = 0usize;
        progress(0);
        let status = loop {
            if let Some(path) = self.journals().into_iter().find(|p| !before.contains(p)) {
                let done = finished(&Self::records(&path));
                if done != shown {
                    shown = done;
                    diag::note(
                        "app-update",
                        "apply-step",
                        &[("finished", &done.to_string())],
                    );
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
                diag::step("app-update", "apply-finished");
                progress(STEPS.len());
                json!({"screen":"update-done","version":self.current()})
            }
            _ => {
                let code = code_from(&stderr);
                diag::fail_with(
                    "app-update",
                    "apply-failed",
                    "the updater exited with an error",
                    &[("code", code)],
                );
                failed(code)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_server_update_plan_targets_the_restored_instance() {
        let root =
            std::env::temp_dir().join(format!("moss-update-target-{}", uuid::Uuid::new_v4()));
        let install = root.join("programs/versions/7.0.0");
        crate::store::private_dir(&root).unwrap();
        std::fs::create_dir_all(&install).unwrap();
        let store = crate::store::Store::new(root.join("data"));
        let servers = crate::store::Servers {
            last: Some("local:restored-fixture".into()),
            remotes: Vec::new(),
        };
        for name in ["restored-fixture", "other"] {
            let folder = store.instance_folder(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("network.json"), "{}").unwrap();
        }
        let config = Config {
            feed: "https://updates.example.invalid".into(),
            key_id: Some("fixture".into()),
            public_key: Some("public-key.txt".into()),
            feed_ca: None,
        };
        for (current, expected) in [
            (None, "restored-fixture"),
            (Some("local:restored-fixture"), "restored-fixture"),
            (Some("local:other"), "other"),
            (Some("remote-fixture"), "restored-fixture"),
            (Some("local:../outside"), "restored-fixture"),
        ] {
            let updater = Updates::for_server(&install, &store, &servers, current).unwrap();
            let plan = updater.plan(&config).unwrap();
            let value: Value = serde_json::from_slice(&private_read(&plan).unwrap()).unwrap();
            assert_eq!(value["instance"], json!(store.instance_folder(expected)));
        }
        let missing_last = crate::store::Servers {
            last: Some("local:missing".into()),
            remotes: Vec::new(),
        };
        let discovered = Updates::for_server(&install, &store, &missing_last, None).unwrap();
        assert_eq!(discovered.instance, store.instance_folder("other"));
        std::fs::remove_dir_all(store.servers_dir()).unwrap();
        assert!(Updates::for_server(&install, &store, &servers, None).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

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
        assert_eq!(code_from("app_update_busy"), "app_update_check_failed");
        assert_eq!(
            code_from("app_update_feed_skip:503: Keep"),
            "app_update_check_failed"
        );
    }

    #[test]
    fn a_found_release_follows_the_automatic_setting() {
        let found = json!({"status":"available","version":"7.2.0"});
        assert_eq!(next(&found, false, false), Next::Offer("7.2.0".into()));
        assert_eq!(next(&found, false, true), Next::Install("7.2.0".into()));
        let current = json!({"status":"current","version":"7.1.0"});
        assert_eq!(next(&current, false, true), Next::Nothing);
        assert_eq!(next(&current, true, true), Next::Show);
        assert_eq!(next(&json!({"status":"error"}), false, true), Next::Nothing);
    }

    #[test]
    fn an_unconfigured_install_cannot_claim_it_is_current() {
        let root = std::env::temp_dir().join(format!("moss-update-check-{}", uuid::Uuid::new_v4()));
        let install = root.join("versions/7.0.0");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(root.join("current"), "7.0.0\n").unwrap();
        let updates = Updates::new(&install, &root.join("instance")).unwrap();
        for config in [None, Some("{}"), Some("not json")] {
            if let Some(config) = config {
                std::fs::write(root.join("update.json"), config).unwrap();
            }
            let checked = updates.check();
            assert_eq!(checked["status"], "error");
            assert_eq!(checked["code"], "app_update_check_failed");
            assert_eq!(checked["message"], "Could not check for updates.");
            assert_eq!(updates.version_row()["failed"], true);
            assert_eq!(updates.current(), "7.0.0");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_build_folder_is_never_updatable() {
        assert!(Updates::new(Path::new("/x/target/debug"), Path::new("/y")).is_none());
        assert!(Updates::new(Path::new("/x/programs/versions/7.0.0"), Path::new("/y")).is_some());
    }

    #[test]
    fn a_restored_local_server_is_the_update_plan_target() {
        let root =
            std::env::temp_dir().join(format!("moss-restored-update-{}", uuid::Uuid::new_v4()));
        let install = root.join("programs/versions/7.0.0");
        std::fs::create_dir_all(&install).unwrap();
        let store = crate::store::Store::new(root.join("data"));
        let restored = store.instance_folder("restored-proof");
        std::fs::create_dir_all(&restored).unwrap();
        std::fs::write(restored.join("network.json"), "{}").unwrap();
        let servers = crate::store::Servers::default();
        let updates = Updates::from_store(&install, &store, &servers).unwrap();
        let plan = updates
            .plan(&Config {
                feed: "https://example.invalid/test".into(),
                key_id: Some("fixture".into()),
                public_key: Some("fixture-public-key".into()),
                feed_ca: None,
            })
            .unwrap();
        let plan: Value = serde_json::from_slice(&std::fs::read(plan).unwrap()).unwrap();
        assert_eq!(plan["instance"], json!(restored));
        std::fs::remove_file(restored.join("network.json")).unwrap();
        let remote_only = crate::store::Servers {
            last: Some("remote-proof".into()),
            remotes: vec![crate::store::Remote {
                id: "remote-proof".into(),
                name: "Other computer".into(),
                origin: "https://example.invalid".into(),
                pin: String::new(),
            }],
        };
        assert!(Updates::from_store(&install, &store, &remote_only).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn release_update_config_defaults_to_pinned_trust_and_refuses_partial_overrides() {
        let root = std::env::temp_dir().join(format!(
            "moss-update-release-config-{}",
            uuid::Uuid::new_v4()
        ));
        let install = root.join("versions/7.0.0");
        std::fs::create_dir_all(&install).unwrap();
        let updates = Updates::new(&install, &root.join("instance")).unwrap();

        std::fs::write(
            root.join("update.json"),
            r#"{"feed":"https://updates.example.invalid"}"#,
        )
        .unwrap();
        let cfg = updates.config().expect("feed-only release config is valid");
        assert!(cfg.key_id.is_none() && cfg.public_key.is_none());
        let plan = updates.plan(&cfg).unwrap();
        let plan: Value = serde_json::from_slice(&private_read(&plan).unwrap()).unwrap();
        assert_eq!(plan["feed"], "https://updates.example.invalid");
        assert!(plan["keyId"].is_null());
        assert!(plan["publicKey"].is_null());

        for partial in [
            r#"{"feed":"https://updates.example.invalid","keyId":"moss-app-2026"}"#,
            r#"{"feed":"https://updates.example.invalid","publicKey":"public-key.txt"}"#,
            r#"{"feed":"https://updates.example.invalid","keyId":"","publicKey":"public-key.txt"}"#,
        ] {
            std::fs::write(root.join("update.json"), partial).unwrap();
            assert!(updates.config().is_none(), "must reject {partial}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
