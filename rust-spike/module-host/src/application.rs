//! Host assembly for the authenticated server and worker. The server creates AccessContext
//! from its session before dispatch; request bodies never supply an actor or a connection.
use crate::{
    ai::Intelligence,
    database::DatabasePorts,
    jobs::JobPorts,
    local::LocalPorts,
    migrations::PostgresLifecycle,
    postgres::PostgresCatalog,
    runtime::{Host, Limits},
    services::ServicePorts,
    sql::LegacyInventory,
    store::Installer,
};
use access_context::AccessContext;
use anyhow::{ensure, Context, Result};
use safety_core::{
    db::Database,
    secret::{Secret, SecretCipher},
};
use std::{path::Path, sync::Arc};
pub struct Configuration {
    pub migrations: Secret,
    pub producer: Secret,
    pub cipher: Arc<SecretCipher>,
    pub intelligence: Arc<dyn Intelligence>,
    pub version: semver::Version,
    pub compiled_cache: Option<(std::path::PathBuf, Secret)>,
    /// Host-wide cap on manifest fuel requests. `None` keeps the default budget.
    pub fuel_ceiling: Option<u64>,
    /// Folder holding the pinned browser. `None` leaves the browser port off, so it answers
    /// `unsupported`.
    pub browser_dir: Option<std::path::PathBuf>,
}
pub struct Application {
    pub installer: Arc<Installer>,
    pub services: Arc<ServicePorts>,
    pub jobs: Arc<JobPorts>,
}
impl Application {
    /// Database schema setup belongs to the host's migration bootstrap. Open performs crash
    /// recovery, applied-hash audits and snapshot expiry before returning a serving host.
    pub fn open(
        data: &Path,
        database: Database,
        admin: AccessContext,
        config: Configuration,
    ) -> Result<Self> {
        let catalog_cipher = config.cipher.clone();
        let local = Arc::new(LocalPorts::new(data)?);
        let sql = Arc::new(DatabasePorts::new(database.clone(), local)?);
        let jobs = Arc::new(JobPorts::new(config.producer, database.clone(), sql)?);
        let mut services =
            ServicePorts::new(data, config.cipher, config.intelligence, jobs.clone())?;
        if let Some(dir) = config.browser_dir {
            services = services.with_browser(dir);
        }
        services = services.with_feedback(Arc::new(crate::feedback_port::PostgresFeedback::new(
            database.clone(),
        )?));
        services = services.with_approvals(Arc::new(crate::approval_port::PostgresApprovals::new(
            database.clone(),
        )?));
        if let Some(transport) = crate::network::test_transport() {
            services = services.with_network(transport);
        }
        let services = Arc::new(services);
        let lifecycle = Arc::new(
            PostgresLifecycle::new(config.migrations, database.clone(), data)?
                .with_cipher(catalog_cipher.clone()),
        );
        let catalog = Arc::new(PostgresCatalog::new(database, admin)?.with_cipher(catalog_cipher));
        let limits = Limits {
            fuel_ceiling: config
                .fuel_ceiling
                .map_or(Limits::default().fuel, |c| c.max(Limits::default().fuel)),
            ..Limits::default()
        };
        let host = match config.compiled_cache {
            Some((path, key)) => Host::cached(limits, &path, key)?,
            None => Host::new(limits)?,
        };
        let installer = Arc::new(Installer::new(
            data,
            catalog,
            lifecycle,
            host,
            services.clone(),
            config.version,
            LegacyInventory::default(),
        )?);
        services.bind(&installer);
        Ok(Self {
            installer,
            services,
            jobs,
        })
    }
    pub fn dispatch(
        &self,
        access: AccessContext,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<String> {
        self.installer.dispatch(access, method, path, body)
    }
}
impl Installer {
    pub fn set_enabled(&self, access: &AccessContext, id: &str, enabled: bool) -> Result<()> {
        let _fence = self
            .fence
            .write()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(true)?;
        let state = self.catalog.load()?;
        let module = state.installed.get(id).context("Module is not installed")?;
        ensure!(
            module.visible_to(access),
            "Module is unavailable for this account"
        );
        ensure!(
            module.manifest.accounts.supports_user_disable,
            "This module must stay enabled"
        );
        self.lifecycle.set_account_enabled(id, access, enabled)?;
        // An account that turns the module off loses its waiting jobs, so they cannot run on
        // switching back on.
        if !enabled {
            self.lifecycle
                .cancel_waiting_jobs(id, Some(access.actor_user_id()))?;
        }
        Ok(())
    }
    /// Call only from a signed-in server route, with the host's authenticated AccessContext.
    pub fn dispatch(
        &self,
        access: AccessContext,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<String> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let (id, route) = path
            .strip_prefix("/api/m/")
            .and_then(|s| s.split_once('/'))
            .context("Unknown module route")?;
        let route = format!("/{route}");
        let state = self.catalog.load()?;
        let module = state.installed.get(id).context("Module is not installed")?;
        ensure!(
            module
                .manifest
                .routes
                .iter()
                .any(|r| r.sign_in && r.method == method && r.path == route),
            "Route is not declared"
        );
        let body: serde_json::Value = serde_json::from_str(body)?;
        self.call_unfenced(
            id,
            access,
            "route",
            &serde_json::json!({"method":method,"path":route,"body":body}).to_string(),
        )
    }
}
