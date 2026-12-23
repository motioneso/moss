//! Cached optional first-party modules. A fresh install that has never seen a registry can
//! install them from the package cache. The browser names a module id only; the digest, key
//! and signature come from the release-compiled bundle and the bytes from the cache.
use crate::module_operation::Record;
use anyhow::Result;
use moss_module_host::{
    application::Application,
    bundle::{Bundle, BundleItem},
};
use moss_shell_contract::{
    catalog_view::ModuleView,
    module_management::{ModuleOperation, ModuleOperationStage, ModuleReview},
};
use safety_core::access::AccessContext;
use serde_json::json;
use std::path::Path;

pub(crate) const SOURCE_NAME: &str = "Included with Moss";
const BINDING_PREFIX: &str = "bundled:";

pub(crate) fn binding(digest: &str) -> String {
    format!("{BINDING_PREFIX}{digest}")
}

pub(crate) fn is_binding(binding: &str) -> bool {
    binding.starts_with(BINDING_PREFIX)
}

/// The compiled optional entry for a module id, with the bundle's registry id and key.
pub(crate) fn optional(module: &str) -> Option<(Bundle<'static>, &'static BundleItem<'static>)> {
    let bundle = crate::module_bootstrap::release();
    let item = bundle
        .packages
        .iter()
        .find(|item| !item.default && item.package.id == module)?;
    Some((bundle, item))
}

/// True when this request names a cached optional module and no configured registry owns
/// that source id.
pub(crate) fn names_cached_module(instance: &Path, source: &str, module: &str) -> bool {
    optional(module).is_some_and(|(bundle, _)| {
        bundle.registry == source && crate::module_sources::select(instance, Some(source)).is_err()
    })
}

fn view(
    item: &BundleItem<'_>,
    registry: &str,
    package: &moss_module_host::archive::Package,
) -> ModuleView {
    let manifest = &package.manifest;
    ModuleView {
        id: item.package.id.into(),
        source: registry.into(),
        source_name: SOURCE_NAME.into(),
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        publisher: manifest.publisher.clone(),
        first_party: true,
        category: String::new(),
        version: manifest.version.to_string(),
        installed_version: None,
        enabled: None,
        supports_user_disable: manifest.accounts.supports_user_disable,
        status: "Available".into(),
        update_available: false,
        pinned: false,
        changelog: String::new(),
        permissions: manifest
            .capabilities
            .iter()
            .map(|c| {
                moss_module_host::manifest::capability_summary(c)
                    .1
                    .to_owned()
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        screenshots: vec![],
        activity: vec![],
        settings_path: None,
    }
}

/// Catalog entries for cached modules that could be installed now. Empty once the install
/// has seen a registry. A cache entry that fails its check is not offered.
pub(crate) fn offers(host: &Application, access: &AccessContext) -> Vec<ModuleView> {
    let bundle = crate::module_bootstrap::release();
    let mut offers = vec![];
    for item in bundle.packages.iter().filter(|item| !item.default) {
        if !matches!(
            host.installer.bundled_offer(access, &item.package),
            Ok(true)
        ) {
            continue;
        }
        match host
            .installer
            .review_cached_bundled(access, bundle.first_party_key, &item.package)
        {
            Ok(package) => offers.push(view(item, bundle.registry, &package)),
            Err(error) => crate::module_admin::log_failure("Cached module check failed", error),
        }
    }
    offers
}

/// Builds the review record for a cached module. The error text is safe to show.
pub(crate) fn review(
    host: &Application,
    access: &AccessContext,
    module: &str,
    actor: String,
) -> std::result::Result<Record, String> {
    let (bundle, item) = optional(module).ok_or("This module is not included with Moss")?;
    let installer = &host.installer;
    if !installer
        .bundled_install_open(access)
        .map_err(|_| "Modules could not be loaded; try again")?
    {
        return Err(
            "This install has used a module registry, so this module must come from a registry"
                .into(),
        );
    }
    let package = installer
        .review_cached_bundled(access, bundle.first_party_key, &item.package)
        .map_err(|error| {
            let text = error.to_string();
            if text.starts_with("The cached package") {
                format!("{text}. Reinstall Moss to restore it")
            } else {
                "The cached package could not be checked".to_owned()
            }
        })?;
    let approval = installer
        .approval(&package, false)
        .map_err(|_| "The package could not be reviewed")?;
    let permissions: Vec<_> = approval
        .new_permissions
        .iter()
        .map(|p| json!({"group": p.group, "headline": p.headline, "details": p.details}))
        .collect();
    let review: ModuleReview = serde_json::from_value(json!({
        "source": bundle.registry,
        "sourceName": SOURCE_NAME,
        "publisher": package.manifest.publisher,
        "module": package.manifest.id,
        "name": package.manifest.name,
        "description": package.manifest.description,
        "version": package.manifest.version.to_string(),
        "digest": item.package.digest,
        "previous": null,
        "previousVersion": null,
        "changelog": "",
        "newMigrations": approval.new_migrations,
        "capabilities": package.manifest.capabilities,
        "migrations": package.manifest.database.migrations,
        "permissions": permissions,
        "urgent": false,
    }))
    .map_err(|_| "The package could not be reviewed")?;
    Ok(Record {
        actor,
        lifecycle: None,
        source_binding: binding(item.package.digest),
        approved: false,
        pin_after_install: false,
        view: ModuleOperation {
            id: uuid::Uuid::new_v4().to_string(),
            review: Some(review),
            lifecycle: None,
            stage: ModuleOperationStage::Reviewed,
            stages: vec![ModuleOperationStage::Reviewed],
            result: None,
        },
    })
}

/// Runs inside the installer child. Installs the reviewed cached module and reports each
/// stage to the operation journal.
pub(crate) fn install_reviewed(
    installer: &moss_module_host::store::Installer,
    access: &AccessContext,
    instance: &Path,
    record: &mut Record,
    module: &str,
) -> Result<()> {
    use moss_module_host::install_progress::InstallStage;
    let (bundle, item) =
        optional(module).ok_or_else(|| anyhow::anyhow!("This module is not included with Moss"))?;
    let reviewed_digest = record
        .view
        .review
        .as_ref()
        .map(|r| r.digest.clone())
        .ok_or_else(|| anyhow::anyhow!("Missing package review"))?;
    if reviewed_digest != item.package.digest {
        record.finish(
            instance,
            Err("The selected package changed since review; review this module again"),
        )?;
        anyhow::bail!("The module changed since review; review it again");
    }
    let record = std::cell::RefCell::new(record);
    let result = installer.install_cached_bundled(
        access,
        bundle.registry,
        bundle.first_party_key,
        &item.package,
        &|stage| {
            use ModuleOperationStage as Stage;
            record.borrow_mut().stage(
                instance,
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
        let text = format!("{error:#}");
        let message = if text.contains("The cached package") {
            "The cached package is missing or has changed; reinstall Moss to restore it"
        } else if text.contains("Use the registry after its first refresh") {
            "This install has used a module registry, so this module must come from a registry"
        } else {
            crate::module_install::public_install_failure(Some(error), record.borrow().view.stage)
        };
        record.borrow_mut().finish(instance, Err(message))?;
    }
    result
}
