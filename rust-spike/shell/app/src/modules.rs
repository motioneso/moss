//! Explicit assembly for an existing approved module catalog. Installation/bootstrap
//! still owns module schema creation; this opens the installed catalog.
use crate::module_embedding::{ActivityRows, EmbeddingConfig, SettingsEmbeddings};
use anyhow::Result;
use axum::{
    body::Bytes,
    extract::{Path as UrlPath, Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    routing::{any, get},
    Extension, Json, Router,
};
use moss_backtrack_host::BacktrackPorts;
use moss_calendar_host::CalendarPorts;
use moss_connectors_host::ConnectorsPorts;
use moss_email_host::EmailPorts;
use moss_meetings_host::MeetingsPorts;
use moss_memory_host::ports::MemoryPorts;
use moss_module_host::{
    account_preferences::{
        weather_bindings, wellness_bindings, AccountPreferencesPorts, Binding, JsonShape,
    },
    ai::{
        EmbeddingsOnly, FixedEmbeddings, Intelligence, IntelligenceEmbeddings,
        DEFAULT_EMBEDDING_MODEL,
    },
    application::{Application, Configuration},
    folder_settings::{FolderSetting, FolderSettingsPorts},
    folder_sync_status::FolderSyncStatusPorts,
    frame::AssetPolicy,
    linked_notes::{LinkedNotesPorts, PreferenceFolder, PreferenceFolders},
    memory_cleanup::{MemoryCleanupPorts, MemoryCleanupSource},
    memory_ingest::{MemoryIngestPorts, MemoryIngestSource},
    memory_search::MemorySearchPorts,
    memory_vault::MemoryVaultPorts,
    runtime::{CallScope, Ports, Request},
    worker::Worker,
};
use moss_scratchpad_host::ScratchpadPorts;
use safety_core::{
    access::AccessContext,
    db::Database,
    secret::{Secret, SecretCipher},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Largest per-invocation fuel a module manifest may request on this server.
const DEFAULT_FUEL_CEILING: u64 = 250_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub(crate) data: PathBuf,
    /// Absent until the module installer records the instance owner.
    #[serde(default)]
    pub(crate) admin_user_id: Option<uuid::Uuid>,
    /// Absent after key custody strips it. The bundle supplies it at start.
    #[serde(default)]
    pub(crate) migrations_url: String,
    /// Absent after key custody strips it. The bundle supplies the app address.
    #[serde(default)]
    pub(crate) producer_url: String,
    /// Absent after key custody strips it. The bundle supplies it at start.
    #[serde(default)]
    pub(crate) worker_url: String,
    /// Absent after key custody strips it. The bundle supplies it at start.
    #[serde(default)]
    pub(crate) connector_key: String,
    /// Opens stored AI provider credentials. Absent means module AI fails closed.
    #[serde(default)]
    pub(crate) ai_key: Option<String>,
    #[serde(default)]
    pub(crate) fuel_ceiling: Option<u64>,
    /// Folder holding the pinned browser (see module-host/tools/fetch-chrome.sh). Absent means
    /// the browser port answers `unsupported`.
    #[serde(default)]
    pub(crate) browser_dir: Option<PathBuf>,
    /// Base folder for per-account notes roots (`<base>/<account id>`). Needed by People.
    #[serde(default)]
    pub(crate) notes_base: Option<PathBuf>,
    /// Base folder for per-account private areas (`<base>/<account id>`). Defaults to
    /// `<data>/private-notes`; it must stay outside every linked notes folder.
    #[serde(default)]
    pub(crate) private_base: Option<PathBuf>,
    /// One OpenAI-style embeddings endpoint for every account. Absent means embeddings fail closed.
    #[serde(default)]
    pub(crate) embeddings: Option<EmbeddingSettings>,
    /// TEST ONLY. An http loopback address that stands in for Google's token endpoint.
    /// Never set in a real install; anything but http on this machine is refused at start.
    #[serde(default)]
    pub(crate) test_only_google_token_url: Option<String>,
    /// TEST ONLY. Stand-in IMAP and SMTP servers on this machine for the mail login test.
    /// Never set in a real install.
    #[serde(default)]
    pub(crate) test_only_mail: Option<TestOnlyMail>,
    /// TEST ONLY. An http loopback address of a stand-in Plaid. Bank calls go there instead of
    /// to Plaid. Refused in a release build.
    #[serde(default)]
    pub(crate) test_only_plaid_url: Option<String>,
    /// The helper browser for one person's Outlook calendar. Absent means no Outlook calendar
    /// reader. The address must be plain http on this machine.
    #[serde(default)]
    pub(crate) outlook_browser: Option<OutlookBrowser>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlookBrowser {
    endpoint: String,
    /// The one person this helper belongs to.
    owner: uuid::Uuid,
    /// The Outlook account address the helper must show.
    account: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestOnlyMail {
    imap_port: u16,
    #[serde(default)]
    imap_tls: bool,
    smtp_port: u16,
    smtp_security: String,
    /// The one certificate the login test trusts. Absent trusts nothing.
    #[serde(default)]
    trusted_certificate: Option<PathBuf>,
    /// TEST ONLY. Optional overrides for IMAP IDLE watcher timings in debug builds.
    #[serde(default)]
    reidle_ms: Option<u64>,
    #[serde(default)]
    fallback_poll_ms: Option<u64>,
    #[serde(default)]
    no_idle_poll_ms: Option<u64>,
    #[serde(default)]
    reconcile_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingSettings {
    url: String,
    model: String,
    #[serde(default)]
    api_key: String,
}

// Used when the instance has no AI key. Calls fail closed.
struct UnconfiguredIntelligence;
impl Intelligence for UnconfiguredIntelligence {
    fn generate(&self, _: &CallScope, _: &Request) -> Result<Value> {
        anyhow::bail!("Module AI is not configured on this server")
    }
    fn embed(&self, _: &CallScope, _: &Request) -> Result<Value> {
        anyhow::bail!("Module embeddings are not configured on this server")
    }
}

/// Notes indexing and search over the account's folder, using the configured embeddings.
fn memory(
    database: Database,
    base: PathBuf,
    private_base: PathBuf,
    embeddings: Arc<IntelligenceEmbeddings>,
    next: Arc<dyn Ports>,
) -> Result<Arc<dyn Ports>> {
    let key = ("notes".to_string(), "source".to_string());
    let cleanup = Arc::new(
        MemoryCleanupPorts::new(
            database.clone(),
            BTreeMap::from([(
                key.clone(),
                MemoryCleanupSource {
                    source_kind: "notes".into(),
                    preference_key: "notes-source-path".into(),
                    roots: BTreeMap::new(),
                },
            )]),
            next,
        )?
        .with_account_base(base.clone()),
    );
    let ingest = Arc::new(
        MemoryIngestPorts::new(
            database.clone(),
            embeddings.clone(),
            BTreeMap::from([(
                key.clone(),
                MemoryIngestSource {
                    source_kind: "notes".into(),
                    preference_key: "notes-source-path".into(),
                    roots: BTreeMap::new(),
                },
            )]),
            cleanup,
        )?
        .with_account_base(base),
    );
    let search = Arc::new(MemorySearchPorts::new(
        database.clone(),
        embeddings.clone(),
        BTreeMap::from([(key, "notes".into())]),
        ingest,
    )?);
    // The Memory module indexes the account's private note copies and its people notes folder.
    Ok(Arc::new(MemoryVaultPorts::new(
        database,
        embeddings,
        ("memory".into(), "vault-index".into()),
        private_base,
        vec!["notes/generated".into()],
        vec!["people-notes-folder".into()],
        search,
    )?))
}

// Text generation goes through the router; embeddings use the fixed endpoint when one is set.
struct SplitIntelligence {
    generator: Arc<dyn Intelligence>,
    embedder: Option<Arc<dyn Intelligence>>,
}
impl Intelligence for SplitIntelligence {
    fn generate(&self, scope: &CallScope, request: &Request) -> Result<Value> {
        self.generator.generate(scope, request)
    }
    fn embed(&self, scope: &CallScope, request: &Request) -> Result<Value> {
        match &self.embedder {
            Some(embedder) => embedder.embed(scope, request),
            None => self.generator.embed(scope, request),
        }
    }
    fn embedding_model(&self, scope: &CallScope) -> Result<(String, String)> {
        match &self.embedder {
            Some(embedder) => embedder.embedding_model(scope),
            None => self.generator.embedding_model(scope),
        }
    }
    fn transcribe(&self, scope: &CallScope, request: &Request) -> Result<Value> {
        self.generator.transcribe(scope, request)
    }
    fn chat_capabilities(&self, scope: &CallScope) -> Result<Value> {
        self.generator.chat_capabilities(scope)
    }
}

/// One preference adapter owns all fixed module bindings; stacking adapters would hide
/// inner bindings because each adapter handles every preference operation.
fn module_preferences(
    database: Database,
    notes_base: Option<PathBuf>,
    next: Arc<dyn Ports>,
) -> Result<Arc<dyn Ports>> {
    let mut bindings = weather_bindings();
    bindings.extend(wellness_bindings());
    bindings.extend([
        (
            ("sports".into(), "standings-competitions".into()),
            Binding::Json {
                key: "sports.standings_competition_keys".into(),
                shape: JsonShape::TextList {
                    max_items: 64,
                    max_len: 200,
                },
            },
        ),
        (
            ("sports".into(), "standings-last-viewed".into()),
            Binding::Json {
                key: "sports.standings_last_viewed".into(),
                shape: JsonShape::LastViewed,
            },
        ),
    ]);
    if notes_base.is_some() {
        bindings.extend([
            (
                ("people".into(), "people-folder".into()),
                Binding::Folder {
                    key: "people-notes-folder".into(),
                    roots: BTreeMap::new(),
                },
            ),
            (
                ("people".into(), "people-suggestions".into()),
                Binding::BooleanOverride {
                    key: "sourceBehaviors".into(),
                    entry: "people.notes.suggest-updates".into(),
                    default: true,
                },
            ),
        ]);
    }
    let preferences = AccountPreferencesPorts::new(database, bindings, next)?;
    Ok(Arc::new(match notes_base {
        Some(base) => preferences.with_account_base(base),
        None => preferences,
    }))
}

/// Linked-notes ports for People. Keys, resources and roots are fixed here,
/// never chosen by the guest.
fn linked_notes(
    database: Database,
    base: PathBuf,
    private_base: PathBuf,
    next: Arc<dyn Ports>,
) -> Result<Arc<dyn Ports>> {
    let folders = PreferenceFolders::new(
        database.clone(),
        BTreeMap::from([
            (
                ("people".into(), "people-notes".into()),
                PreferenceFolder {
                    preference: "people-notes-folder".into(),
                    relative_to: Some("notes-source-path".into()),
                },
            ),
            (
                ("notes".into(), "source".into()),
                PreferenceFolder {
                    preference: "notes-source-path".into(),
                    relative_to: None,
                },
            ),
        ]),
        BTreeMap::new(),
    )?
    .with_account_base(base.clone())
    .with_private_export("notes", "private-export", private_base);
    let linked: Arc<dyn Ports> = Arc::new(LinkedNotesPorts::new(Arc::new(folders), next));
    // Notes folder browse, link and status. The setting keys are fixed here.
    let settings: Arc<dyn Ports> = Arc::new(
        FolderSettingsPorts::new(
            database.clone(),
            BTreeMap::from([(
                ("notes".into(), "source".into()),
                FolderSetting {
                    path_key: "notes-source-path".into(),
                    status_key: "notes-last-sync".into(),
                    roots: BTreeMap::new(),
                },
            )]),
            linked,
        )?
        .with_account_base(base),
    );
    // The sync worker saves its outcome (counts or the failure line) as the last-sync status.
    Ok(Arc::new(FolderSyncStatusPorts::new(
        database,
        BTreeMap::from([(("notes".into(), "source".into()), "notes-last-sync".into())]),
        settings,
    )?))
}

pub struct ServerModules {
    // Stop/join before dropping the worker, application and its blocking runtimes.
    _imap_idle: Option<moss_connectors_host::imap_idle::ImapIdleManager>,
    /// Shared agent backend holder, held beside IMAP idle for P4/P7 host jobs.
    #[allow(dead_code)]
    pub agents_backend: crate::agents_backend::AgentBackendHolder,
    _worker: Worker,
    pub application: Arc<Application>,
}

pub struct ModuleSecrets {
    pub connector_key: String,
    pub ai_key: Option<String>,
    pub ai_key_id: Option<String>,
    pub ai_keys_retired: Option<String>,
    pub connector_key_id: Option<String>,
    pub connector_keys_retired: Option<String>,
    pub producer_url: String,
    pub migrations_url: Option<String>,
    pub worker_url: Option<String>,
    pub embeddings_api_key: Option<String>,
}

static MODULE_SECRETS: std::sync::OnceLock<ModuleSecrets> = std::sync::OnceLock::new();

/// Supplies the module secrets from the wrapped credential bundle at start.
pub fn set_module_secrets(secrets: ModuleSecrets) {
    let _ = MODULE_SECRETS.set(secrets);
}

/// The AI secret that opens carried credential envelopes, if the install holds one.
pub fn ai_secret() -> Option<String> {
    MODULE_SECRETS.get().and_then(|s| s.ai_key.clone())
}

/// The old app's AI key variables for `key`: its id and every retired key it still held, so
/// rows sealed before a rotation keep opening.
pub fn ai_keyring_env(key: &str) -> std::collections::HashMap<String, String> {
    // The id and retired keys belong to the imported key. A different key in the settings file
    // gets neither.
    let secrets = MODULE_SECRETS
        .get()
        .filter(|s| s.ai_key.as_deref() == Some(key));
    ai_keyring_env_from(
        key,
        secrets.and_then(|s| s.ai_key_id.as_deref()),
        secrets.and_then(|s| s.ai_keys_retired.as_deref()),
    )
}

/// Key that authenticates the compiled-code cache files. It is derived one way from the
/// connector key, so the cache folder never holds anything that opens a credential.
fn compiled_cache_key(settings_key: &str) -> Option<Secret> {
    use sha2::{Digest, Sha256};
    let key = MODULE_SECRETS
        .get()
        .map(|s| s.connector_key.as_str())
        .filter(|_| settings_key.is_empty())
        .unwrap_or(settings_key);
    // Without a connector key anyone could sign a file, so no cache is kept.
    if key.is_empty() {
        return None;
    }
    let mut hash = Sha256::new();
    hash.update(b"moss compiled code cache v1");
    hash.update(key.as_bytes());
    Some(Secret::new(format!("{:x}", hash.finalize())))
}

/// Where compiled module code is kept, and the key that signs it.
pub(crate) fn compiled_cache(data: &Path, settings_key: &str) -> Option<(PathBuf, Secret)> {
    compiled_cache_key(settings_key).map(|key| (data.join("compiled-code"), key))
}

/// The old app's connector key variables for `key`: its id and every retired key it still
/// held, so connector credentials sealed before a rotation keep opening.
pub fn connector_keyring_env(key: &str) -> std::collections::HashMap<String, String> {
    let secrets = MODULE_SECRETS.get();
    moss_network::config::connector_keyring_env(
        key,
        secrets.map(|s| s.connector_key.as_str()),
        secrets.and_then(|s| s.connector_key_id.as_deref()),
        secrets.and_then(|s| s.connector_keys_retired.as_deref()),
    )
}

/// The same variables from explicit values (the push proof reads them from an import).
pub fn ai_keyring_env_from(
    key: &str,
    id: Option<&str>,
    retired: Option<&str>,
) -> std::collections::HashMap<String, String> {
    let mut env =
        std::collections::HashMap::from([("JARVIS_AI_SECRET_KEY".to_string(), key.to_string())]);
    if let Some(id) = id.filter(|id| !id.is_empty()) {
        env.insert("JARVIS_AI_SECRET_KEY_ID".into(), id.into());
    }
    if let Some(retired) = retired.filter(|r| !r.is_empty()) {
        env.insert("JARVIS_AI_SECRET_KEYS".into(), retired.into());
    }
    env
}

pub fn read_settings(path: &Path) -> Result<Settings> {
    let mut settings: Settings = serde_json::from_slice(
        &moss_network::config::private_read(path).map_err(anyhow::Error::msg)?,
    )?;
    if let Some(secrets) = MODULE_SECRETS.get() {
        if settings.connector_key.is_empty() {
            settings.connector_key = secrets.connector_key.clone();
        }
        if settings.ai_key.is_none() {
            settings.ai_key = secrets.ai_key.clone();
        }
        if settings.producer_url.is_empty() && !secrets.producer_url.is_empty() {
            settings.producer_url = secrets.producer_url.clone();
        }
        if settings.migrations_url.is_empty() {
            if let Some(url) = &secrets.migrations_url {
                settings.migrations_url = url.clone();
            }
        }
        if settings.worker_url.is_empty() {
            if let Some(url) = &secrets.worker_url {
                settings.worker_url = url.clone();
            }
        }
        if let (Some(embeddings), Some(key)) =
            (settings.embeddings.as_mut(), &secrets.embeddings_api_key)
        {
            if embeddings.api_key.is_empty() {
                embeddings.api_key = key.clone();
            }
        }
    }
    anyhow::ensure!(
        settings.data.is_absolute(),
        "Module data needs an absolute path"
    );
    anyhow::ensure!(
        !settings.connector_key.is_empty(),
        "Module connector key is required"
    );
    if let Some(copy) = crate::trial::data_copy() {
        settings.data = copy.path(&settings.data);
        for folder in [
            &mut settings.notes_base,
            &mut settings.private_base,
            &mut settings.browser_dir,
        ] {
            *folder = folder.as_deref().map(|path| copy.path(path));
        }
        for url in [
            &mut settings.migrations_url,
            &mut settings.producer_url,
            &mut settings.worker_url,
        ] {
            *url = copy.url(url);
        }
    }
    Ok(settings)
}

fn build_mail_config(
    mail_test: Option<&TestOnlyMail>,
) -> Result<(
    moss_connectors_host::imap::MailConfig,
    moss_connectors_host::imap_idle::IdlePolicy,
)> {
    let mut policy = moss_connectors_host::imap_idle::IdlePolicy::default();
    let Some(mail) = mail_test else {
        return Ok((moss_connectors_host::imap::MailConfig::production(), policy));
    };
    anyhow::ensure!(
        cfg!(debug_assertions),
        "test_only_mail is only allowed in a debug build"
    );
    let pem = mail
        .trusted_certificate
        .as_ref()
        .map(std::fs::read_to_string)
        .transpose()?;
    let config = moss_connectors_host::imap::MailConfig::test_only_ports(
        mail.imap_port,
        mail.imap_tls,
        mail.smtp_port,
        &mail.smtp_security,
        pem.as_deref(),
    )?;
    if let Some(ms) = mail.reidle_ms {
        policy.reidle_interval = std::time::Duration::from_millis(ms);
    }
    if let Some(ms) = mail.fallback_poll_ms {
        policy.fallback_poll_interval = std::time::Duration::from_millis(ms);
    }
    if let Some(ms) = mail.no_idle_poll_ms {
        policy.no_idle_poll_interval = std::time::Duration::from_millis(ms);
    }
    if let Some(ms) = mail.reconcile_ms {
        policy.reconcile_interval = std::time::Duration::from_millis(ms);
    }
    Ok((config, policy))
}

/// Opens the serving host and its worker. Fails until the installer has recorded an owner.
pub fn open(
    path: &Path,
    database: Database,
    agents_backend: crate::agents_backend::AgentBackendHolder,
) -> Result<ServerModules> {
    let settings = read_settings(path)?;
    let worker_url = settings.worker_url.clone();
    let producer_url = settings.producer_url.clone();
    let connectors_key = settings.connector_key.clone();
    let (mail_config, idle_policy) = build_mail_config(settings.test_only_mail.as_ref())?;
    let (idle_nudge, idle_nudge_rx) = moss_connectors_host::imap_idle::ImapIdleManager::channel();
    let application = Arc::new(application_with_idle(settings, database, Some(idle_nudge))?);
    let worker = Worker::start(
        application.installer.clone(),
        Secret::new(worker_url.clone()),
    )?;
    let idle_cipher =
        moss_connectors_host::connector_cipher_from_env(&connector_keyring_env(&connectors_key))?;
    let installer = application.installer.clone();
    let producer = Arc::new(Secret::new(producer_url));
    let trigger_sync: moss_connectors_host::imap_idle::SyncTrigger =
        Arc::new(move |owner_user_id, account_id| {
            let installer = installer.clone();
            let producer = producer.clone();
            Box::pin(async move {
                let params = serde_json::json!({
                    "account-id": account_id.to_string(),
                    "cursor": 0,
                    "upserted": 0,
                    "failures": 0,
                });
                let res = tokio::task::spawn_blocking(move || {
                    installer.enqueue_module_job(
                        &producer,
                        "connectors",
                        "imap-sync",
                        owner_user_id,
                        params,
                    )
                })
                .await;
                if !matches!(res, Ok(Ok(_))) {
                    safety_core::http::log(serde_json::json!({
                        "event": "imap_idle_enqueue_failed",
                        "accountId": account_id.to_string(),
                    }));
                }
            })
        });
    let imap_idle = moss_connectors_host::imap_idle::ImapIdleManager::start(
        worker_url,
        idle_cipher,
        mail_config,
        idle_policy,
        trigger_sync,
        idle_nudge_rx,
    )?;
    Ok(ServerModules {
        _imap_idle: Some(imap_idle),
        agents_backend,
        _worker: worker,
        application,
    })
}

/// The module application without a worker, for the installer.
pub fn application(settings: Settings, database: Database) -> Result<Application> {
    application_with_idle(settings, database, None)
}

fn application_with_idle(
    settings: Settings,
    database: Database,
    idle_nudge: Option<moss_connectors_host::imap_idle::ImapIdleNudge>,
) -> Result<Application> {
    let admin_user_id = settings
        .admin_user_id
        .ok_or_else(|| anyhow::anyhow!("No module has been installed yet"))?;
    let connectors_key = settings.connector_key.clone();
    let connectors_worker_url = settings.worker_url.clone();
    let google_test_url = settings.test_only_google_token_url.clone();
    if let Some(url) = &settings.test_only_plaid_url {
        anyhow::ensure!(
            cfg!(debug_assertions),
            "test_only_plaid_url is only allowed in a debug build"
        );
        eprintln!("WARNING: test_only_plaid_url is set. Bank calls go to {url}, not to Plaid.");
        moss_module_host::network::set_test_transport(Some(Arc::new(
            moss_module_host::network::LoopbackRedirect::new(url)?,
        )));
    }
    let mail_test = settings.test_only_mail;
    let outlook = settings
        .outlook_browser
        .as_ref()
        .map(|o| {
            moss_connectors_host::outlook_scan::OutlookBinding::new(
                &o.endpoint,
                o.owner,
                &o.account,
            )
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "outlook_browser needs a plain http address on this machine and an account"
                )
            })
        })
        .transpose()?;
    let cipher = SecretCipher::connectors(&connector_keyring_env(&settings.connector_key))
        .map_err(|_| anyhow::anyhow!("Invalid module connector key"))?;
    let notes_base = settings.notes_base.clone();
    let private_base = settings
        .private_base
        .clone()
        .unwrap_or_else(|| settings.data.join("private-notes"));
    anyhow::ensure!(
        private_base.is_absolute(),
        "Private notes base needs an absolute path"
    );
    // Private copies must never sit inside, or contain, any linked notes folder.
    if let Some(base) = &notes_base {
        anyhow::ensure!(
            !private_base.starts_with(base) && !base.starts_with(&private_base),
            "Private notes base must be separate from the notes base"
        );
    }
    if let Some(base) = &notes_base {
        anyhow::ensure!(base.is_absolute(), "Notes base needs an absolute path");
    }
    let preferences_database = database.clone();
    let preferences_database_sports = database.clone();
    let calendar_database = database.clone();
    let connectors_database = database.clone();
    let meetings_database = database.clone();
    let backtrack_database = database.clone();
    let scratchpad_database = database.clone();
    let email_database = database.clone();
    let generator: Arc<dyn Intelligence> = match &settings.ai_key {
        Some(key) => crate::module_ai::intelligence(
            database.clone(),
            SecretCipher::ai(&ai_keyring_env(key))
                .map_err(|_| anyhow::anyhow!("Invalid module AI key"))?,
            Some(settings.worker_url.clone()),
        )?,
        None => Arc::new(UnconfiguredIntelligence),
    };
    // The endpoint the owner sets in the app wins. The modules file is the fallback.
    let fallback = match settings.embeddings {
        Some(e) => Some(FixedEmbeddings::new(
            e.url
                .parse()
                .map_err(|_| anyhow::anyhow!("Invalid embeddings url"))?,
            e.model,
            e.api_key,
        )),
        None => None,
    };
    let embedder: Option<Arc<dyn Intelligence>> = Some(Arc::new(
        EmbeddingsOnly::new(SettingsEmbeddings {
            settings: Arc::new(EmbeddingConfig::new(
                database.clone(),
                &connectors_key,
                &settings.data,
                fallback.is_some(),
            )?),
            fallback,
        })?
        .with_activity(Arc::new(ActivityRows {
            database: database.clone(),
        })),
    ));
    let intelligence: Arc<dyn Intelligence> = Arc::new(SplitIntelligence {
        generator,
        embedder,
    });
    let notes_intelligence = intelligence.clone();
    let memory_embeddings = Arc::new(IntelligenceEmbeddings::new(
        intelligence.clone(),
        DEFAULT_EMBEDDING_MODEL.into(),
    ));
    let memory_database = email_database.clone();
    let application = Application::open_extended_with(
        &settings.data,
        database,
        AccessContext::new(admin_user_id, "server-module-catalog"),
        Configuration {
            migrations: Secret::new(settings.migrations_url),
            producer: Secret::new(settings.producer_url),
            cipher: Arc::new(cipher),
            intelligence,
            version: "0.1.0".parse()?,
            compiled_cache: compiled_cache(&settings.data, &settings.connector_key),
            fuel_ceiling: Some(settings.fuel_ceiling.unwrap_or(DEFAULT_FUEL_CEILING)),
            browser_dir: settings.browser_dir.clone(),
        },
        |services| {
            let services = match notes_base.clone() {
                Some(base) => {
                    let services = memory(
                        preferences_database.clone(),
                        base.clone(),
                        private_base.clone(),
                        Arc::new(IntelligenceEmbeddings::new(
                            notes_intelligence,
                            DEFAULT_EMBEDDING_MODEL.into(),
                        )),
                        services,
                    )?;
                    linked_notes(preferences_database, base, private_base, services)
                }
                None => {
                    // Private export needs no linked notes folder.
                    let folders = PreferenceFolders::new(
                        preferences_database,
                        BTreeMap::new(),
                        BTreeMap::new(),
                    )?
                    .with_private_export(
                        "notes",
                        "private-export",
                        private_base,
                    );
                    Ok(Arc::new(LinkedNotesPorts::new(Arc::new(folders), services))
                        as Arc<dyn Ports>)
                }
            }?;
            let services = module_preferences(preferences_database_sports, notes_base, services)?;
            // Sports source photos: the host re-encodes pictures and keeps the private copies.
            let services = Arc::new(
                moss_sports_host::SportsPorts::new(services)
                    .with_files(&settings.data.join("modules/files"))?,
            ) as Arc<dyn Ports>;
            // Meetings answers only its own capture-preference calls, as the signed-in person.
            let authority_database = meetings_database.clone();
            let device_store =
                moss_meetings_host::device_store::DeviceStore::new(meetings_database.clone());
            let device_requests = safety_core::device_requests::DeviceRequests::shared();
            // Side notices are written into the owner's Main chat thread as that owner.
            let voice_database = meetings_database.clone();
            let notice_chat = moss_meetings_host::chat::PgMainChat::new(meetings_database.clone())?;
            let services = Arc::new(
                MeetingsPorts::new(meetings_database, services)?
                    .with_chat(Arc::new(notice_chat))
                    .with_voice_chat(Arc::new(moss_meetings_host::chat::PgVoiceChat::new(
                        voice_database,
                        Arc::new(crate::chat_voice::HostVoiceQueue::new(&crate::HOST_JOBS)),
                    )?))
                    .with_recordings(&settings.data.join("modules/files"))?
                    .with_devices(Arc::new(device_store.clone()))
                    .with_capture_authority(Arc::new(
                        moss_meetings_host::device_store::NativeAuthority::new(
                            device_store.clone(),
                            device_requests.clone(),
                        ),
                    )),
            ) as Arc<dyn Ports>;
            // Backtrack answers only its own screen-text calls, as the signed-in person. Mac uploads
            // are refused until the device link check is supplied.
            let services = Arc::new(
                BacktrackPorts::new(backtrack_database, services)?.with_links(Arc::new(
                    crate::companion_links::StoreLinks {
                        devices: device_store,
                        requests: device_requests,
                    },
                )),
            ) as Arc<dyn Ports>;
            // Scratchpad answers only its own note calls, as the signed-in person.
            let services =
                Arc::new(ScratchpadPorts::new(scratchpad_database, services)?) as Arc<dyn Ports>;
            // Calendar keeps its settings in the account's real preferences and reads the
            // account timezone. The wrapper only answers calls made by the Calendar module.
            let services =
                Arc::new(CalendarPorts::new(calendar_database, services)?) as Arc<dyn Ports>;
            // Connectors answers only its own account calls and seals secrets with the
            // connector key. Every other call passes through.
            let mut connectors =
                ConnectorsPorts::new(connectors_database, services, &connectors_key)?
                    .with_keyring(&connector_keyring_env(&connectors_key))?
                    .with_worker_url(&connectors_worker_url)?;
            if let Some(url) = &google_test_url {
                eprintln!("WARNING: test_only_google_token_url is set. Google sign-in talks to {url}, not Google.");
                connectors = connectors.with_google(
                    moss_connectors_host::google::GoogleConfig::test_only_loopback(url)?,
                );
            }
            if let Some(mail) = &mail_test {
                // Release builds never send mail logins to a stand-in server.
                anyhow::ensure!(
                    cfg!(debug_assertions),
                    "test_only_mail is only allowed in a debug build"
                );
                eprintln!("WARNING: test_only_mail is set. Mail sign-in talks to stand-in servers on this machine, not to a provider.");
                let pem = mail
                    .trusted_certificate
                    .as_ref()
                    .map(std::fs::read_to_string)
                    .transpose()?;
                connectors =
                    connectors.with_mail(moss_connectors_host::imap::MailConfig::test_only_ports(
                        mail.imap_port,
                        mail.imap_tls,
                        mail.smtp_port,
                        &mail.smtp_security,
                        pem.as_deref(),
                    )?);
            }
            connectors = connectors.with_outlook(outlook.clone());
            if let Some(nudge) = &idle_nudge {
                connectors = connectors.with_idle_nudge(nudge.clone());
            }
            let services = Arc::new(connectors) as Arc<dyn Ports>;
            // Email answers only its own cached-message and preference calls.
            let services = Arc::new(
                EmailPorts::new(email_database, services)?.with_alert_notify(Arc::new(
                    crate::chat_voice::HostEmailAlertQueue::new(&crate::HOST_JOBS),
                )),
            ) as Arc<dyn Ports>;
            // Memory answers only its own graph calls, as the signed-in person.
            Ok(Arc::new(
                MemoryPorts::new(memory_database, memory_embeddings, services)?.with_authority(
                    Arc::new(moss_meetings_host::authority::MeetingsAuthority::new(
                        authority_database,
                    )),
                ),
            ) as Arc<dyn Ports>)
        },
    )?;
    Ok(application)
}

/// The host once it is running. Empty until the installer has put a module in.
pub type Slot = Arc<std::sync::Mutex<Option<ServerModules>>>;

/// Module routes. `web` is the shell's web folder; shared screen styles and fonts come from
/// its `module-shared` folder.
pub fn routes(slot: Slot, web: PathBuf) -> Router {
    Router::new()
        .route("/api/m/{module}/{*path}", any(dispatch))
        .route("/api/companion/backtrack", any(dispatch))
        .route("/api/me/weather-location", any(dispatch))
        .route("/api/me/weather-location/{leaf}", any(dispatch))
        .route("/api/me/weather-unit", any(dispatch))
        .route("/api/news/images/{id}", any(dispatch))
        .route("/api/news/favicon/{domain}", any(dispatch))
        .route("/api/modules/navigation", get(navigation))
        .route("/api/jobs/status", get(job_status))
        .route("/api/modules/{module}/screen", get(screen))
        .route("/module-ui/{module}/{digest}/{*path}", get(ui_asset))
        .route(
            "/module-frame",
            get(|| async {
                // Only the app page may frame this one; the page frames its sandboxed screen.
                (
                    [(
                        header::CONTENT_SECURITY_POLICY,
                        "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; frame-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'self'; form-action 'none'",
                    )],
                    Html(include_str!("../../assets/module-frame.html")),
                )
            }),
        )
        .route(
            "/module-frame.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../../assets/module-frame.css"),
                )
            }),
        )
        .route(
            "/module-frame.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../../assets/module-frame.js"),
                )
            }),
        )
        .route(
            "/module-shared/host-bridge.mjs",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../../../module-ui/web/host-bridge.mjs"),
                )
            }),
        )
        .with_state(Arc::new(Api {
            slot,
            slots: Arc::new(tokio::sync::Semaphore::new(4)),
            asset_slots: Arc::new(tokio::sync::Semaphore::new(4)),
        }))
        .merge(
            // Opaque frames read these files cross-origin, so fonts need a CORS header.
            Router::new()
                .nest_service(
                    "/module-shared",
                    tower_http::services::ServeDir::new(web.join("module-shared")),
                )
                .layer(axum::middleware::map_response(
                    |mut response: Response| async move {
                        response.headers_mut().insert(
                            header::ACCESS_CONTROL_ALLOW_ORIGIN,
                            HeaderValue::from_static("*"),
                        );
                        response
                    },
                )),
        )
}

/// What a person is told while module routes have no host. The cause goes to the server log
/// only.
pub(crate) fn starting_message() -> String {
    match crate::module_bootstrap::failure() {
        Some(_) => "Default modules could not be installed. Moss will try again; the server log has the reason.".into(),
        None => "Modules are still starting; try again shortly".into(),
    }
}

pub(crate) fn host(slot: &Slot) -> Option<Arc<Application>> {
    slot.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|host| host.application.clone())
}

#[derive(Deserialize)]
struct ScreenQuery {
    path: String,
}

/// Navigation entries from installed modules for the signed-in account.
async fn navigation(
    State(api): State<Arc<Api>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let Some(application) = host(&api.slot) else {
        if crate::module_bootstrap::failure().is_some() {
            return Json(serde_json::json!({ "links": [], "failed": true })).into_response();
        }
        if crate::module_bootstrap::has_bundle() {
            return Json(serde_json::json!({ "links": [], "bootstrapping": true })).into_response();
        }
        return Json(serde_json::json!({ "links": [] })).into_response();
    };
    match tokio::task::spawn_blocking(move || application.installer.navigation(&access)).await {
        Ok(Ok(links)) => Json(serde_json::json!({ "links": links })).into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(Deserialize)]
struct JobStatusQuery {
    kind: Option<String>,
    state: Option<String>,
    limit: Option<i64>,
}

/// The signed-in account's own job runs and the job kinds this server can run. Read-only.
/// Row security limits the runs to the caller; no admin sees another account's.
async fn job_status(
    State(api): State<Arc<Api>>,
    Extension(access): Extension<AccessContext>,
    Query(query): Query<JobStatusQuery>,
) -> Response {
    use moss_module_host::job_status::{module_map, DEFAULT_LIMIT};
    let Some(application) = host(&api.slot) else {
        return crate::module_admin::say(StatusCode::SERVICE_UNAVAILABLE, &starting_message());
    };
    let answer = tokio::task::spawn_blocking(move || {
        let kinds = application.installer.job_kinds(&access)?;
        let runs = application.jobs.runs(
            &access,
            &module_map(&kinds),
            query.kind.as_deref(),
            query.state.as_deref(),
            query.limit.unwrap_or(DEFAULT_LIMIT),
        )?;
        let mut names: Vec<String> = kinds
            .iter()
            .map(|(id, name)| format!("{id}:{name}"))
            .collect();
        names.extend(
            moss_integrations_host::manifest::queue_specs()
                .into_iter()
                .map(|spec| format!("host:{}", spec.name)),
        );
        names.extend(
            moss_host_jobs::queue_specs()
                .into_iter()
                .map(|spec| format!("host:{}", spec.name)),
        );
        names.sort();
        anyhow::Ok(serde_json::json!({ "kinds": names, "runs": runs }))
    })
    .await;
    match answer {
        Ok(Ok(body)) => ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The verified screen address for a signed-in account. Refused if the module is off for it.
async fn screen(
    State(api): State<Arc<Api>>,
    Extension(access): Extension<AccessContext>,
    UrlPath(module): UrlPath<String>,
    Query(query): Query<ScreenQuery>,
) -> Response {
    let Some(application) = host(&api.slot) else {
        return crate::module_admin::say(StatusCode::SERVICE_UNAVAILABLE, &starting_message());
    };
    match tokio::task::spawn_blocking(move || {
        application.installer.screen(&access, &module, &query.path)
    })
    .await
    {
        Ok(Ok(screen)) => Json(serde_json::json!({
            "title": screen.title,
            "src": screen.src,
            "sandbox": screen.sandbox,
        }))
        .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Registry screen assets are public; local package code requires the builder's session.
/// The web origin has already been matched against the network guard's trusted origins.
async fn ui_asset(
    State(api): State<Arc<Api>>,
    access: Option<Extension<AccessContext>>,
    UrlPath((module, digest, path)): UrlPath<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(application) = host(&api.slot) else {
        return crate::module_admin::say(StatusCode::SERVICE_UNAVAILABLE, &starting_message());
    };
    let Some(authority) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let origin = format!("https://{authority}/");
    let Ok(slot) = api.asset_slots.clone().acquire_owned().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let policy = AssetPolicy::new(&origin)?;
        application.installer.ui_asset_for(
            access.as_ref().map(|a| &a.0),
            &module,
            &digest,
            &path,
            &policy,
        )
    })
    .await
    {
        Ok(Ok(asset)) => {
            let mut response =
                ([(header::CONTENT_TYPE, asset.content_type)], asset.body).into_response();
            for (name, value) in asset.headers {
                if let (Ok(name), Ok(value)) =
                    (HeaderName::try_from(name), HeaderValue::try_from(value))
                {
                    response.headers_mut().insert(name, value);
                }
            }
            response
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Tries to open the host until it works or `stop` is set, so a module installed while the
/// server runs is served without a restart. Blocking; run it off the async executor. Waiting
/// logs one fixed line; a failed first-start install logs its top-level cause and backs off. A fixture can opt into
/// private diagnostics.
pub fn load_when_ready(
    slot: Slot,
    path: PathBuf,
    database: Database,
    agents_backend: crate::agents_backend::AgentBackendHolder,
    stop: Arc<std::sync::atomic::AtomicBool>,
    instance: Option<PathBuf>,
) {
    use std::sync::atomic::Ordering;
    let diagnostics = std::env::var_os("MOSS_TEST_REFRESH_DIAGNOSTICS").is_some();
    let host = retry_until_open(
        || {
            safety_core::diag::step("modules", "startup-attempt");
            let result =
                crate::module_bootstrap::prepare(&path, database.clone(), instance.as_deref())
                    .and_then(|()| {
                        crate::module_bootstrap::set_failure(None);
                        open(&path, database.clone(), agents_backend.clone())
                    });
            match startup_outcome(&result) {
                (step, None) => safety_core::diag::step("modules", step),
                (step, Some(reason)) => safety_core::diag::fail("modules", step, reason),
            }
            if diagnostics {
                match &result {
                    Err(error) if !error.is::<crate::module_bootstrap::AwaitingOwner>() => {
                        eprintln!("Module startup failed: {error:#}");
                    }
                    _ => {}
                }
            }
            result
        },
        |delay| {
            let mut left = delay;
            let step = std::time::Duration::from_millis(200);
            while !left.is_zero() {
                if stop.load(Ordering::Relaxed) {
                    return false;
                }
                let now = left.min(step);
                std::thread::sleep(now);
                left -= now;
            }
            !stop.load(Ordering::Relaxed)
        },
        |line| eprintln!("{line}"),
    );
    if let Some(host) = host {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(host);
        eprintln!("moss-server: module host is running");
    }
}

/// The diagnostics step and failure reason for one start attempt. Waiting for the owner account
/// is the normal state of a new server, so it is not reported as a failure.
fn startup_outcome<T>(result: &Result<T>) -> (&'static str, Option<&'static str>) {
    match result {
        Ok(_) => ("startup-succeeded", None),
        Err(error) if error.is::<crate::module_bootstrap::AwaitingOwner>() => {
            ("startup-waiting-for-owner", None)
        }
        Err(error) if error.is::<crate::module_bootstrap::InstallFailed>() => (
            "startup-failed",
            Some("the first-start install failed; the server log names the cause"),
        ),
        Err(_) => (
            "startup-failed",
            Some("the module host could not be prepared or opened"),
        ),
    }
}

/// Attempts `attempt` until it succeeds. Waiting for the owner or a manual install polls every
/// two seconds. A failed first-start install logs its cause once per attempt, is recorded for
/// the screens, and backs off between attempts. `wait` returns false to stop.
fn retry_until_open<T>(
    mut attempt: impl FnMut() -> Result<T>,
    mut wait: impl FnMut(std::time::Duration) -> bool,
    mut log: impl FnMut(&str),
) -> Option<T> {
    let (mut said, mut failures) = (false, 0u32);
    loop {
        let delay = match attempt() {
            Ok(host) => {
                crate::module_bootstrap::set_failure(None);
                return Some(host);
            }
            Err(error) => match error.downcast_ref::<crate::module_bootstrap::InstallFailed>() {
                Some(failed) => {
                    failures += 1;
                    let delay = crate::module_bootstrap::retry_delay(failures);
                    crate::module_bootstrap::set_failure(Some(failed.to_string()));
                    log(&format!(
                        "moss-server: default module install failed (attempt {failures}): {failed}; trying again in {} s",
                        delay.as_secs()
                    ));
                    delay
                }
                None => {
                    if !std::mem::replace(&mut said, true) {
                        log("moss-server: waiting for owner setup or module installation");
                    }
                    std::time::Duration::from_secs(2)
                }
            },
        };
        if !wait(delay) {
            return None;
        }
    }
}

struct Api {
    slot: Slot,
    slots: Arc<tokio::sync::Semaphore>,
    /// Bounds concurrent public file reads. Each one verifies the whole package, so waiters
    /// queue here instead of running together.
    asset_slots: Arc<tokio::sync::Semaphore>,
}

/// How long a request waits for a free slot. One screen can ask for more at once than there are
/// slots, so a short queue keeps its sections and pictures from failing.
const SLOT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

async fn turn(
    slots: &Arc<tokio::sync::Semaphore>,
    wait: std::time::Duration,
) -> Option<tokio::sync::OwnedSemaphorePermit> {
    tokio::time::timeout(wait, slots.clone().acquire_owned())
        .await
        .ok()?
        .ok()
}

async fn dispatch(
    State(api): State<Arc<Api>>,
    Extension(access): Extension<AccessContext>,
    peer: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // The directly connected address only. Forwarding headers are never trusted.
    let client = peer.map(|Extension(axum::extract::ConnectInfo(addr))| addr.ip());
    let Some(application) = api
        .slot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|host| host.application.clone())
    else {
        return crate::module_admin::say(StatusCode::SERVICE_UNAVAILABLE, &starting_message());
    };
    let Some(slot) = turn(&api.slots, SLOT_WAIT).await else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    // A binary body never enters the module. It is staged under a fresh request id and the route
    // receives only its size and hash.
    let binary = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/octet-stream"));
    let (access, staged, body) = if binary {
        let id = format!(
            "{}{}",
            moss_module_host::staged::PREFIX,
            uuid::Uuid::new_v4()
        );
        let (guard, json) = moss_module_host::staged::stage_body(&id, body.to_vec());
        (
            AccessContext::new(access.actor_user_id(), id),
            Some(guard),
            json,
        )
    } else {
        let Ok(text) = std::str::from_utf8(&body) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        (
            access,
            None,
            if text.is_empty() { "null" } else { text }.to_owned(),
        )
    };
    let target = alias(uri.path_and_query().map(|p| p.as_str()).unwrap_or("/"));
    match tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let _staged = staged;
        application.dispatch_extended_from(access, method.as_str(), &target, &body, client)
    })
    .await
    {
        Ok(Ok(output)) => module_response(&output),
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// Old Settings paths for the weather place and unit, and the old News picture and icon paths,
/// served by the packages for the support window. Every other path passes through unchanged.
fn alias(target: &str) -> String {
    for (old, new) in [
        ("/api/companion/backtrack", "/api/m/backtrack/ingest"),
        ("/api/me/weather-location", "/api/m/weather/location"),
        ("/api/me/weather-unit", "/api/m/weather/unit"),
        ("/api/news/images/", "/api/m/news/images/"),
        ("/api/news/favicon/", "/api/m/news/favicon/"),
    ] {
        if let Some(rest) = target.strip_prefix(old) {
            if rest.is_empty() || rest.starts_with(['/', '?']) || old.ends_with('/') {
                return format!("{new}{rest}");
            }
        }
    }
    target.to_owned()
}

fn module_response(output: &str) -> Response {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Picture {
        content_type: String,
        base64: String,
        max_age: u32,
    }
    #[derive(Deserialize)]
    struct Reply {
        status: u16,
        body: Value,
        image: Option<Picture>,
    }
    match serde_json::from_str::<Reply>(output) {
        Ok(Reply {
            status: 200,
            image: Some(picture),
            ..
        }) => {
            // A package cannot choose the type or the cache time freely, and a body that does not
            // match its declared type is never sent.
            let Some(bytes) =
                moss_module_host::route_image::decode(&picture.content_type, &picture.base64)
            else {
                return StatusCode::BAD_GATEWAY.into_response();
            };
            let max_age = picture
                .max_age
                .min(moss_module_host::route_image::MAX_AGE_LIMIT);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, picture.content_type),
                    (header::CACHE_CONTROL, format!("private, max-age={max_age}")),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
                ],
                bytes,
            )
                .into_response()
        }
        Ok(Reply { image: Some(_), .. }) => StatusCode::BAD_GATEWAY.into_response(),
        Ok(reply) if (200..600).contains(&reply.status) => (
            StatusCode::from_u16(reply.status).unwrap(),
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            reply.body.to_string(),
        )
            .into_response(),
        _ => StatusCode::BAD_GATEWAY.into_response(),
    }
}

/// Model access for background jobs, built from the same settings the module host reads.
/// Absent when the install has no AI key, so the model jobs fail without calling anything.
pub fn job_model(
    database: Database,
    settings: &Settings,
) -> Result<Option<Arc<dyn moss_host_jobs::model_jobs::ModelPort>>> {
    let Some(key) = &settings.ai_key else {
        return Ok(None);
    };
    let fallback = match &settings.embeddings {
        Some(e) => Some(FixedEmbeddings::new(
            e.url
                .parse()
                .map_err(|_| anyhow::anyhow!("Invalid embeddings url"))?,
            e.model.clone(),
            e.api_key.clone(),
        )),
        None => None,
    };
    let embeddings = SettingsEmbeddings {
        settings: Arc::new(EmbeddingConfig::new(
            database.clone(),
            &settings.connector_key,
            &settings.data,
            fallback.is_some(),
        )?),
        fallback,
    };
    crate::module_ai::job_model(
        database,
        SecretCipher::ai(&ai_keyring_env(key))
            .map_err(|_| anyhow::anyhow!("Invalid module AI key"))?,
        embeddings,
        Some(settings.worker_url.clone()),
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    /// A bundle missing a dependency fails the same way every time. Over a virtual hour the
    /// loader must try a handful of times and say why, not once every two seconds.
    #[test]
    fn a_failed_first_start_install_logs_its_cause_and_backs_off() {
        use std::time::Duration;
        let (mut attempts, mut waited, mut lines) = (0u32, Duration::ZERO, Vec::<String>::new());
        let hour = Duration::from_secs(3600);
        let host = super::retry_until_open(
            || -> anyhow::Result<()> {
                attempts += 1;
                Err(crate::module_bootstrap::InstallFailed(
                    "Default bundle dependencies are missing, incompatible or cyclic".into(),
                )
                .into())
            },
            |delay| {
                waited += delay;
                waited < hour
            },
            |line| lines.push(line.to_owned()),
        );
        assert!(host.is_none());
        assert!(
            attempts <= 10,
            "retry storm: {attempts} attempts in an hour"
        );
        assert!(attempts >= 2);
        assert_eq!(lines.len() as u32, attempts);
        assert!(lines[0].contains("Default bundle dependencies are missing"));
        assert!(lines[0].contains("attempt 1"));
        assert!(crate::module_bootstrap::failure().is_some());
        // A later success clears the recorded failure.
        let mut first = true;
        super::retry_until_open(
            || {
                if std::mem::take(&mut first) {
                    Err(crate::module_bootstrap::InstallFailed("x".into()).into())
                } else {
                    Ok(())
                }
            },
            |_| true,
            |_| {},
        );
        assert_eq!(crate::module_bootstrap::failure(), None);
    }

    #[test]
    fn waiting_for_the_owner_stays_quiet_and_polls_quickly() {
        let (mut waits, mut lines) = (Vec::new(), 0);
        super::retry_until_open(
            || -> anyhow::Result<()> { Err(crate::module_bootstrap::AwaitingOwner.into()) },
            |delay| {
                waits.push(delay);
                waits.len() < 5
            },
            |_| lines += 1,
        );
        assert_eq!(lines, 1);
        assert!(waits.iter().all(|d| d.as_secs() == 2));
    }

    #[test]
    fn waiting_for_the_owner_is_not_logged_as_a_failed_start() {
        let waiting: anyhow::Result<()> = Err(crate::module_bootstrap::AwaitingOwner.into());
        assert_eq!(
            super::startup_outcome(&waiting),
            ("startup-waiting-for-owner", None)
        );
        let failed: anyhow::Result<()> =
            Err(crate::module_bootstrap::InstallFailed("x".into()).into());
        assert_eq!(super::startup_outcome(&failed).0, "startup-failed");
        let broken: anyhow::Result<()> = Err(anyhow::anyhow!("Cannot open the host"));
        assert_eq!(super::startup_outcome(&broken).0, "startup-failed");
        assert_eq!(super::startup_outcome(&Ok(())), ("startup-succeeded", None));
    }

    #[test]
    fn the_compiled_cache_key_is_long_enough_and_follows_the_connector_key() {
        let a = super::compiled_cache_key("one-connector-key").unwrap();
        let b = super::compiled_cache_key("another-connector-key").unwrap();
        assert!(super::compiled_cache_key("").is_none() || super::MODULE_SECRETS.get().is_some());
        assert!(a.expose_secret().len() >= 32);
        assert_ne!(a.expose_secret(), b.expose_secret());
        assert!(!a.expose_secret().contains("one-connector-key"));
    }

    #[test]
    fn old_weather_paths_reach_the_weather_package() {
        for (old, new) in [
            ("/api/me/weather-location", "/api/m/weather/location"),
            (
                "/api/me/weather-location/search?query=a",
                "/api/m/weather/location/search?query=a",
            ),
            (
                "/api/me/weather-location/reverse?lat=1&lon=2",
                "/api/m/weather/location/reverse?lat=1&lon=2",
            ),
            ("/api/me/weather-unit", "/api/m/weather/unit"),
            ("/api/me/weather-unitx", "/api/me/weather-unitx"),
            ("/api/m/news/feed", "/api/m/news/feed"),
        ] {
            assert_eq!(super::alias(old), new);
        }
    }
    use super::*;

    #[test]
    fn guest_status_is_preserved_and_invalid_envelopes_fail_closed() {
        assert_eq!(
            module_response(r#"{"status":409,"body":{"error":"conflict"}}"#).status(),
            StatusCode::CONFLICT
        );
        assert_eq!(
            module_response(r#"{"status":200,"body":{}}"#).headers()[header::CACHE_CONTROL],
            "no-store"
        );
        assert_eq!(
            module_response(r#"{"posted":true}"#).status(),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(
            module_response(r#"{"status":101,"body":null}"#).status(),
            StatusCode::BAD_GATEWAY
        );
    }

    #[test]
    fn a_route_picture_is_sent_as_the_body_with_safe_headers() {
        // "GIF89a" then two bytes.
        let reply = r#"{"status":200,"body":null,"image":{"contentType":"image/gif","base64":"R0lGODlhAAA=","maxAge":999999}}"#;
        let response = module_response(reply);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        // The browser cache time is clamped to a day.
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, max-age=86400"
        );
    }

    #[test]
    fn a_route_picture_that_breaks_the_rules_is_refused() {
        let wrong_type = r#"{"status":200,"body":null,"image":{"contentType":"text/html","base64":"R0lGODlhAAA=","maxAge":60}}"#;
        let not_matching = r#"{"status":200,"body":null,"image":{"contentType":"image/png","base64":"R0lGODlhAAA=","maxAge":60}}"#;
        let error_status = r#"{"status":404,"body":null,"image":{"contentType":"image/gif","base64":"R0lGODlhAAA=","maxAge":60}}"#;
        for reply in [wrong_type, not_matching, error_status] {
            assert_eq!(module_response(reply).status(), StatusCode::BAD_GATEWAY);
        }
    }

    #[test]
    fn old_news_picture_paths_reach_the_news_package() {
        assert_eq!(alias("/api/news/images/abc"), "/api/m/news/images/abc");
        assert_eq!(
            alias("/api/news/favicon/bbc.com"),
            "/api/m/news/favicon/bbc.com"
        );
        assert_eq!(alias("/api/news/overview"), "/api/news/overview");
    }

    /// Every place the app builds a connector cipher must read the carried key id and retired
    /// keys. Building the connected-accounts host needs a live database, so this checks that
    /// each production call site still goes through the keyring lookup.
    #[test]
    fn every_connector_cipher_is_built_from_the_keyring() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for (file, needle) in [
            ("modules.rs", ".with_keyring(&connector_keyring_env("),
            (
                "modules.rs",
                "SecretCipher::connectors(&connector_keyring_env(",
            ),
            (
                "module_bootstrap.rs",
                "SecretCipher::connectors(&crate::modules::connector_keyring_env(",
            ),
            (
                "module_embedding.rs",
                "SecretCipher::connectors(&crate::modules::connector_keyring_env(",
            ),
        ] {
            let source = std::fs::read_to_string(dir.join(file)).unwrap();
            assert!(
                source.contains(needle),
                "{file} no longer builds its connector cipher from the keyring"
            );
        }
    }

    /// Run only by the connector proof. It holds a connector credential sealed by the old app's
    /// own code before a key rotation, and the old app's credential bundle after it. The keys
    /// come through the real import step, the real credential reader and the same key lookup
    /// the server uses for connector credentials.
    #[test]
    #[ignore]
    fn phase8_connector_credential_sealed_before_a_rotation_opens() {
        let fixture: serde_json::Value = serde_json::from_slice(
            &std::fs::read(std::env::var("PHASE8_CONNECTOR_FIXTURE").unwrap()).unwrap(),
        )
        .unwrap();
        let bundle = if std::env::var("PHASE8_CONNECTOR_CONTROL").is_ok() {
            "bundleWithoutRetired"
        } else {
            "bundle"
        };
        let mut payload = moss_backup::import::native_credentials(&fixture[bundle]).unwrap();
        payload["app_url"] = serde_json::json!("unused");
        let secrets =
            moss_network::config::module_secrets_from_plain(&serde_json::to_vec(&payload).unwrap())
                .unwrap();
        let key = secrets.connector_key.clone();
        set_module_secrets(ModuleSecrets {
            connector_key: secrets.connector_key,
            ai_key: secrets.ai_key,
            ai_key_id: secrets.ai_key_id,
            ai_keys_retired: secrets.ai_keys_retired,
            connector_key_id: secrets.connector_key_id,
            connector_keys_retired: secrets.connector_keys_retired,
            producer_url: secrets.producer_url,
            migrations_url: secrets.migrations_url,
            worker_url: secrets.worker_url,
            embeddings_api_key: secrets.embeddings_api_key,
        });
        // The cipher the connected-accounts host builds from these variables.
        let cipher =
            moss_connectors_host::connector_cipher_from_env(&connector_keyring_env(&key)).unwrap();
        let opened = cipher
            .parse_envelope(&fixture["sealed"])
            .and_then(|envelope| cipher.decrypt_json(&envelope));
        let ok = opened.as_ref().is_ok_and(|o| {
            o.value.get("refreshToken").and_then(|v| v.as_str()) == Some("sentinel-refresh-token")
        });
        println!("PHASE8 connector opened={ok}");
        assert!(ok, "the connector credential did not open");
    }

    #[tokio::test]
    async fn a_request_waits_for_a_free_slot_and_gives_up_after_the_limit() {
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let short = std::time::Duration::from_millis(30);
        let held = turn(&slots, short).await.expect("the first slot is free");
        assert!(turn(&slots, short).await.is_none());
        let waiting = {
            let slots = slots.clone();
            tokio::spawn(async move { turn(&slots, std::time::Duration::from_secs(5)).await })
        };
        drop(held);
        assert!(waiting.await.unwrap().is_some());
    }
}
