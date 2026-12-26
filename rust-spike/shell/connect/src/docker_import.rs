//! M7 Move from Docker. Call preflight, stage, show the reconciliation, then activate.
//! Leaving this flow never removes the durable consumer fence in the destination.
use moss_backup::import::{self, default_destination, Error, PathColumn, Placement, Plan};
use moss_network::config::Config;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Folder settings that hold a path on the old computer, one entry per module folder
/// setting. Shipped inside this program, so an archive can never add to it.
const PATH_COLUMNS: &str = include_str!("../path-columns.json");

#[derive(Clone)]
pub struct Flow {
    pub destination: PathBuf,
    install: PathBuf,
    selected: Option<PathBuf>,
    inspection: Option<Value>,
    /// The owner's destination name for each captured root, under `vault/`.
    choices: BTreeMap<String, String>,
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
            choices: BTreeMap::new(),
        }
    }

    /// Records the owner's destination name for each captured folder. A name is one folder
    /// under `vault/`; two folders cannot share one. Inactive folders are not choosable.
    pub fn set_destinations(&mut self, chosen: &Value) -> Result<(), &'static str> {
        let Some(chosen) = chosen.as_object() else {
            return Ok(());
        };
        let mut next = BTreeMap::new();
        for (root, name) in chosen {
            let name = name.as_str().unwrap_or_default().trim();
            let valid = !name.is_empty()
                && name.len() <= 64
                && !name.starts_with('.')
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
            if !valid {
                return Err("Folder names use letters, numbers, dots, dashes and underscores.");
            }
            if next.values().any(|n: &String| n.eq_ignore_ascii_case(name)) {
                return Err("Each folder needs its own name.");
            }
            next.insert(root.clone(), name.to_owned());
        }
        self.choices = next;
        Ok(())
    }

    /// Whether every account on this install shares one computer account. Installs say
    /// otherwise in `account-mode.json`; none does today.
    fn shared_os_user(&self) -> bool {
        std::fs::read(self.install.join("account-mode.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|mode| mode["sharedOsUser"].as_bool())
            .unwrap_or(true)
    }

    fn path_columns() -> Vec<PathColumn> {
        let list: Vec<Value> = serde_json::from_str(PATH_COLUMNS).unwrap_or_default();
        list.iter()
            .filter_map(|c| {
                Some(PathColumn {
                    schema: c["schema"].as_str()?.into(),
                    table: c["table"].as_str()?.into(),
                    column: c["column"].as_str()?.into(),
                    json_path: Vec::new(),
                    json_string: c["jsonString"].as_bool().unwrap_or(false),
                    only_where: c["onlyWhere"]["column"]
                        .as_str()
                        .zip(c["onlyWhere"]["value"].as_str())
                        .map(|(a, b)| (a.to_owned(), b.to_owned())),
                })
            })
            .collect()
    }

    /// One row per captured folder with the destination it will land in.
    fn folders(&self) -> Value {
        let mounts = self
            .inspection
            .as_ref()
            .and_then(|facts| facts["mounts"].as_array().cloned())
            .unwrap_or_default();
        Value::Array(
            mounts
                .iter()
                .filter_map(|m| {
                    let root = m["archive"].as_str()?;
                    let fixed = m["disposition"] == "preserved-inactive";
                    let name = self.choices.get(root).cloned().unwrap_or_else(|| {
                        default_destination(root, m)
                            .rsplit('/')
                            .next()
                            .unwrap_or(root)
                            .to_owned()
                    });
                    Some(json!({"root": root, "from": m["target"], "name": name, "fixed": fixed}))
                })
                .collect(),
        )
    }

    /// Only chosen folders are named. The rest take their default at check and at move.
    fn placements(&self) -> Vec<Placement> {
        self.choices
            .iter()
            .map(|(root, name)| Placement {
                archive_root: root.clone(),
                destination: format!("vault/{name}"),
            })
            .collect()
    }

    fn plan(&self) -> Plan {
        Plan {
            capacity_bytes: free_bytes(self.destination.parent().unwrap_or(&self.destination)),
            max_schema_version: max_schema(&self.install.join("schema")),
            // The modules this Moss carries come from the list shipped inside this program.
            available_modules: import::ported_modules(),
            placements: self.placements(),
            renames: Default::default(),
            path_columns: Self::path_columns(),
            shared_os_user: self.shared_os_user(),
            default_missing: true,
        }
    }

    pub fn state(&self) -> Value {
        json!({"screen": "docker-import", "facts": self.inspection.clone().unwrap_or(Value::Null),
            "folders": self.folders(),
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

    /// The screen as it stands, with a message about the owner's folder choices.
    /// Marks a check result as refused because a folder name was rejected. The facts stay so
    /// the folder editor survives, but Move stays off until a check with good names succeeds.
    pub fn with_refusal(mut state: Value, reason: &str) -> Value {
        state["error"] = json!(reason);
        if state["facts"].is_object() {
            state["facts"]["canStage"] = json!(false);
        }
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
        let active: Vec<String> = inspection.report["modulesActive"]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        match import::stage(
            &path,
            words,
            import::StageTarget {
                destination: &self.destination,
                bundle: &bundle,
                repo: &self.install.join("schema"),
            },
            &plan,
            &inspection,
            keystore::platform::restore_store(&self.install).as_mut(),
            |stage, _| {
                prepare(stage, &install, &destination)?;
                prepare_modules(stage, &destination, &active)?;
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
            |fence| take_over(&self.destination, &self.install, fence),
            start,
        ) {
            Ok(result) => {
                if let Some(archive) = &self.selected {
                    import::mark_source_taken(archive);
                }
                json!({"screen": "docker-import-done",
                    "id": format!("local:{}", self.destination.file_name().unwrap().to_string_lossy()),
                    "started": result["started"],
                    "sharingReminder": self.was_shared(),
                    "frontPort": self.front_port()})
            }
            Err(error) => self.problem_on_result(error),
        }
    }

    /// True when the old Docker port was open to other devices. Sharing stays off after the
    /// move, so the done screen tells the owner to turn it on.
    fn was_shared(&self) -> bool {
        self.destination.join(TAKEOVER_NOTE).is_file()
    }

    /// The port the owner's https front must forward to, when the old install had a front.
    fn front_port(&self) -> Option<u16> {
        std::fs::read_to_string(self.destination.join(FRONT_NOTE))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    pub fn reconciliation(&self) -> Value {
        match import::reconciliation(&self.destination) {
            Ok(report) => json!({"screen": "docker-import-result", "showReport": true,
                "reconciliation": report["reconciliation"], "approvalDigest": report["approvalDigest"],
                "rollbackBranch": report["rollbackBranch"]}),
            Err(error) => self.problem(error),
        }
    }
}

fn prepare(stage: &Path, install: &Path, destination: &Path) -> Result<(), String> {
    // A moved computer starts private. It never inherits the Docker host's listener,
    // TLS identity, firewall approval, background service, or sharing opt-in.
    let (port, _reservation) =
        crate::ports::reserve(destination.parent().unwrap()).ok_or("no local port")?;
    let origins = crate::ports::origins(port);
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
        redirect_plain_http: false,
        certificate: destination.join("tls/certificate.pem"),
        private_key: destination.join("tls/key.pem"),
        credentials: destination.join(keystore::custody::BUNDLE_FILE),
    }
    .write(&stage.join("network.json"))
}

/// Gives the moved server its module settings, the same file a server made by the app gets
/// but without secrets (the carried key bundle supplies those), and records the modules the
/// old install had active so the first start installs them.
pub(crate) fn prepare_modules(
    stage: &Path,
    destination: &Path,
    active: &[String],
) -> Result<(), String> {
    crate::module_settings::write_module_settings(stage, destination)?;
    moss_network::instance::write_moved_modules(stage, active)
}

/// Gives the moved server the old port and the old addresses, once the source is verified
/// fenced. The saved receipt is never enough, so the live fence is checked again here and an
/// unfenced source changes nothing. Sharing stays off: opening the port to other devices
/// remains the owner's Sharing switch and its firewall approval.
pub fn take_over(destination: &Path, install: &Path, receipt: &Value) -> Result<(), String> {
    moss_backup::docker::check_fence(receipt)?;
    let plan = moss_backup::takeover::plan(receipt)?;
    let shared = plan.was_shared;
    let front_port = (!plan.fronted.is_empty()).then_some(plan.port);
    apply_takeover(destination, install, plan)?;
    // A front forwards plain http where the old app spoke it; this server speaks https only.
    if let Some(port) = front_port {
        std::fs::write(destination.join(FRONT_NOTE), format!("{port}\n"))
            .map_err(|_| "cannot record the front reminder".to_owned())?;
    }
    // The done screen reads this note; it holds no address or secret.
    if shared {
        std::fs::write(
            destination.join(TAKEOVER_NOTE),
            "old port was open to other devices\n",
        )
        .map_err(|_| "cannot record the sharing reminder".to_owned())?;
    }
    Ok(())
}

/// Holds the new port, and exists only when the old install was reached through an https front
/// such as a proxy. The owner must point that front at https on this port.
const FRONT_NOTE: &str = "takeover-front-port";

/// Present only when the old Docker port was open to other devices.
const TAKEOVER_NOTE: &str = "takeover-was-shared";

/// Writes the new address once the fence is proven. A failure leaves the old files in place.
fn apply_takeover(
    destination: &Path,
    install: &Path,
    plan: moss_backup::takeover::Plan,
) -> Result<(), String> {
    // Only a free port can be taken. Anything still listening there is a second server.
    std::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, plan.port)).map_err(|_| {
        "Something is still listening on the old port; stop it before moving".to_owned()
    })?;
    let file = destination.join("network.json");
    let current = Config::read(&file)?;
    let tls = destination.join("tls");
    let old = destination.join("tls.previous");
    if tls.exists() {
        let _ = std::fs::remove_dir_all(&old);
        std::fs::rename(&tls, &old).map_err(|_| "cannot replace old identity")?;
    }
    let command = moss_launcher::runtime::command(install, "openssl");
    let made = moss_network::tls::local_certificate_with_command(&tls, &plan.origins, command);
    if let Err(reason) = made {
        let _ = std::fs::remove_dir_all(&tls);
        let _ = std::fs::rename(&old, &tls);
        return Err(reason);
    }
    let config = Config {
        listen: ([0, 0, 0, 0], plan.port).into(),
        origins: plan.origins,
        redirect_plain_http: true,
        ..current
    };
    // Refuse here what the server would refuse at start, so the move never leaves it unable to run.
    if let Err(reason) = config
        .policy()
        .map(|_| ())
        .and_then(|_| config.write(&file))
    {
        let _ = std::fs::remove_dir_all(&tls);
        let _ = std::fs::rename(&old, &tls);
        return Err(reason);
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

#[cfg(test)]
mod takeover_tests {
    use super::*;

    fn plan() -> moss_backup::takeover::Plan {
        moss_backup::takeover::plan(&serde_json::json!({"address":{"ports":[0],"origins":[]}}))
            .expect("plan")
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("takeover-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tls")).unwrap();
        std::fs::write(dir.join("tls/marker"), "old").unwrap();
        std::fs::write(dir.join("network.json"), "old-config").unwrap();
        dir
    }

    /// The takeover plan for an install reached through an https front starts on its own
    /// settings: the front origin is trusted, the file round-trips, and the policy accepts it.
    #[test]
    fn a_prod_shaped_plan_with_an_https_front_starts() {
        let receipt = serde_json::json!({"address":{"ports":[1533],"shared":true,
            "origins":["http://moss.lan:1533","https://moss.example.org"]}});
        let plan = moss_backup::takeover::plan(&receipt).unwrap();
        let dir = folder("front");
        let file = dir.join("round-trip.json");
        let config = Config {
            listen: ([0, 0, 0, 0], plan.port).into(),
            origins: plan.origins,
            sharing: false,
            redirect_plain_http: true,
            certificate: dir.join("tls/certificate.pem"),
            private_key: dir.join("tls/key.pem"),
            credentials: dir.join("credentials.json"),
        };
        config.write(&file).unwrap();
        let read = Config::read(&file).expect("the server must start with the front origin");
        assert!(read.origins.iter().any(|o| o == "https://moss.example.org"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An old list that cannot start the server is refused before anything is switched.
    #[test]
    fn a_list_the_server_would_refuse_changes_nothing() {
        let receipt = serde_json::json!({"address":{"ports":[1533],"shared":true,
            "origins":["http://moss.example.org:1533","https://moss.example.org"]}});
        let plan = moss_backup::takeover::plan(&receipt).unwrap();
        let config = Config {
            listen: ([0, 0, 0, 0], plan.port).into(),
            origins: plan.origins,
            sharing: false,
            redirect_plain_http: true,
            certificate: "c".into(),
            private_key: "k".into(),
            credentials: "x".into(),
        };
        assert!(config.policy().is_err());
    }

    /// A source that cannot be proven fenced changes nothing.
    #[test]
    fn unfenced_source_refuses_and_changes_nothing() {
        let dir = folder("unfenced");
        let receipt = serde_json::json!({"format":"moss-docker-fence","address":{"ports":[48123],"origins":[]}});
        let error = take_over(&dir, std::path::Path::new("/nonexistent"), &receipt).unwrap_err();
        assert!(!error.is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.join("network.json")).unwrap(),
            "old-config"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("tls/marker")).unwrap(),
            "old"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A config that cannot be read changes nothing, certificate included.
    #[test]
    fn unreadable_config_leaves_identity_and_config_alone() {
        let dir = folder("cert");
        let mut plan = plan();
        plan.port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let result = apply_takeover(&dir, std::path::Path::new("/nonexistent"), plan);
        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("tls/marker")).unwrap(),
            "old"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("network.json")).unwrap(),
            "old-config"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod takeover_vm_proof {
    use super::*;
    use std::io::{Read, Write};

    /// Run only by the phase8_address_takeover proof inside its VM, against a real fence receipt.
    /// `PHASE8_RECEIPT` names the receipt and `PHASE8_EXPECT` is `refuse` or `take`.
    #[test]
    #[ignore]
    fn phase8_takeover_uses_the_live_fence_and_serves_the_old_port() {
        let receipt: Value = serde_json::from_slice(
            &std::fs::read(std::env::var("PHASE8_RECEIPT").unwrap()).unwrap(),
        )
        .unwrap();
        let root = std::env::temp_dir().join(format!("phase8-takeover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dest = root.join("data");
        std::fs::create_dir_all(dest.join("tls")).unwrap();
        let first = Config {
            listen: ([127, 0, 0, 1], 9).into(),
            origins: vec!["https://127.0.0.1:9".into()],
            sharing: false,
            redirect_plain_http: false,
            certificate: dest.join("tls/certificate.pem"),
            private_key: dest.join("tls/key.pem"),
            credentials: dest.join("credentials.json"),
        };
        first.write(&dest.join("network.json")).unwrap();
        let before = std::fs::read(dest.join("network.json")).unwrap();
        let result = take_over(&dest, &root, &receipt);
        if std::env::var("PHASE8_EXPECT").unwrap() == "refuse" {
            let reason = result.expect_err("an unfenced source must refuse");
            assert!(
                !reason.contains("still listening"),
                "refused for the wrong reason: {reason}"
            );
            assert_eq!(std::fs::read(dest.join("network.json")).unwrap(), before);
            println!("PHASE8 refused: {reason}");
            return;
        }
        result.expect("a fenced source is taken over");
        let config = Config::read(&dest.join("network.json")).unwrap();
        assert!(!config.sharing);
        let port = config.listen.port();
        let acceptor =
            moss_network::tls::acceptor(&config.certificate, &config.private_key).unwrap();
        let origin = config.origins[0].clone();
        let redirect = config.redirect_plain_http;
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(async move {
                    let (mut listening, _switch) =
                        moss_network::tls::Listening::bind(config.listen, config.sharing)
                            .await
                            .unwrap();
                    if redirect {
                        listening = listening.redirect_plain_http(config.origins.clone());
                    }
                    let app =
                        axum::Router::new().route("/ping", axum::routing::get(|| async { "pong" }));
                    let _ = moss_network::tls::serve_switched(listening, acceptor, app, None).await;
                });
        });
        std::thread::sleep(std::time::Duration::from_secs(2));
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(8)))
            .unwrap();
        let host = origin.trim_start_matches("https://").to_owned();
        stream
            .write_all(format!("GET /sign-in HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())
            .unwrap();
        let mut plain = String::new();
        let _ = stream.read_to_string(&mut plain);
        assert!(
            plain.starts_with("HTTP/1.1 308 ")
                && plain.contains(&format!("Location: {origin}/sign-in")),
            "plain http was not redirected: {plain:?}"
        );
        let mut client = std::process::Command::new("openssl")
            .args([
                "s_client",
                "-quiet",
                "-connect",
                &format!("127.0.0.1:{port}"),
                "-CAfile",
            ])
            .arg(dest.join("tls/certificate.pem"))
            .args(["-servername", host.split(':').next().unwrap()])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        client
            .stdin
            .as_mut()
            .unwrap()
            .write_all(
                format!("GET /ping HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let out = client.wait_with_output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("pong"));
        println!("PHASE8 took over port {port}: https serves, plain http gets only a redirect");
    }
}

#[cfg(test)]
mod path_column_tests {
    use super::*;

    fn listed_keys() -> Vec<String> {
        let list: Vec<Value> = serde_json::from_str(PATH_COLUMNS).expect("shipped list parses");
        list.iter()
            .map(|c| {
                c["onlyWhere"]["value"]
                    .as_str()
                    .expect("every entry names its setting key")
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn shipped_list_is_not_empty_and_builds_columns() {
        assert!(!listed_keys().is_empty());
    }

    /// Every folder setting the modules declare must have a path-column entry, so a new
    /// folder setting cannot ship without its stored value being rewritten on import.
    #[test]
    fn every_declared_folder_setting_is_listed() {
        let keys = listed_keys();
        let source = include_str!("../../app/src/modules.rs");
        let mut declared = Vec::new();
        // Only literals used as a stored preference key count. Other names that merely end
        // in "-folder" (such as a module's folder id) are not stored settings.
        let key_lines = [
            "preference_key:",
            "preference:",
            "path_key:",
            "key:",
            "vec![\"",
        ];
        for line in source
            .lines()
            .filter(|l| key_lines.iter().any(|k| l.contains(k)))
        {
            for quoted in line.split('"').skip(1).step_by(2) {
                let folder_like = quoted.ends_with("-path") || quoted.ends_with("-folder");
                if folder_like && quoted.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                    declared.push(quoted.to_owned());
                }
            }
        }
        declared.sort();
        declared.dedup();
        assert!(
            !declared.is_empty(),
            "the scan must find the declared settings"
        );
        for key in &declared {
            assert!(
                keys.contains(key),
                "folder setting {key} has no path-column entry"
            );
        }
    }
}

#[cfg(test)]
mod moved_modules_tests {
    use super::*;

    /// The moved server gets the module settings file an app-made server gets, pointed at its
    /// final folder and holding no secret, plus the list of modules to install on first start.
    #[test]
    fn move_writes_module_settings_and_the_active_module_list() {
        let root = std::env::temp_dir().join(format!("moved-modules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (stage, destination) = (root.join("stage"), root.join("final"));
        std::fs::create_dir_all(&stage).unwrap();
        prepare_modules(&stage, &destination, &["tasks".into(), "finance".into()]).unwrap();
        let settings: Value =
            serde_json::from_slice(&std::fs::read(stage.join("modules.json")).unwrap()).unwrap();
        assert_eq!(settings["data"], json!(destination.join("modules")));
        assert_eq!(settings["notes_base"], json!(destination.join("notes")));
        let keys: Vec<_> = settings.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            ["data", "notes_base"],
            "no key, address or password is written"
        );
        assert_eq!(
            moss_network::instance::moved_modules(&stage),
            vec!["tasks".to_owned(), "finance".to_owned()]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The shipped list decides what is offered, so a fresh install carries the modules with
    /// no file beside it, and Workshop and Food are not among them.
    #[test]
    fn shipped_list_carries_modules_and_not_workshop_or_food() {
        let flow = Flow::new(Path::new("/tmp/none"), Path::new("/tmp/none"));
        let offered = flow.plan().available_modules;
        assert!(offered.iter().any(|m| m == "tasks"));
        assert!(!offered.iter().any(|m| m == "workshop" || m == "food"));
    }
}
