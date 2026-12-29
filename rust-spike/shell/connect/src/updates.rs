//! M6 update states for the desktop app. The shared update helpers live in the launcher so
//! the server can run the same check and install. This file adds the app's choice of server
//! and its local log.
pub use moss_launcher::app_update::{code_from, finished, message, Config, CHECK_FILE, STEPS};
use moss_launcher::app_update::{now, Failure};
use safety_core::diag;
use serde_json::{json, Value};
use std::path::Path;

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

#[derive(Clone)]
pub struct Updates(moss_launcher::app_update::Updates);

impl std::ops::Deref for Updates {
    type Target = moss_launcher::app_update::Updates;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

fn log_failure(stage: &'static str, failure: &Failure) {
    if failure.reason == "the updater exited with an error" {
        diag::fail_with(
            "app-update",
            stage,
            failure.reason,
            &[("code", failure.code)],
        );
    } else {
        diag::fail("app-update", stage, failure.reason);
    }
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

    pub fn new(install: &Path, instance: &Path) -> Option<Self> {
        moss_launcher::app_update::Updates::new(install, instance).map(Self)
    }

    /// Asks the feed what it offers. Never stops or changes anything.
    pub fn check(&self) -> Value {
        let current = self.current();
        diag::step("app-update", "check-started");
        match self.run_check() {
            Ok(version) => {
                diag::note("app-update", "check-finished", &[("version", &version)]);
                let state = if version == current {
                    "current"
                } else {
                    "available"
                };
                json!({"screen":"update-status","status":state,"current":current,
                       "version":version,"checkedAt": now()})
            }
            Err(failure) => {
                log_failure("check-failed", &failure);
                json!({"screen":"update-status","status":"error","current":current,
                       "code":failure.code,"message":message(failure.code)})
            }
        }
    }

    /// Runs the updater and calls `progress` with the number of finished lines whenever
    /// it changes. Returns the final screen state.
    pub fn apply(&self, mut progress: impl FnMut(usize)) -> Value {
        diag::step("app-update", "apply-started");
        let result = self.run_apply(|done| {
            if done > 0 && done < STEPS.len() {
                diag::note(
                    "app-update",
                    "apply-step",
                    &[("finished", &done.to_string())],
                );
            }
            progress(done)
        });
        match result {
            Ok(version) => {
                diag::step("app-update", "apply-finished");
                json!({"screen":"update-done","version":version})
            }
            Err(failure) => {
                log_failure("apply-failed", &failure);
                json!({"screen":"update-failed","code":failure.code,
                       "message":message(failure.code)})
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moss_network::config::private_read;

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
            assert_eq!(checked["code"], "app_update_not_set_up");
            assert_eq!(checked["message"], "Updates aren't set up on this server.");
            assert_eq!(updates.version_row()["failed"], true);
            assert_eq!(updates.current(), "7.0.0");
        }
        std::fs::remove_dir_all(root).unwrap();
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
