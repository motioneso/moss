use crate::policy::Policy;
use safety_core::{
    auth::SessionCookies,
    db::{Database, RuntimeRole},
    http::Platform,
    origin::TrustedOrigins,
    secret::SecretCipher,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub listen: SocketAddr,
    pub origins: Vec<String>,
    #[serde(default)]
    pub sharing: bool,
    /// Set when this server took over an address that clients reached over plain http.
    #[serde(default)]
    pub redirect_plain_http: bool,
    pub certificate: PathBuf,
    pub private_key: PathBuf,
    pub credentials: PathBuf,
}

// Runtime consumes its own fields; module and database fields share the bundle.
#[derive(Deserialize)]
struct Credentials {
    app_url: String,
    auth_url: String,
    auth_secret: String,
    connector_key: String,
    #[serde(default)]
    module_connector_key: Option<String>,
    #[serde(default)]
    module_connector_key_id: Option<String>,
    #[serde(default)]
    module_connector_keys_retired: Option<String>,
}

/// The old app's connector key variables for `key`: its id and every retired key it still
/// held, so connector credentials sealed before a rotation keep opening. The id and retired
/// keys belong to `imported`; any other key gets neither.
pub fn connector_keyring_env(
    key: &str,
    imported: Option<&str>,
    id: Option<&str>,
    retired: Option<&str>,
) -> std::collections::HashMap<String, String> {
    let mut env = std::collections::HashMap::from([(
        "JARVIS_CONNECTOR_SECRET_KEY".to_string(),
        key.to_string(),
    )]);
    if imported == Some(key) {
        if let Some(id) = id.filter(|id| !id.is_empty()) {
            env.insert("JARVIS_CONNECTOR_SECRET_KEY_ID".into(), id.into());
        }
        if let Some(retired) = retired.filter(|r| !r.is_empty()) {
            env.insert("JARVIS_CONNECTOR_SECRET_KEYS".into(), retired.into());
        }
    }
    env
}

impl Config {
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = private_read(path)?;
        let config: Self =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid network configuration")?;
        config.policy()?;
        Ok(config)
    }

    pub fn local_origin(&self) -> Option<&str> {
        self.origins
            .iter()
            .find(|origin| {
                url::Url::parse(origin)
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_owned))
                    .is_some_and(|host| {
                        host == "localhost"
                            || host
                                .trim_matches(['[', ']'])
                                .parse::<std::net::IpAddr>()
                                .is_ok_and(crate::policy::loopback)
                    })
            })
            .map(String::as_str)
    }

    pub fn policy(&self) -> Result<Policy, String> {
        let origins: Vec<&str> = self.origins.iter().map(String::as_str).collect();
        let policy = Policy::with_listener_port(&origins, self.sharing, Some(self.listen.port()))
            .map_err(str::to_owned)?;
        // Binding all interfaces lets the switch take effect without restarting. Every
        // request is still checked, including existing keep-alive connections.
        if self.listen.ip().is_multicast() {
            return Err("A multicast listener is not supported".into());
        }
        if !self.origins.iter().any(|origin| {
            let h: axum::http::HeaderMap = [(
                axum::http::header::HOST,
                origin.trim_start_matches("https://").parse().unwrap(),
            )]
            .into_iter()
            .collect();
            policy.local_authority(&h)
        }) {
            return Err("Keep a loopback origin for local owner setup and recovery".into());
        }
        self.check_ports()?;
        Ok(policy)
    }

    /// An origin on the listener's port is this server. An origin on another port is accepted
    /// only as a front, meaning a proxy the owner set up that forwards to this listener, and
    /// only when it names a different host from every origin on the listener's port.
    /// Browsers share cookies across ports of one host, so an off-port origin on a host this
    /// server also answers for could read or overwrite the session cookie of another program.
    /// Loopback origins must always use the listener's port. The list comes from the
    /// owner's configuration file only; no request can add to it.
    fn check_ports(&self) -> Result<(), String> {
        let parsed: Vec<url::Url> = self
            .origins
            .iter()
            .map(|o| url::Url::parse(o).map_err(|_| "Invalid HTTPS origin".to_owned()))
            .collect::<Result<_, _>>()?;
        let port = Some(self.listen.port());
        let own_hosts: Vec<&str> = parsed
            .iter()
            .filter(|u| u.port_or_known_default() == port)
            .filter_map(|u| u.host_str())
            .collect();
        for url in parsed.iter().filter(|u| u.port_or_known_default() != port) {
            let host = url.host_str().unwrap_or_default();
            let bare = host.trim_matches(['[', ']']);
            let local = host == "localhost"
                || bare
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(crate::policy::loopback);
            if local {
                return Err("Every local origin must use the listener's port".into());
            }
            if own_hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
                return Err(
                    "A front origin must name a different host from the listener's own origins"
                        .into(),
                );
            }
        }
        Ok(())
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|_| "Cannot encode network configuration")?;
        private_write(path, &bytes)
    }

    pub async fn platform(&self) -> Result<Arc<Platform>, String> {
        self.platform_at(str::to_owned).await
    }

    /// The platform with each database address passed through `address` first.
    pub async fn platform_at(
        &self,
        address: impl Fn(&str) -> String,
    ) -> Result<Arc<Platform>, String> {
        let raw = private_read(&self.credentials)?;
        // A wrapped key bundle holds the same credentials with no plaintext. A locked
        // key store refuses to start with that reason.
        let plain: Vec<u8> = if is_bundle(&raw) {
            let instance = self
                .credentials
                .parent()
                .and_then(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "default".into());
            let root = self
                .credentials
                .parent()
                .map(|f| f.to_path_buf())
                .unwrap_or_default();
            // Only a key file the owner recorded at setup counts. An environment
            // setting on its own never unlocks a desktop server from a plain file.
            let key_file = agreed_key_file(&root);
            let store = keystore::platform::platform_store();
            open_bundle_credentials(
                &raw,
                store.as_ref(),
                &keystore::platform::service_name(&instance),
                key_file.as_deref(),
            )?
        } else {
            raw
        };
        let c: Credentials =
            serde_json::from_slice(&plain).map_err(|_| "Invalid credential file")?;
        if c.auth_secret.len() < 32 {
            return Err("The session signing secret needs at least thirty-two characters".into());
        }
        let mut env = std::collections::HashMap::new();
        env.insert("BETTER_AUTH_SECRET".into(), c.auth_secret);
        // Select Secure cookies for native TLS; no proxy headers are trusted.
        env.insert("JARVIS_TRUST_PROXY".into(), "loopback".into());
        // The retired keys ride with the key they were imported beside (the module key).
        let imported = c
            .module_connector_key
            .as_deref()
            .unwrap_or(&c.connector_key);
        env.extend(connector_keyring_env(
            &c.connector_key,
            Some(imported),
            c.module_connector_key_id.as_deref(),
            c.module_connector_keys_retired.as_deref(),
        ));
        env.insert("JARVIS_AUTH_BASE_URL".into(), self.origins[0].clone());
        env.insert("JARVIS_AUTH_TRUSTED_ORIGINS".into(), self.origins.join(","));
        let app = Database::connect(&address(&c.app_url), 8, RuntimeRole::App)
            .await
            .map_err(|_| "Cannot connect using the app runtime role")?;
        let auth = Database::connect(&address(&c.auth_url), 4, RuntimeRole::Auth)
            .await
            .map_err(|_| "Cannot connect using the auth runtime role")?;
        Ok(Arc::new(Platform {
            app,
            auth,
            sessions: SessionCookies::from_env(&env)?,
            connectors: SecretCipher::connectors(&env).map_err(|_| "Invalid connector key")?,
            origins: TrustedOrigins::from_env(&env, self.listen.port())?,
            act_as: Default::default(),
        }))
    }
}

/// These files live outside exports and must have owner-only permissions on Unix.
pub fn private_read(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "Cannot read a required private file")?;
    if !meta.is_file() || meta.len() > 1_048_576 {
        return Err("Expected a regular private file under one megabyte".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err("Private files need owner-only permissions".into());
        }
    }
    fs::read(path).map_err(|_| "Cannot read a required private file".into())
}

pub fn private_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or("A private file needs a parent folder")?;
    let tmp = parent.join(format!(".moss-{}.tmp", uuid::Uuid::new_v4()));
    let mut keep_tmp = false;
    let result: Result<(), String> = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .map_err(|_| "Cannot create private configuration".to_owned())?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "Cannot save private configuration".to_owned())?;
        // Windows refuses to rename a file that is still open.
        drop(file);
        replace(
            &tmp,
            path,
            bytes,
            cfg!(windows),
            20,
            std::time::Duration::from_millis(100),
            || can_rename_in(parent),
        )
        .map_err(|(e, in_place)| match in_place {
            Some(w) => {
                keep_tmp = true;
                format!("Cannot replace private configuration ({e}; {w})")
            }
            None => format!("Cannot replace private configuration ({e})"),
        })
    })();
    // Also covers the in-place fallback, which leaves the temporary copy behind.
    if !keep_tmp {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Moves the complete temporary file over `path`.
///
/// On Windows the move can be refused for two different reasons. A scanner or indexer can hold the
/// new file for a moment, which a short retry rides out. The database helper can also keep a
/// folder open in a way that refuses every rename inside it for as long as it runs, which no retry
/// fixes. `folder_allows_rename` tells the two apart, so the second case writes in place at once
/// instead of waiting out every retry. Returns the move error, plus the in-place error when the
/// fallback also failed.
fn replace(
    tmp: &Path,
    path: &Path,
    bytes: &[u8],
    windows: bool,
    retries: u32,
    delay: std::time::Duration,
    folder_allows_rename: impl Fn() -> bool,
) -> Result<(), (std::io::Error, Option<std::io::Error>)> {
    let mut tries = 0;
    loop {
        match fs::rename(tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if windows && tries < retries && (tries > 0 || folder_allows_rename()) => {
                tries += 1;
                let _ = e;
                std::thread::sleep(delay);
            }
            // Write in place, and keep the complete temporary copy if that write fails.
            Err(e) if windows => return fs::write(path, bytes).map_err(|w| (e, Some(w))),
            Err(e) => return Err((e, None)),
        }
    }
}

/// Whether a file can be renamed inside `dir`. Answers true when the check itself cannot be made.
fn can_rename_in(dir: &Path) -> bool {
    let from = dir.join(format!(".moss-{}.probe", uuid::Uuid::new_v4()));
    let to = from.with_extension("probe2");
    if fs::write(&from, b"").is_err() {
        return true;
    }
    let moved = fs::rename(&from, &to).is_ok();
    let _ = fs::remove_file(&from);
    let _ = fs::remove_file(&to);
    moved
}

/// Secrets the module settings used to hold in plain text. They now come from
/// the wrapped credential bundle.
#[derive(Clone)]
pub struct ModuleSecrets {
    pub connector_key: String,
    pub ai_key: Option<String>,
    /// Id the old app gave the current AI key. Absent means the default.
    pub ai_key_id: Option<String>,
    /// Retired AI keys as the old app's JSON object of {id: secret}.
    pub ai_keys_retired: Option<String>,
    /// Id the old app gave the current connector key. Absent means the default.
    pub connector_key_id: Option<String>,
    /// Retired connector keys as the old app's JSON object of {id: secret}.
    pub connector_keys_retired: Option<String>,
    pub producer_url: String,
    pub migrations_url: Option<String>,
    pub worker_url: Option<String>,
    pub embeddings_api_key: Option<String>,
}

/// The recorded key file for an instance, when present. An environment
/// setting may point at it, but may never substitute a different file.
fn agreed_key_file(root: &Path) -> Option<std::path::PathBuf> {
    let recorded = keystore::custody::recorded_key_file(root)?;
    let env_path = std::env::var_os("MOSS_KEY_FILE").map(std::path::PathBuf::from);
    match env_path {
        Some(env) if env != recorded => None,
        _ => Some(recorded),
    }
}

/// Whether these bytes are a wrapped key custody bundle, read from its own header.
pub fn is_bundle(raw: &[u8]) -> bool {
    let Ok(bundle) = serde_json::from_slice::<serde_json::Value>(raw) else {
        return false;
    };
    let Some(header) = bundle.get("header").and_then(serde_json::Value::as_str) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(header)
        .map(|header| {
            header.get("kind").and_then(serde_json::Value::as_str)
                == Some("moss-key-custody-bundle")
        })
        .unwrap_or(false)
}

/// Opens wrapped bundle credentials with a key store. A locked store refuses.
pub fn open_bundle_credentials(
    raw: &[u8],
    store: &dyn keystore::custody::OsKeyStore,
    service: &str,
    key_file: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let bundle: serde_json::Value =
        serde_json::from_slice(raw).map_err(|_| "Invalid credential file")?;
    let master = keystore::custody::load_master(store, service, key_file)
        .map_err(|e| format!("{}: {}", e.code(), e.reason()))?;
    keystore::custody::unwrap_with_master(&bundle, &master)
        .map_err(|e| format!("{}: {}", e.code(), e.reason()))
}

impl Config {
    /// The module secrets from the credentials, opening a wrapped bundle if
    /// present: connector key, module AI key if any, and the app address that
    /// the module settings used to repeat as their producer address.
    pub fn module_secrets(&self) -> Result<ModuleSecrets, String> {
        let raw = private_read(&self.credentials)?;
        let plain = if is_bundle(&raw) {
            let instance = self
                .credentials
                .parent()
                .and_then(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "default".into());
            let root = self
                .credentials
                .parent()
                .map(|f| f.to_path_buf())
                .unwrap_or_default();
            let key_file = agreed_key_file(&root);
            let store = keystore::platform::platform_store();
            open_bundle_credentials(
                &raw,
                store.as_ref(),
                &keystore::platform::service_name(&instance),
                key_file.as_deref(),
            )?
        } else {
            raw
        };
        module_secrets_from_plain(&plain)
    }

    /// The connector key from the credentials, opening a wrapped bundle if present.
    pub fn connector_key(&self) -> Result<String, String> {
        Ok(self.module_secrets()?.connector_key)
    }
}

/// Reads the module secrets out of opened credentials.
pub fn module_secrets_from_plain(plain: &[u8]) -> Result<ModuleSecrets, String> {
    #[derive(Deserialize)]
    struct OnlyKeys {
        connector_key: String,
        #[serde(default)]
        module_ai_key: Option<String>,
        #[serde(default)]
        module_ai_key_id: Option<String>,
        #[serde(default)]
        module_ai_keys_retired: Option<String>,
        #[serde(default)]
        module_connector_key_id: Option<String>,
        #[serde(default)]
        module_connector_keys_retired: Option<String>,
        app_url: String,
        #[serde(default)]
        module_migrations_url: Option<String>,
        #[serde(default)]
        module_worker_url: Option<String>,
        #[serde(default)]
        module_embeddings_key: Option<String>,
        #[serde(default)]
        module_producer_url: Option<String>,
        #[serde(default)]
        module_connector_key: Option<String>,
    }
    let parsed: OnlyKeys = serde_json::from_slice(plain).map_err(|_| "Invalid credential file")?;
    Ok(ModuleSecrets {
        // Module-specific values ride in the bundle when they differ
        // from the credentials file's own values, and win here.
        connector_key: parsed.module_connector_key.unwrap_or(parsed.connector_key),
        ai_key: parsed.module_ai_key,
        ai_key_id: parsed.module_ai_key_id,
        ai_keys_retired: parsed.module_ai_keys_retired,
        connector_key_id: parsed.module_connector_key_id,
        connector_keys_retired: parsed.module_connector_keys_retired,
        producer_url: parsed.module_producer_url.unwrap_or(parsed.app_url),
        migrations_url: parsed.module_migrations_url,
        worker_url: parsed.module_worker_url,
        embeddings_api_key: parsed.module_embeddings_key,
    })
}

#[cfg(test)]
mod custody_tests {
    use super::*;
    use keystore::custody::{wrap_bundle, FakeMode, MasterKey, MemoryStore, OsKeyStore};
    use keystore::recovery::RecoveryKey;

    #[test]
    fn custody_bundle_with_database_and_module_keys_opens_for_runtime() {
        let root = tempfile::tempdir().unwrap();
        let generated: String = MasterKey::generate()
            .bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let role = root.path().join("database/secrets/moss_admin");
        std::fs::create_dir_all(role.parent().unwrap()).unwrap();
        std::fs::write(&role, &generated).unwrap();
        let plain = serde_json::json!({"app_url":"postgres://runtime@localhost/db", "auth_url":"postgres://auth@localhost/db", "auth_secret":generated, "connector_key":generated});
        std::fs::write(
            root.path().join("credentials.json"),
            serde_json::to_vec(&plain).unwrap(),
        )
        .unwrap();
        std::fs::write(
            root.path().join("modules.json"),
            serde_json::to_vec(&serde_json::json!({"ai_key":generated})).unwrap(),
        )
        .unwrap();
        let mut store = MemoryStore::new(FakeMode::Working);
        keystore::custody::prepare_instance(root.path(), &mut store, "svc")
            .unwrap()
            .commit_with(&mut store, "svc")
            .unwrap();
        let raw = std::fs::read(root.path().join(keystore::custody::BUNDLE_FILE)).unwrap();
        let opened = open_bundle_credentials(&raw, &store, "svc", None).unwrap();
        let credentials: Credentials = serde_json::from_slice(&opened)
            .expect("runtime must accept the real migrated bundle payload");
        assert!(credentials.auth_secret == generated && credentials.connector_key == generated);
    }

    #[test]
    fn bundle_is_recognised_and_locked_store_refuses() {
        let creds = br#"{"app_url":"x","auth_url":"y","auth_secret":"z","connector_key":"k"}"#;
        assert!(!is_bundle(creds));
        let master = MasterKey::generate();
        let bundle = wrap_bundle(&master, &RecoveryKey::generate(), creds);
        let raw = serde_json::to_vec(&bundle).unwrap();
        assert!(is_bundle(&raw));
        let mut store = MemoryStore::new(FakeMode::Working);
        store.store_master("svc", &master).unwrap();
        assert_eq!(
            open_bundle_credentials(&raw, &store, "svc", None).unwrap(),
            creds
        );
        let locked = MemoryStore::new(FakeMode::Locked);
        let error = open_bundle_credentials(&raw, &locked, "svc", None).unwrap_err();
        assert!(error.starts_with("app_keystore_locked"), "{error}");
    }
}

#[cfg(test)]
mod replace_tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Duration;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moss-replace-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A non-empty folder at the target makes every rename fail, like a pinned Windows folder.
    fn refused_target(dir: &Path) -> (PathBuf, PathBuf) {
        let tmp = dir.join("new.tmp");
        fs::write(&tmp, b"new").unwrap();
        let target = dir.join("target");
        fs::create_dir_all(target.join("blocker")).unwrap();
        (tmp, target)
    }

    #[test]
    fn a_pinned_folder_skips_the_retries() {
        let dir = scratch();
        let (tmp, target) = refused_target(&dir);
        let asked = Cell::new(0);
        let started = std::time::Instant::now();
        // The in-place write onto a folder also fails, which proves the fallback ran.
        let err = replace(
            &tmp,
            &target,
            b"new",
            true,
            20,
            Duration::from_millis(100),
            || {
                asked.set(asked.get() + 1);
                false
            },
        )
        .unwrap_err();
        assert!(err.1.is_some(), "fell back to writing in place");
        assert_eq!(asked.get(), 1);
        assert!(started.elapsed() < Duration::from_millis(500));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_that_allows_renames_keeps_retrying() {
        let dir = scratch();
        let (tmp, target) = refused_target(&dir);
        let asked = Cell::new(0);
        let err = replace(
            &tmp,
            &target,
            b"new",
            true,
            3,
            Duration::from_millis(1),
            || {
                asked.set(asked.get() + 1);
                true
            },
        )
        .unwrap_err();
        assert!(err.1.is_some());
        assert_eq!(
            asked.get(),
            1,
            "the folder is checked once, not on every retry"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn outside_windows_a_refused_move_is_an_error_with_no_fallback() {
        let dir = scratch();
        let (tmp, target) = refused_target(&dir);
        let err = replace(
            &tmp,
            &target,
            b"new",
            false,
            20,
            Duration::from_millis(1),
            || false,
        )
        .unwrap_err();
        assert!(err.1.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_normal_folder_allows_renames_and_the_check_leaves_nothing_behind() {
        let dir = scratch();
        assert!(can_rename_in(&dir));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod front_tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue, Method};

    /// Shaped like a moved install: three listener-port origins and one https front on 443.
    fn moved(origins: &[&str], port: u16) -> Config {
        Config {
            listen: ([0, 0, 0, 0], port).into(),
            origins: origins.iter().map(|o| (*o).to_owned()).collect(),
            sharing: true,
            redirect_plain_http: true,
            certificate: "c".into(),
            private_key: "k".into(),
            credentials: "x".into(),
        }
    }

    const PROD: [&str; 4] = [
        "https://127.0.0.1:1533",
        "https://localhost:1533",
        "https://moss.example.org",
        "https://moss.lan:1533",
    ];

    fn headers(host: &str, origin: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("host", HeaderValue::from_str(host).unwrap());
        if let Some(o) = origin {
            h.insert("origin", HeaderValue::from_str(o).unwrap());
        }
        h
    }

    #[test]
    fn an_owner_configured_front_on_another_port_is_accepted() {
        assert!(moved(&PROD, 1533).policy().is_ok());
    }

    #[test]
    fn a_front_on_the_hosts_own_name_or_a_loopback_off_port_is_refused() {
        // Same host as an origin served here: cookies are shared across ports.
        let same_host = [
            "https://127.0.0.1:1533",
            "https://localhost:1533",
            "https://moss.lan:1533",
            "https://moss.lan:8443",
        ];
        assert!(moved(&same_host, 1533).policy().is_err());
        let local = ["https://127.0.0.1:1533", "https://localhost:9999"];
        assert!(moved(&local, 1533).policy().is_err());
        // The loopback origin is still required.
        assert!(moved(&["https://moss.example.org"], 1533).policy().is_err());
    }

    #[test]
    fn requests_through_the_front_pass_and_unlisted_origins_are_refused() {
        let policy = moved(&PROD, 1533).policy().unwrap();
        let peer: std::net::IpAddr = [127, 0, 0, 1].into();
        let get = &Method::GET;
        let post = &Method::POST;
        assert_eq!(
            policy.check(&headers("moss.example.org", None), get, peer),
            Ok(())
        );
        assert_eq!(
            policy.check(
                &headers("moss.example.org", Some("https://moss.example.org")),
                post,
                peer
            ),
            Ok(())
        );
        // A page on another site cannot post through the front.
        assert_eq!(
            policy.check(
                &headers("moss.example.org", Some("https://evil.example")),
                post,
                peer
            ),
            Err(403)
        );
        // An unlisted host, or the front's name on the wrong port, is not this server.
        assert_eq!(
            policy.check(&headers("other.example.org", None), get, peer),
            Err(421)
        );
        assert_eq!(
            policy.check(&headers("moss.example.org:8443", None), get, peer),
            Err(421)
        );
        // The front never gives setup rights: only a loopback origin does.
        assert!(!policy.local_authority(&headers("moss.example.org", None)));
    }

    fn sharing_off(origins: &[&str]) -> Policy {
        let mut c = moved(origins, 1533);
        c.sharing = false;
        c.policy().unwrap()
    }

    #[test]
    fn a_front_works_from_loopback_with_sharing_off() {
        let policy = sharing_off(&PROD);
        let lo: std::net::IpAddr = [127, 0, 0, 1].into();
        let get = &Method::GET;
        assert_eq!(
            policy.check(&headers("moss.example.org", None), get, lo),
            Ok(())
        );
        assert_eq!(
            policy.check(&headers("127.0.0.1:1533", None), get, lo),
            Ok(())
        );
        // IPv4-mapped loopback, as a dual-stack listener reports it.
        let mapped: std::net::IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        assert_eq!(
            policy.check(&headers("moss.example.org", None), get, mapped),
            Ok(())
        );
    }

    #[test]
    fn a_front_host_from_another_device_is_refused_with_sharing_off() {
        let policy = sharing_off(&PROD);
        let get = &Method::GET;
        for peer in ["192.0.2.9", "100.64.0.7", "2001:db8::1"] {
            let peer: std::net::IpAddr = peer.parse().unwrap();
            assert_eq!(
                policy.check(&headers("moss.example.org", None), get, peer),
                Err(403)
            );
            assert_eq!(
                policy.check(&headers("moss.lan:1533", None), get, peer),
                Err(403)
            );
            assert_eq!(
                policy.check(&headers("127.0.0.1:1533", None), get, peer),
                Err(403)
            );
        }
    }

    #[test]
    fn a_front_post_with_a_foreign_origin_is_refused_with_sharing_off() {
        let policy = sharing_off(&PROD);
        let lo: std::net::IpAddr = [127, 0, 0, 1].into();
        let post = &Method::POST;
        assert_eq!(
            policy.check(&headers("moss.example.org", None), post, lo),
            Err(403)
        );
        assert_eq!(
            policy.check(
                &headers("moss.example.org", Some("https://evil.example")),
                post,
                lo
            ),
            Err(403)
        );
    }

    #[test]
    fn a_listener_port_name_over_loopback_keeps_todays_refusal_with_sharing_off() {
        // moss.lan:1533 is served here directly, not a front, so Sharing still gates it.
        let policy = sharing_off(&PROD);
        let lo: std::net::IpAddr = [127, 0, 0, 1].into();
        assert_eq!(
            policy.check(&headers("moss.lan:1533", None), &Method::GET, lo),
            Err(403)
        );
        assert_eq!(
            policy.check(&headers("unlisted.example", None), &Method::GET, lo),
            Err(421)
        );
    }
}
