//! Offline first-start assembly. The server waits for the real owner signup, then runs the
//! existing signed bundle and Postgres lifecycle before starting any module workers.
use anyhow::{Context, Result};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
};
use std::path::Path;

mod compiled {
    include!(concat!(env!("OUT_DIR"), "/compiled_bundle.rs"));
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
            ).await?.context("Create the owner account first")?;
            let owner: uuid::Uuid = row.get::<_, String>(0).parse()?;
            cx.commit().await.map_err(|_| anyhow::anyhow!("Cannot finish the owner lookup"))?;
            Ok::<_, anyhow::Error>(owner)
        })?;
        crate::module_install::record_owner(path, owner)?;
        settings.admin_user_id = Some(owner);
    }
    let bundle = compiled::release();
    if bundle.packages.is_empty() {
        return Ok(()); // Existing non-native developer and explicitly configured hosts.
    }
    let url = match std::env::var(crate::module_install::INSTALL_URL_VARIABLE) {
        Ok(url) => url,
        Err(_) => crate::module_admin::elevated_url(instance).map_err(anyhow::Error::msg)?,
    };
    runtime.block_on(crate::module_install::prepare_host_schema(&url))?;
    let owner = settings.admin_user_id.context("Missing module owner")?;
    settings.migrations_url = url.clone();
    let application = crate::modules::application(settings, database)?;
    bundle.bootstrap_once(
        &application.installer,
        &AccessContext::new(owner, "native-bundle-bootstrap"),
    )?;
    runtime.block_on(crate::module_install::ensure_device_sql(&url))?;
    Ok(())
}
