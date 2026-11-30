//! M7 Move from Docker. Call preflight, stage, show the reconciliation, then activate.
//! Leaving this flow never removes the durable consumer fence in the destination.
use moss_backup::import::{self, Error, Placement, Plan};
use moss_network::config::Config;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Flow {
    pub destination: PathBuf,
    install: PathBuf,
    selected: Option<PathBuf>,
    inspection: Option<Value>,
}

fn code(error: &Error) -> &'static str {
    match error {
        Error::WrongKey => "app_import_wrong_key",
        Error::Damaged => "app_import_damaged",
        Error::Unsupported => "app_import_too_new",
        Error::Destination => "app_restore_destination",
        Error::KeyStore => "app_keystore_unavailable",
        _ => "app_restore_failed",
    }
}

fn free_bytes(path: &Path) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return u64::MAX / 4;
        };
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut stat) } == 0 && stat.f_frsize > 0 {
            return (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
        }
    }
    let _ = path;
    u64::MAX / 4
}

fn max_schema(repo: &Path) -> i64 {
    let mut max = 0i64;
    for folder in bundled_db::migrate::FOLDERS {
        if let Ok(files) = portability::migrations::load_migration_files(&repo.join(folder)) {
            for file in files {
                if let Ok(version) = file.version.parse::<i64>() {
                    max = max.max(version);
                }
            }
        }
    }
    max
}

impl Flow {
    pub fn new(data: &Path, install: &Path) -> Self {
        let data = std::path::absolute(data).unwrap_or_else(|_| data.into());
        Self {
            destination: data
                .join("servers")
                .join(format!("imported-{}", uuid::Uuid::new_v4().simple())),
            install: std::path::absolute(install).unwrap_or_else(|_| install.into()),
            selected: None,
            inspection: None,
        }
    }

    fn plan(&self) -> Plan {
        Plan {
            capacity_bytes: free_bytes(self.destination.parent().unwrap_or(&self.destination)),
            max_schema_version: max_schema(&self.install.join("schema")),
            // The installer lists the modules this Moss has qualified for import in the
            // install folder. No list means none have been qualified yet.
            available_modules: std::fs::read(self.install.join("qualified-modules.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
                .unwrap_or_default(),
            placements: vec![Placement {
                archive_root: "vault".into(),
                destination: "vault/private".into(),
            }],
            renames: Default::default(),
            path_columns: Vec::new(),
            shared_os_user: false,
        }
    }

    pub fn state(&self) -> Value {
        json!({"screen": "docker-import", "facts": self.inspection.clone().unwrap_or(Value::Null),
            "file": self.selected.as_ref().map(|p| p.file_name().unwrap().to_string_lossy())})
    }

    fn problem(&self, error: Error) -> Value {
        let mut state = self.state();
        state["code"] = json!(code(&error));
        state["error"] = json!(match error {
            Error::WrongKey => "These words do not open this export.",
            Error::Damaged => "This export is damaged.",
            Error::Unsupported => "This export needs a newer Moss.",
            _ => error.reason(),
        });
        state
    }

    fn problem_on_result(&self, error: Error) -> Value {
        let mut state = self.reconciliation();
        if state["screen"] != "docker-import-result" {
            // Even when the stored report cannot be read back, the owner stays on the
            // result screen where Activate can be tried again.
            state = json!({"screen": "docker-import-result", "reconciliation": {}});
        }
        state["showReport"] = json!(false);
        state["code"] = json!(code(&error));
        state["error"] = json!(error.reason());
        state
    }

    pub fn select(&mut self, path: PathBuf) -> Value {
        self.selected = Some(path);
        self.inspection = None;
        self.state()
    }

    /// Check export. Opens the archive fully before any staging write.
    pub fn check(&mut self, path: PathBuf, words: &[String]) -> Value {
        self.selected = Some(path.clone());
        self.inspection = None;
        // The destination parent must exist before the backend can refuse an
        // existing destination. The destination folder itself stays absent.
        let parent = self.destination.parent().unwrap();
        let _ = crate::store::private_dir(parent.parent().unwrap())
            .and_then(|_| crate::store::private_dir(parent));
        match import::preflight(&path, words, &self.destination, &self.plan()) {
            Ok(found) => {
                self.inspection = Some(found.report.clone());
                let mut state = self.state();
                state["facts"] = found.report;
                state
            }
            Err(error) => self.problem(error),
        }
    }

    /// Move. Restores into a new fenced destination and returns the reconciliation.
    pub fn run(&self, path: &Path, words: &[String], event: impl Fn(&str)) -> Value {
        let path = path.to_path_buf();
        event("import-checking");
        let plan = self.plan();
        let inspection = match import::preflight(&path, words, &self.destination, &plan) {
            Ok(found) => found,
            Err(error) => return self.problem(error),
        };
        let parent = self.destination.parent().unwrap();
        if crate::store::private_dir(parent.parent().unwrap())
            .and_then(|_| crate::store::private_dir(parent))
            .is_err()
        {
            return self.problem(Error::Destination);
        }
        let bundle = match bundled_db::cluster::Bundle::new(&self.install.join("postgres")) {
            Ok(bundle) => bundle,
            Err(_) => return self.problem(Error::Database("bundle")),
        };
        event("import-copying");
        let install = self.install.clone();
        let destination = self.destination.clone();
        match import::stage(
            &path,
            words,
            &self.destination,
            &plan,
            &inspection,
            &bundle,
            &self.install.join("schema"),
            keystore::platform::restore_store(&self.install).as_mut(),
            |stage, _| {
                prepare(stage, &install, &destination)?;
                portability::installed_instances::prepare_restore(&install, stage, &destination)
                    .map_err(|e| e.to_string())?;
                Ok(())
            },
        ) {
            Ok(outcome) => {
                event("import-checked");
                json!({"screen": "docker-import-result",
                    "reconciliation": outcome["reconciliation"], "approvalDigest": outcome["approvalDigest"]})
            }
            Err(error) => self.problem(error),
        }
    }

    /// Activate this Moss. The start callback runs at most once through the backend.
    pub fn activate(&self, digest: &str, start: impl FnOnce(&str) -> Result<(), String>) -> Value {
        match import::activate(
            &self.destination,
            digest,
            true,
            |fence| moss_backup::docker::check_fence(fence),
            start,
        ) {
            Ok(result) => {
                json!({"screen": "docker-import-done",
                    "id": format!("local:{}", self.destination.file_name().unwrap().to_string_lossy()),
                    "started": result["started"]})
            }
            Err(error) => self.problem_on_result(error),
        }
    }

    pub fn reconciliation(&self) -> Value {
        match import::reconciliation(&self.destination) {
            Ok(report) => json!({"screen": "docker-import-result", "showReport": true,
                "reconciliation": report["reconciliation"], "approvalDigest": report["approvalDigest"]}),
            Err(error) => self.problem(error),
        }
    }
}

fn prepare(stage: &Path, install: &Path, destination: &Path) -> Result<(), String> {
    // A moved computer starts private. It never inherits the Docker host's listener,
    // TLS identity, firewall approval, background service, or sharing opt-in.
    let (port, _reservation) =
        crate::ports::reserve(destination.parent().unwrap()).ok_or("no local port")?;
    let origins = vec![
        format!("https://localhost:{port}"),
        format!("https://127.0.0.1:{port}"),
    ];
    let tls = stage.join("tls");
    if tls.exists() {
        std::fs::remove_dir_all(&tls).map_err(|_| "cannot replace old identity")?;
    }
    let command = moss_launcher::runtime::command(install, "openssl");
    moss_network::tls::local_certificate_with_command(&tls, &origins, command)?;
    Config {
        listen: ([0, 0, 0, 0], port).into(),
        origins,
        sharing: false,
        certificate: destination.join("tls/certificate.pem"),
        private_key: destination.join("tls/key.pem"),
        credentials: destination.join(keystore::custody::BUNDLE_FILE),
    }
    .write(&stage.join("network.json"))
}
