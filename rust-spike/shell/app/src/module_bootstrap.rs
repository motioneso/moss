//! Offline first-start assembly. The server waits for the real owner signup, then runs the
//! existing signed bundle and Postgres lifecycle before starting any module workers.
use anyhow::{Context, Result};
use moss_module_host::{postgres::PostgresCatalog, store::CatalogStore};
use safety_core::secret::SecretCipher;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
};
use std::{path::Path, sync::Arc};

mod compiled {
    include!(concat!(env!("OUT_DIR"), "/compiled_bundle.rs"));
}

/// The release-compiled bundle. Empty on developer builds.
pub(crate) fn release() -> moss_module_host::bundle::Bundle<'static> {
    compiled::release()
}

/// The first-start install ran and failed. The text is the top-level message only and goes to
/// the server log. It is never sent to a browser.
#[derive(Debug)]
pub struct InstallFailed(pub String);

impl std::fmt::Display for InstallFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for InstallFailed {}

/// No owner account exists yet, so the first-start install has not begun. Not a failure.
#[derive(Debug)]
pub struct AwaitingOwner;

impl std::fmt::Display for AwaitingOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Create the owner account first")
    }
}
impl std::error::Error for AwaitingOwner {}

static FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The reason the default install last failed, until a later attempt succeeds.
pub fn failure() -> Option<String> {
    FAILURE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn set_failure(reason: Option<String>) {
    *FAILURE.lock().unwrap_or_else(|e| e.into_inner()) = reason;
}

/// Wait before retrying a failed install. The bundle is compiled in, so an identical retry
/// fails identically; the delay doubles from 30 s up to 10 min.
pub(crate) fn retry_delay(failures: u32) -> std::time::Duration {
    let seconds = 30u64.saturating_mul(1u64 << failures.saturating_sub(1).min(5));
    std::time::Duration::from_secs(seconds.min(600))
}

pub fn has_bundle() -> bool {
    !compiled::release().packages.is_empty()
}

/// Called only from the blocking module loader. No guest or browser supplies bundle trust.
pub fn prepare(path: &Path, database: Database, instance: Option<&Path>) -> Result<()> {
    let instance = instance
        .or_else(|| path.parent())
        .context("Missing instance folder")?;
    let lock = crate::module_operation::lock_file(&instance.join("module-install.lock"))?;
    lock.lock()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let mut settings = crate::modules::read_settings(path)?;
    if settings.admin_user_id.is_none() {
        let owner = runtime.block_on(async {
            let access = AccessContext::new(uuid::Uuid::nil(), "module-bootstrap-owner");
            let cx = DataContext::open(&database, &access).await.map_err(|_| anyhow::anyhow!("Cannot read the instance owner"))?;
            let row = cx.db().query_opt(
                "SELECT id::text FROM app.list_all_users() WHERE is_bootstrap_owner AND is_instance_admin AND status = 'active'",
                &[],
            ).await?.ok_or(AwaitingOwner)?;
            let owner: uuid::Uuid = row.get::<_, String>(0).parse()?;
            cx.commit().await.map_err(|_| anyhow::anyhow!("Cannot finish the owner lookup"))?;
            Ok::<_, anyhow::Error>(owner)
        })?;
        crate::module_install::record_owner(path, owner)?;
        settings.admin_user_id = Some(owner);
    }
    let done = (move || -> Result<()> {
        let bundle = compiled::release();
        if bundle.packages.is_empty() {
            return Ok(()); // Existing non-native developer and explicitly configured hosts.
        }
        let owner = settings.admin_user_id.context("Missing module owner")?;
        let access = AccessContext::new(owner, "native-bundle-bootstrap");
        let cipher = SecretCipher::connectors(&crate::modules::connector_keyring_env(
            &settings.connector_key,
        ))
        .map_err(|_| anyhow::anyhow!("Invalid module connector key"))?;
        let catalog =
            PostgresCatalog::new(database.clone(), access.clone())?.with_cipher(Arc::new(cipher));
        // A moved install lists the modules its old app had active.
        let moved = moss_network::instance::moved_modules(instance);
        let mut upgrade_only = false;
        match catalog.load() {
            Ok(state)
                if moved.is_empty()
                    && (state.bundled_bootstrap_complete || !state.registries.is_empty()) =>
            {
                if !bundle.has_upgrades(&state) {
                    return Ok(());
                }
                upgrade_only = true;
            }
            Ok(_) => {}
            Err(error)
                if error
                    .downcast_ref::<tokio_postgres::Error>()
                    .and_then(|error| error.code())
                    == Some(&tokio_postgres::error::SqlState::UNDEFINED_TABLE) => {}
            Err(error) => return Err(error),
        }
        let rest = (|| -> Result<()> {
            // Only incomplete first setup requests the supervisor's installer login. It is held in
            // this call's lifecycle configuration; the stored module settings keep their normal role.
            let url = match std::env::var(crate::module_install::INSTALL_URL_VARIABLE) {
                Ok(url) => url,
                Err(_) => {
                    crate::module_admin::elevated_url(instance).map_err(anyhow::Error::msg)?
                }
            };
            runtime
                .block_on(crate::module_install::prepare_host_schema(&url))
                .map_err(|_| InstallFailed("The module database could not be prepared".into()))?;
            runtime
                .block_on(crate::module_install::ensure_device_sql(&url))
                .map_err(|_| InstallFailed("The module database could not be prepared".into()))?;
            settings.migrations_url = url.clone();
            let application = crate::modules::application(settings, database)?;
            bundle
                .bootstrap_once(&application.installer, &access)
                .map_err(|error| InstallFailed(error.to_string()))?;
            if !moved.is_empty() && bundle.packages.is_empty() {
                eprintln!(
                    "Moved modules wait for a build that carries the shipped modules: {moved:?}"
                );
            } else if !moved.is_empty() {
                let installed = bundle
                    .install_optional(&application.installer, &access, &moved)
                    .map_err(|error| InstallFailed(error.to_string()))?;
                let missing: Vec<&String> = moved
                    .iter()
                    .filter(|id| bundle.is_optional(id) && !installed.contains(id))
                    .collect();
                if !missing.is_empty() {
                    eprintln!(
                        "Moved modules not newly installed from the shipped copy: {missing:?}"
                    );
                }
                moss_network::instance::clear_moved_modules(instance);
            }
            // A newer bundled copy replaces an installed first-party module. This never fails
            // the start: a module that cannot upgrade keeps its old version.
            bundle.upgrade_installed(&application.installer, &access);
            Ok(())
        })();
        // With only upgrades pending, a preparation failure leaves the installed modules running.
        match rest {
            Err(_) if upgrade_only => {
                eprintln!("Module upgrades from the app were skipped; modules start as installed");
                Ok(())
            }
            other => other,
        }
    })();
    // The owner exists from here on, so any failure is an install failure that logs and backs off.
    done.map_err(|error| match error.downcast::<InstallFailed>() {
        Ok(failed) => failed.into(),
        Err(other) => InstallFailed(other.to_string()).into(),
    })
}
