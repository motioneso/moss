//! M5 new-computer restore. Part 10 calls `Flow::new` via the `restore` shell action.
use moss_backup::restore::Failure;
use moss_network::config::{private_write, Config};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Flow {
    pub destination: PathBuf,
    install: PathBuf,
    selected: Option<PathBuf>,
    facts: Value,
}
impl Flow {
    pub fn new(data: &Path, install: &Path) -> Self {
        let data = std::path::absolute(data).unwrap_or_else(|_| data.into());
        Self {
            destination: data
                .join("servers")
                .join(format!("restored-{}", uuid::Uuid::new_v4().simple())),
            install: std::path::absolute(install).unwrap_or_else(|_| install.into()),
            selected: None,
            facts: Value::Null,
        }
    }
    pub fn state(&self) -> Value {
        json!({"screen": "restore", "facts": self.facts, "destination": self.destination})
    }
    pub fn select(&mut self, path: PathBuf) -> Value {
        self.selected = None;
        self.facts = Value::Null;
        match moss_backup::restore::inspect(&path) {
            Ok(facts) => {
                self.facts = facts;
                self.selected = Some(path);
                self.state()
            }
            Err(error) => self.problem(error),
        }
    }
    pub fn problem(&self, error: Failure) -> Value {
        let mut state = self.state();
        state["code"] = json!(error.code());
        state["error"] = json!(error.reason());
        state
    }
    /// The archive is already published. A refused installer must retain it for retry,
    /// rather than re-run restore into a now-nonempty destination or start it unprepared.
    pub fn finish_setup(&self) -> Value {
        self.finish_setup_with(crate::package_service::install)
    }
    fn finish_setup_with(&self, install: impl FnOnce(&Path, u16) -> Result<(), String>) -> Value {
        let mut state = json!({"screen": "restore-done", "destination": self.destination,
            "id": format!("local:{}", self.destination.file_name().unwrap().to_string_lossy())});
        if Config::read(&self.destination.join("network.json"))
            .and_then(|config| install(&self.destination, config.listen.port()))
            .is_err()
        {
            state["screen"] = json!("restore-setup");
            state["code"] = json!("app_restore_setup");
            state["error"] = json!("Your backup is restored, but this computer's setup did not finish. Choose Finish setup and approve the computer's request to try again.");
        }
        state
    }
    pub fn run(&self, words: &[String], event: impl Fn(&str)) -> Value {
        let Some(path) = self.selected.as_ref() else {
            return self.problem(Failure::Damaged);
        };
        let parent = self.destination.parent().unwrap();
        if crate::store::private_dir(parent.parent().unwrap())
            .and_then(|_| crate::store::private_dir(parent))
            .is_err()
        {
            return self.problem(Failure::Destination);
        }
        let bundle = match bundled_db::cluster::Bundle::new(&self.install.join("postgres")) {
            Ok(bundle) => bundle,
            Err(_) => return self.problem(Failure::Restore),
        };
        let mut registration = None;
        match moss_backup::restore::restore(
            path,
            words,
            &self.destination,
            &bundle,
            keystore::platform::restore_store(&self.install).as_mut(),
            |stage, _| {
                self.prepare(stage)?;
                registration = portability::installed_instances::prepare_restore(
                    &self.install,
                    stage,
                    &self.destination,
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            },
            event,
        ) {
            Ok(report) => {
                let mut state = self.finish_setup();
                state["files"] = json!(report.files);
                state["rows"] = json!(report.rows);
                state
            }
            Err(error) => self.problem(error),
        }
    }
    fn prepare(&self, stage: &Path) -> Result<(), String> {
        let old = Config::read(&stage.join("network.json"))?;
        // Rebase instance-owned module paths. External linked folders keep their identity.
        let module_path = stage.join("modules.json");
        if module_path.is_file() {
            let mut settings: Value =
                serde_json::from_slice(&std::fs::read(&module_path).map_err(|e| e.to_string())?)
                    .map_err(|_| "invalid module settings")?;
            rebase_module_paths(&mut settings, &old.credentials, &self.destination)?;
            private_write(&module_path, settings.to_string().as_bytes())?;
        }
        // Credentials contain URLs and secrets, not paths. The backup engine has already
        // rebound the database URLs; never interpret arbitrary credential strings as paths.
        // A restored computer starts private. It never inherits an old machine's listener,
        // TLS identity, firewall approval, background service, or sharing opt-in.
        let (port, _reservation) =
            crate::ports::reserve(self.destination.parent().unwrap()).ok_or("no local port")?;
        let origins = vec![
            format!("https://localhost:{port}"),
            format!("https://127.0.0.1:{port}"),
        ];
        let tls = stage.join("tls");
        if tls.exists() {
            std::fs::remove_dir_all(&tls).map_err(|_| "cannot replace old identity")?;
        }
        let command = moss_launcher::runtime::command(&self.install, "openssl");
        moss_network::tls::local_certificate_with_command(&tls, &origins, command)?;
        Config {
            listen: ([0, 0, 0, 0], port).into(),
            origins,
            sharing: false,
            certificate: self.destination.join("tls/certificate.pem"),
            private_key: self.destination.join("tls/key.pem"),
            credentials: self.destination.join(keystore::custody::BUNDLE_FILE),
        }
        .write(&stage.join("network.json"))
    }
}
/// Only these module settings are filesystem paths. Parse the source's separators rather
/// than using the destination OS's Path parser on a path from another computer.
fn rebase_module_paths(value: &mut Value, credentials: &Path, new: &Path) -> Result<(), String> {
    let source = credentials
        .to_str()
        .ok_or("invalid source path")?
        .replace('\\', "/");
    let (root, _) = source.rsplit_once('/').ok_or("missing source root")?;
    if root.is_empty() || !(root.starts_with('/') || source.as_bytes().get(1..3) == Some(b":/")) {
        return Err("missing absolute source root".into());
    }
    let prefix = format!("{root}/");
    for field in ["data", "notes_base"] {
        let Some(text) = value[field].as_str() else {
            continue;
        };
        let normalized = text.replace('\\', "/");
        let suffix = if normalized == root {
            ""
        } else if let Some(suffix) = normalized.strip_prefix(&prefix) {
            suffix
        } else {
            continue; // External linked folders retain their original identity.
        };
        if suffix
            .split('/')
            .any(|part| part == ".." || part.contains(':'))
        {
            return Err("invalid instance-owned module path".into());
        }
        value[field] = json!(new.join(suffix));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_restore_prepares_its_own_port_and_can_retry_refused_setup() {
        let root = std::env::temp_dir().join(format!("restore-setup-{}", uuid::Uuid::new_v4()));
        let flow = Flow::new(&root, &root.join("programs"));
        std::fs::create_dir_all(&flow.destination).unwrap();
        Config {
            listen: ([0, 0, 0, 0], 7421).into(),
            origins: vec!["https://localhost:7421".into()],
            sharing: false,
            certificate: flow.destination.join("certificate.pem"),
            private_key: flow.destination.join("key.pem"),
            credentials: flow.destination.join("key-bundle.json"),
        }
        .write(&flow.destination.join("network.json"))
        .unwrap();
        let planted = flow.destination.join("retained-data");
        std::fs::write(&planted, "planted restore data").unwrap();
        let mut called = false;
        let denied = flow.finish_setup_with(|folder, port| {
            called = true;
            assert_eq!(folder, flow.destination);
            assert_eq!(port, 7421);
            assert!(folder.join("network.json").is_file());
            Err("authorization refused".into())
        });
        assert!(
            called,
            "restore must prepare the published instance before first start"
        );
        assert_eq!(denied["screen"], "restore-setup");
        assert_eq!(denied["code"], "app_restore_setup");
        assert_eq!(
            std::fs::read_to_string(&planted).unwrap(),
            "planted restore data"
        );
        let ready = flow.finish_setup_with(|folder, port| {
            assert_eq!(folder, flow.destination);
            assert_eq!(port, 7421);
            Ok(())
        });
        assert_eq!(ready["screen"], "restore-done");
        assert!(ready.get("error").is_none());
        assert!(
            !Config::read(&flow.destination.join("network.json"))
                .unwrap()
                .sharing
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn windows_and_unix_paths_only_rebase_known_module_path_fields() {
        for (credential_path, data, notes) in [
            (
                r"C:\Users\fixture\Moss\servers\old\key-bundle.json",
                r"C:\Users\fixture\Moss\servers\old\modules",
                r"C:\Users\fixture\Moss\servers\old\notes",
            ),
            (
                "/fixture/Moss/servers/old/key-bundle.json",
                "/fixture/Moss/servers/old/modules",
                "/fixture/Moss/servers/old/notes",
            ),
        ] {
            let destination = Path::new("new-machine").join("restored");
            let marker = uuid::Uuid::new_v4().to_string();
            let mut settings = json!({"data": data, "notes_base": notes,
                "connector_key": marker, "other": {"path": data}});
            rebase_module_paths(&mut settings, Path::new(credential_path), &destination).unwrap();
            assert_eq!(settings["data"], json!(destination.join("modules")));
            assert_eq!(settings["notes_base"], json!(destination.join("notes")));
            assert_eq!(settings["connector_key"], marker);
            assert_eq!(settings["other"]["path"], data);
        }
    }

    #[test]
    fn missing_source_root_refuses_without_changing_settings() {
        for path in [
            "key-bundle.json",
            "relative/key-bundle.json",
            "/key-bundle.json",
        ] {
            let mut settings = json!({"data":"modules", "notes_base":"notes"});
            let before = settings.clone();
            assert!(
                rebase_module_paths(&mut settings, Path::new(path), Path::new("target")).is_err()
            );
            assert_eq!(settings, before);
        }
    }

    #[test]
    fn external_paths_and_sibling_prefixes_are_retained() {
        let mut settings = json!({"data":"/old-neighbor/modules", "notes_base":"/external/notes"});
        let before = settings.clone();
        rebase_module_paths(
            &mut settings,
            Path::new("/old/key-bundle.json"),
            Path::new("target"),
        )
        .unwrap();
        assert_eq!(settings, before);
    }
}
