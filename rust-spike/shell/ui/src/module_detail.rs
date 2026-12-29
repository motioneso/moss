//! Detail remains display-only except for the existing pin choice and the header settings cog.
use crate::pane_head::{PaneHead, MODULES};
use crate::{
    frame::{Icon, Navigate},
    module_catalog,
};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{
    ActionState, ActionStore, Badge, BadgeTone, Button, ButtonSize, ButtonVariant, EmptyState,
    IconButton, StoredActionStatus,
};
use moss_shell_contract::catalog_view::ModuleView;

#[component]
pub fn ModuleDetail(module: ModuleView, can_manage: bool, reload: Callback<()>) -> impl IntoView {
    let navigate = expect_context::<Navigate>().0;
    let preview = RwSignal::new(0usize);
    let preview_error = RwSignal::new(false);
    let store = expect_context::<ActionStore>();
    let pin_key = StoredValue::new(format!("module:{}:{}:pin", module.source, module.id));
    let pending = Signal::derive(move || {
        matches!(
            store.state(&pin_key.get_value()).get(),
            ActionState::Working(_)
        )
    });
    let m = StoredValue::new(module.clone());
    let name = module.name.clone();
    let install_name = name.clone();
    let pin_label = if module.pinned {
        "Unpin".into()
    } else {
        format!(
            "Pin {}",
            module.installed_version.clone().unwrap_or_default()
        )
    };
    let pin = move |_: ()| {
        let key = pin_key.get_value();
        if store.is_busy(&key) {
            return;
        }
        let module = m.get_value();
        store.working(
            &key,
            if module.pinned {
                "Unpinning"
            } else {
                "Pinning"
            },
        );
        spawn_local(async move {
            let version = if module.pinned {
                None
            } else {
                module.installed_version.clone()
            };
            let result = module_catalog::send::<serde_json::Value>(
                &format!("/api/modules/{}/pin", module.id),
                serde_json::json!({"source":module.source,"version":version}),
            )
            .await;
            let ok = result.is_ok();
            let done = match &version {
                Some(v) => format!("Pinned to {v}"),
                None => "Unpinned. Updates as usual".to_owned(),
            };
            store.finish(&key, result.map(|_| done), "Saved", true, &module.name);
            if ok {
                reload.run(());
            }
        });
    };
    let local = module.id.starts_with("local.");
    let is_installed = module.installed_version.is_some();
    let screenshots = StoredValue::new(module.screenshots.clone());
    view! {
        <PaneHead title=name.clone() back=MODULES>
            {module.settings_path.clone().map(|path| view! {
                <IconButton aria_label=format!("{} settings",name) on_click=Callback::new(move |_| navigate.run(path.clone()))>
                    <Icon svg=r#"<path d="m9 3-1 3-3 1-2 3 2 2-1 3 2 3 3-1 2 3h3l1-3 3-1 2-3-2-2 1-3-2-3-3 1-2-3Z"/><circle cx="12" cy="12" r="3"/>"# name="settings" />
                </IconButton>
            })}
        </PaneHead>
        <div class="catalog-summary">
            <p class="catalog-summary__text">{module.description}</p>
            <div class="catalog-actions">
                <Badge>{if is_installed {"Installed"} else {"Available"}}</Badge>
                {module.update_available.then(|| view!{<Badge tone=BadgeTone::Amber>"Update available"</Badge>})}
                {module.pinned.then(||view!{<Badge>"Pinned"</Badge>})}
                <span class="jds-caption">{format!("{} · {}",module_catalog::maker(&module.publisher,&module.source_name),module.installed_version.as_deref().unwrap_or(&module.version))}</span>
            </div>
            <div class="catalog-actions">
                {(!is_installed).then(||view!{<a class="jds-btn jds-btn--primary jds-btn--sm" href=format!("{}&screen={}",module_catalog::detail_url(&m.get_value().id,&m.get_value().source),if can_manage{"install"}else{"request"})>{if can_manage{format!("Install {}",install_name)}else{"Request to install".into()}}</a>})}
                {(can_manage && is_installed && !local && module.update_available).then(||view!{<a class="jds-btn jds-btn--primary jds-btn--sm" href=format!("{}&screen=update",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>"Review update"</a>})}
                {(local || module.status == "Blocked" || module.status == "Registry warning").then(||view!{<a class="jds-btn jds-btn--secondary jds-btn--sm" href=format!("{}&screen=trust",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>{if local {"Local provenance"}else{"Registry notice"}}</a>})}
                {(can_manage && is_installed && !local).then(||view!{<Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=pending on_click=Callback::new(move |_| pin(()))>{pin_label}</Button>})}
                {(can_manage && !local).then(||view!{<a class=if is_installed {"jds-btn jds-btn--secondary jds-btn--sm"} else {"jds-btn jds-btn--quiet jds-btn--sm"} href=format!("{}&screen=restore",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>"Restore"</a>})}
                {(can_manage && is_installed && !local).then(||view!{<a class="jds-btn jds-btn--quiet jds-btn--sm" href=format!("{}&screen=remove",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>"Remove"</a>})}
            </div>
            <StoredActionStatus key=pin_key.get_value()
                on_retry=Callback::new(move |_| pin(()))
                on_check=Callback::new(move |_| {
                    store.set(&pin_key.get_value(), ActionState::Idle);
                    reload.run(());
                })/>
        </div>
        {if module.screenshots.is_empty() { ().into_any() } else {
            view! {
                <section class="catalog-previews" aria-label="Screenshots">
                    <figure>
                        <img class="catalog-preview" on:error=move |_|preview_error.set(true) on:load=move |_|preview_error.set(false) src=move || screenshots.with_value(|s|s[preview.get()].url.clone()) alt=move || screenshots.with_value(|s|s[preview.get()].caption.clone())/>
                        <figcaption class="jds-caption" aria-live="polite">{move || screenshots.with_value(|s|format!("{} · Preview {} of {}",s[preview.get()].caption,preview.get()+1,s.len()))}</figcaption>
                    </figure>
                    {move ||preview_error.get().then(||view!{<p class="jds-hint jds-hint--error" role="alert">"This picture could not be loaded"</p>})}
                    <div class="catalog-actions">
                        <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move ||preview.get()==0) on_click=Callback::new(move |_|preview.update(|p| *p-=1))>"Previous screenshot"</Button>
                        <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move ||preview.get()+1>=screenshots.with_value(Vec::len)) on_click=Callback::new(move |_|preview.update(|p| *p+=1))>"Next screenshot"</Button>
                    </div>
                </section>
            }.into_any()
        }}
        {(can_manage && is_installed).then(|| view!{<crate::module_keys::ModuleKeys module=m.get_value().id/>})}
        <section class="jds-setting-section"><h2 class="jds-setting-section__title">"What it can touch"</h2>
            {if module.permissions.is_empty() {view!{<p class="jds-hint">"No extra permissions"</p>}.into_any()} else {view!{<ul class="catalog-touch">{module.permissions.into_iter().map(|p|view!{<li>{p}</li>}).collect_view()}</ul>}.into_any()}}
        </section>
        <section class="jds-setting-section"><h2 class="jds-setting-section__title">"What’s new"</h2>{if module.changelog.is_empty(){view!{<p class="jds-hint">"No release notes yet"</p>}.into_any()}else{view!{<p class="catalog-changelog">{module.changelog}</p>}.into_any()}}</section>
        <section class="jds-setting-section"><h2 class="jds-setting-section__title">"Recently"</h2>
            {if module.activity.is_empty(){view!{<p class="jds-hint">"No recent activity"</p>}.into_any()}else{view!{<ul class="jds-rows">{module.activity.into_iter().map(|a|view!{<li><span class="jds-rows__main"><span class="jds-rows__title">{a.label}</span><span class="jds-rows__detail">{a.source}</span></span><span class="jds-rows__detail">{crate::dates::day(&a.at)}</span></li>}).collect_view()}</ul>}.into_any()}}
        </section>
    }
}

#[component]
pub fn ModuleSettingsPage(path: String) -> impl IntoView {
    // The module, and whether this address is one of its settings pages.
    let target = RwSignal::new(None::<Result<Option<(ModuleView, bool)>, String>>);
    spawn_local(async move {
        target.set(Some(module_catalog::read().await.map(|view| {
            let settings = |m: &ModuleView| m.settings_path.as_deref() == Some(&path);
            let waiting = |m: &ModuleView| {
                m.installed_version.is_none() && path.strip_prefix('/') == Some(m.id.as_str())
            };
            let mut modules = view.modules;
            let at = modules
                .iter()
                .position(settings)
                .or_else(|| modules.iter().position(waiting))?;
            let module = modules.swap_remove(at);
            let is_settings = settings(&module);
            Some((module, is_settings))
        })));
    });
    view! {{move || match target.get() {
        None => view!{<p class="jds-load" role="status">"Loading module settings"</p>}.into_any(),
        Some(Err(error)) => view!{<crate::pane_head::LoadFailed message="This page could not be loaded" detail=error/>}.into_any(),
        Some(Ok(None)) => view!{<crate::frame::NotPortedYet/>}.into_any(),
        Some(Ok(Some((module, false)))) => view!{
            <div class="jds-page">
                <EmptyState title=format!("{} is not installed", module.name) page=true>
                    <a class="jds-btn jds-btn--primary" href=module_catalog::detail_url(&module.id, &module.source)>{format!("View {}", module.name)}</a>
                </EmptyState>
            </div>
        }.into_any(),
        Some(Ok(Some((module, true)))) => view!{<iframe class="module-screen" title=format!("{} settings", module.name) src=format!("/module-frame?module={}&path={}",js_sys::encode_uri_component(&module.id),js_sys::encode_uri_component(module.settings_path.as_deref().unwrap_or_default()))></iframe>}.into_any(),
    }}}
}
