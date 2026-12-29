//! `moss-server install-module`: puts signed modules from a registry into an instance, with no
//! hand-made setup. It prepares the module tables, records the instance owner in the instance's
//! module settings and installs. A server running on the instance picks the result up by itself.
use crate::modules;
use anyhow::{bail, Context, Result};
use moss_module_host::registry::{Artifact, Source};
use moss_network::config::{private_read, private_write};
use safety_core::{
    access::AccessContext,
    db::{Database, RuntimeRole},
};
use std::path::PathBuf;

/// Environment variable carrying the elevated database URL for one install run.
pub const INSTALL_URL_VARIABLE: &str = "MOSS_INSTALL_DATABASE_URL";

/// Preserve the stored settings (including stripped custody fields) while recording the owner.
/// The caller holds the instance installer lock.
pub(crate) fn record_owner(file: &std::path::Path, owner: uuid::Uuid) -> Result<()> {
    let mut stored: serde_json::Value =
        serde_json::from_slice(&private_read(file).map_err(anyhow::Error::msg)?)?;
    stored["admin_user_id"] = serde_json::json!(owner);
    private_write(file, stored.to_string().as_bytes()).map_err(anyhow::Error::msg)
}

const USAGE: &str = "usage: moss-server install-module --instance DIR --registry-id ID \
(--registry-folder DIR | --registry-url URL) --root-key KEY --first-party-key KEY \
[--approve [--version V]| --list | --plan] [MODULE...]
  --list   prints the registry's modules as JSON and installs nothing
  --plan   prints what each MODULE would ask permission for as JSON and installs nothing";

struct Args {
    instance: PathBuf,
    registry_id: String,
    source: Source,
    root_key: String,
    first_party_key: String,
    approve: bool,
    version: Option<String>,
    actor: Option<uuid::Uuid>,
    operation: Option<String>,
    mode: Mode,
    skipped_digest: Option<String>,
    modules: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Install,
    List,
    CachedList,
    Refresh,
    Export,
    RemoveRegistry,
    Plan,
    Skip,
    Pin,
    Bundled,
}

fn parse(raw: Vec<String>) -> Result<Args> {
    let (mut instance, mut id, mut source, mut root, mut first) = (None, None, None, None, None);
    let (mut approve, mut modules, mut mode) = (false, vec![], Mode::Install);
    let mut skipped_digest = None;
    let mut version = None;
    let mut actor = None;
    let mut operation = None;
    let mut bundled = false;
    let mut raw = raw.into_iter();
    while let Some(flag) = raw.next() {
        if flag == "--bundled" {
            bundled = true;
            mode = Mode::Bundled;
        } else if flag == "--approve" {
            approve = true;
        } else if flag == "--unpin" {
            mode = Mode::Pin;
            version = None;
        } else if flag == "--remove-registry" {
            mode = Mode::RemoveRegistry;
        } else if flag == "--export-list" {
            mode = Mode::Export;
        } else if flag == "--refresh-policy" {
            mode = Mode::Refresh;
        } else if flag == "--cached-list" {
            mode = Mode::CachedList;
        } else if flag == "--list" {
            mode = Mode::List;
        } else if flag == "--plan" {
            mode = Mode::Plan;
        } else if let Some(name) = flag.strip_prefix("--") {
            let value = raw
                .next()
                .with_context(|| format!("{flag} needs a value"))?;
            match name {
                "instance" => instance = Some(PathBuf::from(value)),
                "registry-id" => id = Some(value),
                "registry-folder" => source = Some(Source::Folder(value.into())),
                "registry-url" => {
                    source = Some(Source::Https {
                        base: value.parse().context("Invalid registry address")?,
                        allow_private: false,
                        certificate_pem: None,
                    })
                }
                "root-key" => root = Some(value),
                "first-party-key" => first = Some(value),
                "version" => version = Some(value),
                "skip-digest" => {
                    mode = Mode::Skip;
                    skipped_digest = Some(value);
                }
                "pin-version" => {
                    mode = Mode::Pin;
                    version = Some(value);
                }
                "actor" => actor = Some(value.parse().context("Invalid actor")?),
                "operation" => operation = Some(value),
                _ => bail!("unknown option {flag}\n{USAGE}"),
            }
        } else {
            modules.push(flag);
        }
    }
    let need = |what: &str| anyhow::anyhow!("missing {what}\n{USAGE}");
    if bundled {
        // A cached install names no registry. The release-compiled bundle supplies trust.
        anyhow::ensure!(
            operation.is_some() && actor.is_some() && modules.len() == 1,
            "Cached modules install only through a reviewed operation"
        );
        return Ok(Args {
            instance: instance.ok_or_else(|| need("--instance"))?,
            registry_id: String::new(),
            source: Source::Folder(PathBuf::new()),
            root_key: String::new(),
            first_party_key: String::new(),
            approve,
            version: None,
            skipped_digest: None,
            actor,
            operation,
            mode,
            modules,
        });
    }
    if modules.is_empty()
        && !matches!(
            mode,
            Mode::List | Mode::CachedList | Mode::Refresh | Mode::Export | Mode::RemoveRegistry
        )
    {
        return Err(need("module name"));
    }
    Ok(Args {
        instance: instance.ok_or_else(|| need("--instance"))?,
        registry_id: id.ok_or_else(|| need("--registry-id"))?,
        source: source.ok_or_else(|| need("--registry-folder or --registry-url"))?,
        root_key: root.ok_or_else(|| need("--root-key"))?,
        first_party_key: first.ok_or_else(|| need("--first-party-key"))?,
        approve,
        version,
        skipped_digest,
        actor,
        operation,
        mode,
        modules,
    })
}

/// The module tables each have one table that proves they exist, so a second run is a no-op.
fn bootstrap_steps() -> [(&'static str, &'static str); 7] {
    [
        (
            "moss_modules.catalog",
            moss_module_host::postgres::MIGRATION,
        ),
        (
            "moss_modules.migrations",
            moss_module_host::migrations::MIGRATION,
        ),
        ("moss_queue.jobs", moss_module_host::jobs::QUEUE_MIGRATION),
        (
            "moss_modules.paused_modules",
            moss_module_host::jobs::MIGRATION,
        ),
        (
            "moss_modules.local_packages",
            moss_module_host::local_packages::MIGRATION,
        ),
        (
            "moss_modules.approvals",
            moss_module_host::approval_port::MIGRATION,
        ),
        (
            "moss_modules.install_requests",
            crate::module_install_requests::MIGRATION,
        ),
    ]
}

/// Gives the migration owner any schemas, tables or sequences the steps created that it does not
/// already own. Skipping already-owned objects avoids taking ACCESS EXCLUSIVE locks on live tables.
const HAND_OVER: &str = "DO $$ DECLARE r record; BEGIN \
FOR r IN SELECT nspname AS n FROM pg_namespace WHERE nspname IN ('moss_modules','moss_queue') AND nspowner <> 'jarvis_migration_owner'::regrole ORDER BY n LOOP \
EXECUTE format('ALTER SCHEMA %I OWNER TO jarvis_migration_owner', r.n); END LOOP; \
FOR r IN SELECT schemaname AS s, tablename AS n FROM pg_tables WHERE schemaname IN ('moss_modules','moss_queue') AND tableowner IS DISTINCT FROM 'jarvis_migration_owner' ORDER BY s, n LOOP \
EXECUTE format('ALTER TABLE %I.%I OWNER TO jarvis_migration_owner', r.s, r.n); END LOOP; \
FOR r IN SELECT schemaname AS s, sequencename AS n FROM pg_sequences WHERE schemaname IN ('moss_modules','moss_queue') AND sequenceowner IS DISTINCT FROM 'jarvis_migration_owner' ORDER BY s, n LOOP \
EXECUTE format('ALTER SEQUENCE %I.%I OWNER TO jarvis_migration_owner', r.s, r.n); END LOOP; END $$";

/// The device lookup functions need the companion tables from the core migrations, so they go in after the
/// installs and only when those tables exist. Safe to repeat.
pub(crate) async fn ensure_device_sql(migrations_url: &str) -> Result<()> {
    let (db, connection) = tokio_postgres::connect(migrations_url, tokio_postgres::NoTls)
        .await
        .map_err(|_| anyhow::anyhow!("Cannot reach the instance database"))?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let ready = db
        .query_one(
            "SELECT to_regclass('app.companion_recording_attempts') IS NOT NULL \
             AND to_regclass('app.companion_devices_owner') IS NULL",
            &[],
        )
        .await?
        .get::<_, bool>(0);
    if ready {
        db.batch_execute(moss_module_host::companion_devices::MIGRATION)
            .await?;
    }
    Ok(())
}

/// Trusted host schema bootstrap, shared by registry installation and local trust.
/// The caller holds the instance's module-install file lock across this operation.
pub(crate) async fn prepare_host_schema(migrations_url: &str) -> Result<tokio_postgres::Client> {
    let (db, connection) = tokio_postgres::connect(migrations_url, tokio_postgres::NoTls)
        .await
        .map_err(|_| anyhow::anyhow!("Cannot reach the instance database"))?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    for (marker, sql) in bootstrap_steps() {
        let present = db
            .query_one("SELECT to_regclass($1) IS NOT NULL", &[&marker])
            .await?
            .get::<_, bool>(0);
        if !present {
            db.batch_execute(sql).await?;
        }
    }
    let retention_ready: bool = db.query_one("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema='moss_queue' AND table_name='jobs' AND column_name='retention_seconds')", &[]).await?.get(0);
    if !retention_ready {
        db.batch_execute(moss_module_host::jobs::QUEUE_RETENTION_MIGRATION)
            .await?;
    }
    let cancelled_ready: bool = db.query_one("SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='moss_queue.jobs'::regclass AND conname='jobs_state_check' AND pg_get_constraintdef(oid) LIKE '%cancelled%')", &[]).await?.get(0);
    if !cancelled_ready {
        db.batch_execute(moss_module_host::jobs::QUEUE_CANCELLED_MIGRATION)
            .await?;
    }
    let expiry_ready: bool = db.query_one("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema='moss_queue' AND table_name='jobs' AND column_name='expires_at')", &[]).await?.get(0);
    if !expiry_ready {
        db.batch_execute(moss_module_host::jobs::QUEUE_EXPIRY_MIGRATION)
            .await?;
    }
    let local_upgrade: bool = db.query_one(
        "SELECT has_column_privilege('jarvis_app_runtime','moss_modules.local_packages','digest','UPDATE')", &[]
    ).await?.get(0);
    if !local_upgrade {
        db.batch_execute(moss_module_host::local_packages::LIFECYCLE_MIGRATION)
            .await?;
    }
    let decline_upgrade: bool = db.query_one("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema='moss_modules' AND table_name='install_requests' AND column_name='declined_at')", &[]).await?.get(0);
    if !decline_upgrade {
        db.batch_execute(crate::module_install_requests::DECLINE_MIGRATION)
            .await?;
    }
    let notice_ready: bool = db.query_one("SELECT to_regclass('app.notifications') IS NULL OR EXISTS (SELECT 1 FROM pg_policies WHERE schemaname='app' AND tablename='notifications' AND policyname='notifications_insert_install_request')", &[]).await?.get(0);
    if !notice_ready {
        db.batch_execute(crate::module_install_requests::NOTICE_MIGRATION)
            .await?;
    }
    // The server opens the host as the migration owner, so it must own what the steps made.
    db.batch_execute(HAND_OVER).await?;
    Ok(db)
}

/// Creates the module tables that are missing and returns the instance owner's id.
async fn prepare_database(migrations_url: &str) -> Result<uuid::Uuid> {
    let db = prepare_host_schema(migrations_url).await?;
    let owner = db
        .query_opt(
            "SELECT id::text FROM app.users ORDER BY is_instance_admin DESC, created_at LIMIT 1",
            &[],
        )
        .await?
        .context("Create the owner account first, then install modules")?;
    Ok(owner.get::<_, String>(0).parse()?)
}

pub fn run(raw: Vec<String>) -> Result<()> {
    use moss_shell_contract::module_management::ModuleOperationStage;
    let mut args = parse(raw)?;
    // Every child, including legacy and read-only calls, shares this instance fence.
    let instance_lock =
        crate::module_operation::lock_file(&args.instance.join("module-install.lock"))?;
    instance_lock.lock()?;
    let Some(id) = &args.operation else {
        return run_selected(&args, None);
    };
    let operation_lock = crate::module_operation::operation_lock(&args.instance, id)?;
    operation_lock.lock()?;
    let mut record = crate::module_operation::Record::read(&args.instance, id)?;
    anyhow::ensure!(
        args.actor.is_some_and(|a| a.to_string() == record.actor),
        "The review belongs to another account"
    );
    if record.view.stage.terminal() {
        println!("{}", serde_json::to_string(&record.view)?);
        return Ok(());
    }
    anyhow::ensure!(record.approved, "Approve the reviewed package first");
    let reviewed = record
        .view
        .review
        .as_ref()
        .context("Missing package review")?;
    anyhow::ensure!(
        record.lifecycle.is_none(),
        "Use the lifecycle service for this operation"
    );
    if args.mode == Mode::Bundled {
        anyhow::ensure!(
            record.source_binding == crate::module_bundled::binding(&reviewed.digest)
                && args.modules == [reviewed.module.clone()],
            "The source changed; review again"
        );
    } else {
        let source = crate::module_sources::select(&args.instance, Some(&reviewed.source))?;
        anyhow::ensure!(
            source.binding()? == record.source_binding
                && source.id == args.registry_id
                && args.modules == [reviewed.module.clone()],
            "The source changed; review again"
        );
    }
    if record.pin_after_install {
        args.version = Some(reviewed.version.clone());
    }
    record.stage(&args.instance, ModuleOperationStage::Checking)?;
    let mut result = run_selected(&args, Some(&mut record));
    if result.is_ok() && record.pin_after_install {
        args.operation = None;
        args.mode = Mode::Pin;
        result = run_selected(&args, None);
        if result.is_err() {
            record.finish(&args.instance, Err("The module is installed, but its pin could not be applied; check the installed version and pin it again"))?;
        }
    }
    // Never persist database errors or child environment values in browser-readable results.
    if !record.view.stage.terminal() {
        let failure = public_install_failure(result.as_ref().err(), record.view.stage);
        record.finish(
            &args.instance,
            result
                .as_ref()
                .map(|_| "The module is installed")
                .map_err(|_| failure),
        )?;
    }
    println!("{}", serde_json::to_string(&record.view)?);
    Ok(())
}

pub(crate) fn public_install_failure(
    error: Option<&anyhow::Error>,
    stage: moss_shell_contract::module_management::ModuleOperationStage,
) -> &'static str {
    use moss_shell_contract::module_management::ModuleOperationStage;
    error.and_then(|error| error.downcast_ref::<moss_module_host::install_progress::InstallFailure>())
        .map(|failure| failure.message()).unwrap_or(match stage {
            ModuleOperationStage::Checking => "The signed registry or reviewed package could not be checked; review this module again",
            _ => "Module installation failed; check the installed version and review this module again",
        })
}

fn run_selected(
    args: &Args,
    mut operation: Option<&mut crate::module_operation::Record>,
) -> Result<()> {
    let file = args.instance.join("modules.json");
    let runtime = tokio::runtime::Runtime::new()?;
    let mut settings = modules::read_settings(&file)?;
    // Creating module roles needs a stronger login than the stored migration owner. The caller
    // passes it in the environment for this one run; it is never written anywhere.
    if let Ok(url) = std::env::var(INSTALL_URL_VARIABLE) {
        settings.migrations_url = url;
    }
    let database = runtime
        .block_on(Database::connect(
            &settings.producer_url,
            4,
            RuntimeRole::App,
        ))
        .map_err(|_| anyhow::anyhow!("Cannot reach the instance database"))?;
    if let Some(actor) = args.actor {
        runtime.block_on(async {
            let access = AccessContext::new(actor, "module-management-authorization");
            let cx = safety_core::db::DataContext::open(&database, &access)
                .await
                .map_err(|_| anyhow::anyhow!("Cannot check administrator permission"))?;
            let row = cx
                .db()
                .query_opt(
                    "SELECT is_instance_admin FROM app.get_user_by_id($1::uuid)",
                    &[&actor],
                )
                .await?;
            anyhow::ensure!(
                row.is_some_and(|row| row.get::<_, bool>(0)),
                "Only an instance administrator can manage modules"
            );
            Ok::<_, anyhow::Error>(())
        })?;
    }
    let owner = runtime.block_on(prepare_database(&settings.migrations_url))?;
    // Record the owner so the server's host can open. The server may already be waiting.
    record_owner(&file, owner)?;
    let mut settings = modules::read_settings(&file)?;
    if let Ok(url) = std::env::var(INSTALL_URL_VARIABLE) {
        settings.migrations_url = url;
    }
    let migrations_url = settings.migrations_url.clone();
    settings.admin_user_id = Some(args.actor.unwrap_or(owner));
    let application = modules::application(settings, database.clone())?;
    let access = AccessContext::new(args.actor.unwrap_or(owner), "module-install");
    if args.mode == Mode::Bundled {
        let record =
            operation.context("Cached modules install only through a reviewed operation")?;
        let result = crate::module_bundled::install_reviewed(
            &application.installer,
            &access,
            &args.instance,
            record,
            &args.modules[0],
        );
        drop(application);
        result?;
        runtime.block_on(ensure_device_sql(&migrations_url))?;
        return Ok(());
    }
    if args.mode == Mode::RemoveRegistry {
        if application
            .installer
            .registries(&access)?
            .iter()
            .any(|r| r.id == args.registry_id)
        {
            application
                .installer
                .remove_registry(&access, &args.registry_id)?;
        }
        println!("{}", serde_json::json!({"removed":true}));
        return Ok(());
    }
    if args.mode == Mode::Export {
        println!(
            "{}",
            serde_json::to_string(&application.installer.export_list()?)?
        );
        return Ok(());
    }
    let catalog = if args.mode == Mode::CachedList {
        application
            .installer
            .saved_catalog(&access, &args.registry_id)?
    } else {
        application.installer.configure_registry(
            &access,
            &moss_module_host::registry_manager::RegistryConfiguration {
                id: args.registry_id.clone(),
                source: args.source.clone(),
                root_key: args.root_key.clone(),
                first_party_key: args.first_party_key.clone(),
            },
        )?
    };
    if args.mode == Mode::Refresh {
        let policy = application.installer.update_policy(&access)?;
        let updates = application
            .installer
            .update(&access, &catalog, policy.quiet_time)?;
        println!(
            "{}",
            serde_json::json!({"refreshed": true, "failed": updates.failures.len()})
        );
        return Ok(());
    }
    let installed_modules: std::collections::BTreeMap<_, _> = application
        .installer
        .installed_for(&access)?
        .into_iter()
        .map(|m| (m.manifest.id.clone(), m))
        .collect();
    if matches!(args.mode, Mode::List | Mode::CachedList) {
        let installed: std::collections::BTreeSet<String> = application
            .installer
            .export_list()?
            .modules
            .into_iter()
            .filter(|m| m.registry == args.registry_id)
            .map(|m| m.id)
            .collect();
        let modules: Vec<_> = catalog
            .index
            .modules
            .iter()
            .map(|a| {
                serde_json::json!({
                    "id": a.id,
                    "version": a.version.to_string(),
                    "changelog": a.changelog,
                    "installed": installed.contains(&a.id),
                    "source": args.registry_id,
                    "digest": a.digest,
                    "publisher": catalog.trust.publisher(&a.publisher_key, &a.id).map(|p| p.key.clone()).unwrap_or_default(),
                    "installedDigest": installed_modules.get(&a.id).filter(|m| m.registry == args.registry_id).map(|m| &m.digest),
                    "pin": installed_modules.get(&a.id).filter(|m| m.registry == args.registry_id).and_then(|m| m.pin.as_ref()).map(ToString::to_string),
                    "skippedDigest": installed_modules.get(&a.id).filter(|m| m.registry == args.registry_id).and_then(|m| m.skipped_digest.as_ref()),
                    "urgent": a.urgent,
                    "capabilities": a.capabilities,
                    "migrations": a.migrations,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({ "registry": args.registry_id, "name": catalog.trust.identity.name, "modules": modules })
        );
        drop(application);
        return Ok(());
    }
    for name in &args.modules {
        if args.mode == Mode::Pin {
            let old = installed_modules
                .get(name)
                .context("This module is not installed")?;
            anyhow::ensure!(
                old.local_owner.is_none() && old.registry == args.registry_id,
                "Choose the installed module source"
            );
            application.installer.pin(
                &access,
                name,
                args.version.as_deref().map(str::parse).transpose()?,
            )?;
            println!("{}", serde_json::json!({"ok":true}));
            continue;
        }
        let artifact: Artifact = catalog
            .index
            .modules
            .iter()
            .filter(|a| {
                &a.id == name
                    && args
                        .version
                        .as_ref()
                        .is_none_or(|v| a.version.to_string() == *v)
            })
            .max_by(|a, b| a.version.cmp(&b.version))
            .cloned()
            .with_context(|| format!("{name} is not in the registry"))?;
        if args.mode == Mode::Skip {
            let old = installed_modules
                .get(name)
                .context("This module is not installed")?;
            anyhow::ensure!(
                old.local_owner.is_none() && old.registry == args.registry_id,
                "Choose the installed module source"
            );
            let digest = args
                .skipped_digest
                .as_deref()
                .context("Choose the update digest")?;
            anyhow::ensure!(
                artifact.digest == digest && artifact.version > old.manifest.version,
                "The offered update changed; review this module again"
            );
            application.installer.skip_update(&access, name, digest)?;
            println!("{}", serde_json::json!({"ok":true}));
            continue;
        }
        if args.mode == Mode::Plan {
            anyhow::ensure!(
                catalog.index.expires > chrono::Utc::now(),
                "This registry index has expired; installed modules keep running"
            );
            let moss = "0.1.0".parse()?;
            let package = catalog
                .download(&artifact, &moss)
                .with_context(|| format!("Reading {name}"))?;
            let approval = application.installer.approval(&package, artifact.urgent)?;
            let permissions: Vec<_> = approval
                .new_permissions
                .iter()
                .map(|p| serde_json::json!({ "group": p.group, "headline": p.headline, "details": p.details }))
                .collect();
            println!(
                "{}",
                serde_json::json!({
                    "id": package.manifest.id,
                    "name": package.manifest.name,
                    "description": package.manifest.description,
                    "version": artifact.version.to_string(),
                    "permissions": permissions,
                    "migrations": approval.new_migrations.len(),
                    "review": {
                        "source": args.registry_id,
                        "sourceName": catalog.trust.identity.name,
                        "publisher": package.manifest.publisher,
                        "module": package.manifest.id,
                        "name": package.manifest.name,
                        "description": package.manifest.description,
                        "version": artifact.version.to_string(),
                        "digest": artifact.digest,
                        "previous": installed_modules.get(name).map(|m| &m.digest),
                        "previousVersion": installed_modules.get(name).map(|m| m.manifest.version.to_string()),
                        "changelog": artifact.changelog,
                        "newMigrations": approval.new_migrations,
                        "capabilities": package.manifest.capabilities,
                        "migrations": package.manifest.database.migrations,
                        "permissions": permissions,
                        "urgent": artifact.urgent,
                    },
                })
            );
            continue;
        }
        if let Some(record) = operation.as_deref_mut() {
            let reviewed = record
                .view
                .review
                .as_ref()
                .context("Missing package review")?;
            if artifact.digest != reviewed.digest
                || artifact.version.to_string() != reviewed.version
            {
                record.finish(
                    &args.instance,
                    Err("The selected package changed since review; review this module again"),
                )?;
                bail!("The module changed since review; review it again");
            }
            let consent = moss_module_host::store::Consent {
                digest: reviewed.digest.clone(),
                previous: reviewed.previous.clone(),
            };
            let record = std::cell::RefCell::new(record);
            let result = application.installer.install_reviewed_progress(
                &access,
                &catalog,
                &artifact,
                &consent,
                &|stage| {
                    use moss_module_host::install_progress::InstallStage;
                    use moss_shell_contract::module_management::ModuleOperationStage as Stage;
                    record.borrow_mut().stage(
                        &args.instance,
                        match stage {
                            InstallStage::Downloading => Stage::Downloading,
                            InstallStage::Verifying => Stage::Verifying,
                            InstallStage::SettingUpData => Stage::SettingUpData,
                            InstallStage::Activating => Stage::Activating,
                        },
                    )
                },
            );
            if let Err(error) = &result {
                let mut saved = record.borrow_mut();
                let changed_data = matches!(
                    saved.view.stage,
                    moss_shell_contract::module_management::ModuleOperationStage::SettingUpData
                        | moss_shell_contract::module_management::ModuleOperationStage::Activating
                );
                let restored = if changed_data {
                    consent.previous.as_deref().and_then(|previous| {
                        application
                            .installer
                            .completed_recovery_version(&access, name, previous)
                            .ok()
                            .flatten()
                    })
                } else {
                    None
                };
                let message = public_install_failure(Some(error), saved.view.stage);
                saved.finish_with_recovery(&args.instance, Err(message), restored)?;
            }
            result?;
            continue;
        }
        if let Some(reviewed) = &args.version {
            if artifact.version.to_string() != *reviewed {
                bail!("{name} changed in the registry since it was reviewed; review it again");
            }
        }
        application
            .installer
            .install(&access, &catalog, &artifact, args.approve)
            .with_context(|| format!("Installing {name}"))?;
        println!("installed {name} {}", artifact.version);
    }
    drop(application);
    runtime.block_on(ensure_device_sql(&migrations_url))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn public_install_failures_exclude_private_error_causes() {
        use moss_module_host::install_progress::InstallFailure;
        use moss_shell_contract::module_management::ModuleOperationStage as Stage;
        for (category, expected) in [
            (
                InstallFailure::Download,
                "The package could not be downloaded.",
            ),
            (
                InstallFailure::Verification,
                "The package signature or contents could not be verified.",
            ),
            (InstallFailure::Sql, "The module data could not be set up."),
        ] {
            let error = anyhow::anyhow!(
                "private content; /private/file; SELECT password; postgres://secret"
            )
            .context(category);
            assert_eq!(
                public_install_failure(Some(&error), Stage::SettingUpData),
                expected
            );
        }
        let unknown = anyhow::anyhow!("postgres://secret /private/file SELECT password");
        assert_eq!(
            public_install_failure(Some(&unknown), Stage::Activating),
            "Module installation failed; check the installed version and review this module again"
        );
    }

    #[test]
    fn a_full_command_parses() {
        let args = parse(words(
            "--instance /x --registry-id r --registry-folder /reg --root-key a --first-party-key b --approve people",
        ))
        .unwrap();
        assert!(args.approve);
        assert_eq!(args.modules, ["people"]);
    }

    #[test]
    fn missing_pieces_and_unknown_options_are_refused() {
        assert!(parse(words("--instance /x people")).is_err());
        assert!(parse(words("--bogus 1 people")).is_err());
        assert!(parse(words(
            "--instance /x --registry-id r --registry-folder /reg --root-key a --first-party-key b"
        ))
        .is_err());
    }

    #[test]
    fn every_bootstrap_step_has_a_distinct_marker() {
        let steps = bootstrap_steps();
        for (i, (marker, sql)) in steps.iter().enumerate() {
            assert!(!sql.is_empty());
            assert!(steps[i + 1..].iter().all(|(other, _)| other != marker));
        }
    }
}
