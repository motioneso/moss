//! `system.upgrade-check` and `system.upgrade-notify`: a server with no desktop app open still
//! learns when a newer release exists and tells the instance owner once per version.
//!
//! The check asks the same signed release feed the desktop launch check asks, by running the same
//! `moss-update check` program with the same plan file, so both agree on what "latest" means.
//! Payloads carry the owner id and the kind only. The version is read from the stored record.

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::chat_jobs::{db, notify, NewNotice};
use crate::HostJobs;

pub const UPGRADE_CHECK: &str = "system.upgrade-check";
pub const UPGRADE_NOTIFY: &str = "system.upgrade-notify";
pub const UPGRADE_CHECK_CRON: &str = "0 0 * * *";

/// The notification module the old job used, and the strings its notice shows.
const SETTINGS_MODULE: &str = "settings";
const NOTICE_BODY: &str = "A newer version of Moss is available. View the release notes and upgrade from Settings -> Diagnostics.";

/// The release the feed offers: its version and the release text shown with the notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Latest {
    pub version: String,
    pub notes: String,
}

/// Where the check learns the running version and the latest release.
#[async_trait]
pub trait ReleasePort: Send + Sync {
    /// The running version. None means this is not an installed release, so there is nothing to check.
    fn running(&self) -> Option<String>;
    /// The latest release the feed offers. None means no check was possible and nothing is wrong
    /// (no feed configured, or another check holds the lock). A feed that fails is an error.
    async fn latest(&self) -> Result<Option<Latest>, Error>;
}

/// The signed release feed, read the way the desktop app reads it.
pub struct FeedRelease {
    programs: PathBuf,
    updater: PathBuf,
}

const CHECK_LIMIT: Duration = Duration::from_secs(90);

impl FeedRelease {
    /// An installed Moss runs from `programs/versions/<version>`. A build folder has no program
    /// folder and so no feed.
    pub fn installed() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let version_dir = exe.parent()?;
        let versions = version_dir.parent()?;
        (versions.file_name()? == "versions").then(|| Self {
            programs: versions.parent().unwrap().to_path_buf(),
            updater: version_dir.join(format!("moss-update{}", std::env::consts::EXE_SUFFIX)),
        })
    }

    pub fn at(programs: &Path, updater: &Path) -> Self {
        Self {
            programs: programs.to_path_buf(),
            updater: updater.to_path_buf(),
        }
    }

    /// The feed settings the desktop app also reads. File names stay inside the program folder.
    /// Omitting both `keyId` and `publicKey` tells `moss-update` to use Moss's pinned release key.
    fn plan(&self) -> Option<Value> {
        let config: Value =
            serde_json::from_slice(&std::fs::read(self.programs.join("update.json")).ok()?).ok()?;
        let plain = |name: &str| {
            !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
        };
        let key_id_raw = config.get("keyId").filter(|v| !v.is_null());
        let public_key_raw = config.get("publicKey").filter(|v| !v.is_null());
        let (key_id, public_key) = match (key_id_raw, public_key_raw) {
            (None, None) => (None, None),
            (Some(id), Some(key)) => {
                let id = id.as_str().filter(|s| !s.is_empty())?;
                let key = key.as_str().filter(|n| plain(n))?;
                (Some(id), Some(self.programs.join(key)))
            }
            _ => return None,
        };
        let ca = match config.get("feedCa").filter(|v| !v.is_null()) {
            None => None,
            Some(v) => Some(self.programs.join(v.as_str().filter(|n| plain(n))?)),
        };
        Some(json!({
            "programs": self.programs,
            "instance": self.programs,
            "feed": config["feed"].as_str()?,
            "keyId": key_id,
            "publicKey": public_key,
            "feedCa": ca,
        }))
    }

    fn run_check(&self) -> Result<Option<Latest>, Error> {
        let Some(plan) = self.plan() else {
            return Ok(None);
        };
        let path = self.programs.join("update-plan-server.json");
        std::fs::write(&path, plan.to_string()).map_err(|_| Error::Unavailable)?;
        let mut child = Command::new(&self.updater)
            .arg("check")
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| Error::Unavailable)?;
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
                    return Err(Error::Unavailable);
                }
            }
        };
        let output = child.wait_with_output().map_err(|_| Error::Unavailable)?;
        if !status.success() {
            // Another update step holds the lock. The next run tries again.
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("app_update_busy") {
                return Ok(None);
            }
            // A rate limit or server error from the feed skips this run, as the old check did.
            if let Some(status) = stderr.split("app_update_feed_skip:").nth(1) {
                let status: String = status.chars().take_while(char::is_ascii_digit).collect();
                eprintln!(
                    "{}",
                    json!({"level": "warn", "event": "upgrade_check_soft_skip", "status": status.parse::<u16>().unwrap_or(0)})
                );
                return Ok(None);
            }
            return Err(Error::Unavailable);
        }
        let offered =
            serde_json::from_slice::<Value>(&output.stdout).map_err(|_| Error::Unavailable)?;
        let version = offered["version"]
            .as_str()
            .ok_or(Error::Unavailable)?
            .to_owned();
        let notes = offered["notes"].as_str().unwrap_or_default().to_owned();
        Ok(Some(Latest { version, notes }))
    }
}

#[async_trait]
impl ReleasePort for FeedRelease {
    fn running(&self) -> Option<String> {
        let version = std::fs::read_to_string(self.programs.join("current")).ok()?;
        Some(version.trim().to_owned()).filter(|v| !v.is_empty())
    }

    async fn latest(&self) -> Result<Option<Latest>, Error> {
        let (programs, updater) = (self.programs.clone(), self.updater.clone());
        tokio::task::spawn_blocking(move || FeedRelease { programs, updater }.run_check())
            .await
            .map_err(|_| Error::Unavailable)?
    }
}

/// A release version: `v` optional, minor and patch optional, an optional dash-separated
/// prerelease. Same grammar and order as the TypeScript `compareMossVersions`.
struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

fn parse(text: &str) -> Option<Version> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let (numbers, pre) = match text.split_once('-') {
        Some((n, p)) => (n, Some(p)),
        None => (text, None),
    };
    let mut core = [0u64; 3];
    let mut count = 0;
    for part in numbers.split('.') {
        if count == 3 || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        core[count] = part.parse().ok()?;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    let pre = match pre {
        Some(p)
            if !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') =>
        {
            p.split('.').map(str::to_owned).collect()
        }
        Some(_) => return None,
        None => Vec::new(),
    };
    Some(Version { core, pre })
}

/// Orders two release versions. A version that does not parse compares equal to everything, so
/// it never counts as newer.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (Some(a), Some(b)) = (parse(a), parse(b)) else {
        return Ordering::Equal;
    };
    if a.core != b.core {
        return a.core.cmp(&b.core);
    }
    match (a.pre.is_empty(), b.pre.is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        _ => {}
    }
    for i in 0..a.pre.len().max(b.pre.len()) {
        let (Some(x), Some(y)) = (a.pre.get(i), b.pre.get(i)) else {
            return if a.pre.get(i).is_none() {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        };
        let numbers = (
            x.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| x.parse::<u64>().ok())
                .flatten(),
            y.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| y.parse::<u64>().ok())
                .flatten(),
        );
        let order = match numbers {
            (Some(p), Some(q)) => p.cmp(&q),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => x.cmp(y),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// Saves the instance owner's daily check. The id is fixed, so repeating it keeps the next run.
pub async fn ensure_upgrade_schedule(queue: &Queue, owner: Uuid) -> Result<(), Error> {
    queue
        .ensure_schedule(
            Actor::from_authenticated_session(owner, Uuid::new_v4()),
            Uuid::new_v5(&owner, UPGRADE_CHECK.as_bytes()),
            UPGRADE_CHECK,
            crate::payload(owner, UPGRADE_CHECK),
            UPGRADE_CHECK_CRON,
            "UTC",
            Utc::now(),
        )
        .await
}

impl HostJobs {
    /// Looks up the latest release. A newer one than the running version is stored as the upgrade
    /// record, and the instance owner is told once.
    pub(crate) async fn upgrade_check(&self, actor: Uuid) -> Result<(), Error> {
        let Some(release) = self.release.as_ref() else {
            return Ok(());
        };
        let Some(running) = release.running() else {
            return Ok(());
        };
        let Some(Latest {
            version: latest,
            notes,
        }) = release.latest().await?
        else {
            return Ok(());
        };
        if compare_versions(&latest, &running) != Ordering::Greater {
            return Ok(());
        }
        let cx = self.open_cx(actor).await?;
        cx.db()
            .query_one(
                "SELECT app.record_latest_release($1, $2)",
                &[&latest, &notes],
            )
            .await
            .map_err(db)?;
        // Ordered and limited to two so the same owner is told on every run. Ambiguity does not
        // refuse, because staying silent about an upgrade is the worse outcome.
        let owners = cx
            .db()
            .query("SELECT id FROM app.upgrade_notify_owner_ids()", &[])
            .await
            .map_err(db)?;
        cx.commit().await.map_err(db)?;
        let Some(owner) = owners.first().map(|r| r.get::<_, Uuid>(0)) else {
            eprintln!(
                "{}",
                json!({"level": "warn", "event": "upgrade_notify_no_owner"})
            );
            return Ok(());
        };
        if owners.len() > 1 {
            eprintln!(
                "{}",
                json!({"level": "warn", "event": "upgrade_notify_multiple_owners", "notifiedUserId": owner})
            );
        }
        let queue = self.queue.as_ref().ok_or(Error::Unavailable)?;
        enqueue_notify(queue, owner, &latest).await
    }

    /// Tells the owner a newer version exists, unless they already have a notice for that version.
    pub(crate) async fn upgrade_notify(&self, actor: Uuid) -> Result<(), Error> {
        let cx = self.open_cx(actor).await?;
        let row = cx
            .db()
            .query_opt(
                "SELECT value FROM app.instance_settings WHERE key = 'latest_release'",
                &[],
            )
            .await
            .map_err(db)?;
        let Some(version) =
            row.and_then(|r| r.get::<_, Value>(0)["version"].as_str().map(str::to_owned))
        else {
            return cx.commit().await.map_err(db);
        };
        let existing = cx
            .db()
            .query_opt(
                "SELECT 1 FROM app.notifications WHERE recipient_user_id=$1 AND metadata->>'kind'='upgrade_available' AND metadata->>'version'=$2",
                &[&actor, &version],
            )
            .await
            .map_err(db)?;
        if existing.is_some() {
            return cx.commit().await.map_err(db);
        }
        let title = format!("Moss {version} is available");
        let metadata = json!({"kind": "upgrade_available", "version": version});
        notify(
            self,
            cx,
            actor,
            NewNotice {
                module: SETTINGS_MODULE,
                title: &title,
                body: NOTICE_BODY,
                event_key: format!("upgrade:{version}"),
                href: None,
                metadata,
                quiet_ok: false,
            },
        )
        .await
        .map(|_| ())
    }
}

/// Queues the owner's notice. One job per owner and version, so a repeat check queues nothing.
async fn enqueue_notify(queue: &Arc<Queue>, owner: Uuid, version: &str) -> Result<(), Error> {
    let key = Uuid::new_v5(&owner, format!("{UPGRADE_NOTIFY}:{version}").as_bytes());
    queue
        .enqueue(
            Actor::from_authenticated_session(owner, Uuid::new_v4()),
            UPGRADE_NOTIFY,
            crate::payload(owner, UPGRADE_NOTIFY),
            key,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ordering::{Equal, Greater, Less};

    #[test]
    fn versions_order_like_the_old_check() {
        assert_eq!(compare_versions("v1.1.0", "1.0.0"), Greater);
        assert_eq!(compare_versions("7.10.0", "7.9.9"), Greater);
        assert_eq!(compare_versions("7.0.0", "7.0.1"), Less);
        assert_eq!(compare_versions("v2", "2.0.0"), Equal);
        assert_eq!(compare_versions("1.0.0", "1.0.0-rc.1"), Greater);
        assert_eq!(compare_versions("1.0.0-rc.2", "1.0.0-rc.10"), Less);
        assert_eq!(compare_versions("1.0.0-rc", "1.0.0-rc.1"), Less);
        assert_eq!(compare_versions("1.0.0-1", "1.0.0-alpha"), Less);
        assert_eq!(compare_versions("1.0.0-beta", "1.0.0-alpha"), Greater);
    }

    /// Runs `run_check` against a stand-in updater that prints `stdout`, writes `stderr` and exits `code`.
    #[cfg(unix)]
    fn check_with(stdout: &str, stderr: &str, code: i32) -> Result<Option<Latest>, Error> {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("upgrade-check-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("update.json"),
            json!({"feed": "https://127.0.0.1:1", "keyId": "k", "publicKey": "key.txt"})
                .to_string(),
        )
        .unwrap();
        let updater = dir.join("updater.sh");
        std::fs::write(
            &updater,
            format!("#!/bin/sh\nprintf '%s' '{stdout}'\nprintf '%s' '{stderr}' >&2\nexit {code}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&updater, std::fs::Permissions::from_mode(0o755)).unwrap();
        let result = FeedRelease::at(&dir, &updater).run_check();
        std::fs::remove_dir_all(&dir).unwrap();
        result
    }

    #[cfg(unix)]
    #[test]
    fn a_rate_limited_or_erroring_feed_skips_quietly() {
        for status in [403, 429, 500, 503] {
            let stderr =
                format!("app_update_feed_skip:{status}: Keep the update journal and both copies.");
            assert_eq!(check_with("", &stderr, 1), Ok(None), "status {status}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn any_other_feed_failure_still_fails_the_run() {
        for stderr in [
            "app_update_check_failed: Keep",
            "app_update_verify_failed: Keep",
            "boom",
        ] {
            assert_eq!(
                check_with("", stderr, 1),
                Err(Error::Unavailable),
                "{stderr}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_release_text_is_carried_with_the_version() {
        let offered = check_with(r#"{"version":"8.0.0","notes":"Faster sync"}"#, "", 0).unwrap();
        assert_eq!(
            offered,
            Some(Latest {
                version: "8.0.0".into(),
                notes: "Faster sync".into()
            })
        );
        let bare = check_with(r#"{"version":"8.0.0"}"#, "", 0).unwrap();
        assert_eq!(
            bare,
            Some(Latest {
                version: "8.0.0".into(),
                notes: String::new()
            })
        );
    }

    #[test]
    fn a_version_that_does_not_parse_is_never_newer() {
        assert_eq!(compare_versions("latest", "1.0.0"), Equal);
        assert_eq!(compare_versions("1.0.0", "dev"), Equal);
        assert_eq!(compare_versions("1.2.3.4", "1.0.0"), Equal);
        assert_eq!(compare_versions("1..3", "1.0.0"), Equal);
    }

    #[test]
    fn release_plan_omits_override_keys_and_refuses_partial_config() {
        let dir = std::env::temp_dir().join(format!("upgrade-release-plan-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let release = FeedRelease::at(&dir, &dir.join("moss-update"));

        std::fs::write(
            dir.join("update.json"),
            r#"{"feed":"https://updates.example.invalid"}"#,
        )
        .unwrap();
        let plan = release.plan().expect("feed-only release config is valid");
        assert_eq!(plan["feed"], "https://updates.example.invalid");
        assert!(plan["keyId"].is_null());
        assert!(plan["publicKey"].is_null());

        for partial in [
            r#"{"feed":"https://updates.example.invalid","keyId":"moss-app-2026"}"#,
            r#"{"feed":"https://updates.example.invalid","publicKey":"public-key.txt"}"#,
            r#"{"feed":"https://updates.example.invalid","keyId":"","publicKey":"public-key.txt"}"#,
        ] {
            std::fs::write(dir.join("update.json"), partial).unwrap();
            assert!(release.plan().is_none(), "must reject {partial}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
