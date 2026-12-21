//! Detail remains display-only except for the existing pin choice and the header settings cog.
use crate::{
    frame::{Icon, Navigate},
    module_catalog,
};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{
    ActionState, ActionStore, Badge, BadgeTone, Button, ButtonVariant, EmptyState, IconButton,
    StoredActionStatus,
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
        <header class="catalog-head">
            <div><p class="jds-eyebrow">"Settings / Modules"</p><h1>{name.clone()}</h1></div>
            {module.settings_path.clone().map(|path| view! {
                <IconButton aria_label=format!("{} settings",name) on_click=Callback::new(move |_| navigate.run(path.clone()))>
                    <Icon svg=r#"<path d="m9 3-1 3-3 1-2 3 2 2-1 3 2 3 3-1 2 3h3l1-3 3-1 2-3-2-2 1-3-2-3-3 1-2-3Z"/><circle cx="12" cy="12" r="3"/>"# name="settings" />
                </IconButton>
            })}
        </header>
        <a class="jds-btn jds-btn--link" href="/settings/modules?view=browse">"Modules"</a>
        <div class="catalog-summary">
            <p>{module.description}</p>
            <p class="jds-caption">{format!("{} · {} · {}",module.publisher,module.source_name,module.installed_version.as_deref().unwrap_or(&module.version))}</p>
            <div class="catalog-actions">
                {(!is_installed).then(||view!{<a class="jds-btn jds-btn--primary" href=format!("{}&screen={}",module_catalog::detail_url(&m.get_value().id,&m.get_value().source),if can_manage{"install"}else{"request"})>{if can_manage{format!("Install {}",name)}else{"Request to install".into()}}</a>})}
                {(can_manage && !local).then(||view!{<a class="jds-btn jds-btn--secondary" href=format!("{}&screen=restore",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>"Restore"</a>})}
                {(local || module.status == "Blocked" || module.status == "Registry warning").then(||view!{<a class="jds-btn jds-btn--secondary" href=format!("{}&screen=trust",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>{if local {"Local provenance"}else{"Registry notice"}}</a>})}
                <Badge>{if is_installed {"Installed"} else {"Available"}}</Badge>
                {module.update_available.then(|| view!{<Badge tone=BadgeTone::Amber>"Update available"</Badge>})}
                {module.pinned.then(||view!{<Badge>"Pinned"</Badge>})}
                {(can_manage && is_installed && !local).then(||view! {
                    {module.update_available.then(||view!{<a class="jds-btn jds-btn--primary" href=format!("{}&screen=update",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>"Review update"</a>})}
                    <a class="jds-btn jds-btn--secondary" href=format!("{}&screen=remove",module_catalog::detail_url(&m.get_value().id,&m.get_value().source))>"Remove"</a>
                    <Button variant=ButtonVariant::Quiet disabled=pending on_click=Callback::new(move |_| pin(()))>{pin_label}</Button>
                })}
            </div>
            <StoredActionStatus key=pin_key.get_value()
                on_retry=Callback::new(move |_| pin(()))
                on_check=Callback::new(move |_| {
                    store.set(&pin_key.get_value(), ActionState::Idle);
                    reload.run(());
                })/>
        </div>
        {if module.screenshots.is_empty() { view!{<EmptyState title="No screenshots provided."/>}.into_any() } else {
            view! {
                <section class="catalog-previews" aria-label="Screenshots">
                    <figure>
                        <img class="catalog-preview" on:error=move |_|preview_error.set(true) on:load=move |_|preview_error.set(false) src=move || screenshots.with_value(|s|s[preview.get()].url.clone()) alt=move || screenshots.with_value(|s|s[preview.get()].caption.clone())/>
                        <figcaption class="jds-caption" aria-live="polite">{move || screenshots.with_value(|s|format!("{} · Preview {} of {}",s[preview.get()].caption,preview.get()+1,s.len()))}</figcaption>
                    </figure>
                    {move ||preview_error.get().then(||view!{<p role="alert">"Screenshot unavailable."</p>})}
                    <div class="catalog-actions">
                        <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move ||preview.get()==0) on_click=Callback::new(move |_|preview.update(|p| *p-=1))>"Previous screenshot"</Button>
                        <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move ||preview.get()+1>=screenshots.with_value(Vec::len)) on_click=Callback::new(move |_|preview.update(|p| *p+=1))>"Next screenshot"</Button>
                    </div>
                </section>
            }.into_any()
        }}
        {(can_manage && is_installed).then(|| view!{<crate::module_keys::ModuleKeys module=m.get_value().id/>})}
        <section class="jds-brief"><h2>"What it can touch"</h2>
            {if module.permissions.is_empty() {view!{<p>"No extra permissions."</p>}.into_any()} else {view!{<ul>{module.permissions.into_iter().map(|p|view!{<li>{p}</li>}).collect_view()}</ul>}.into_any()}}
        </section>
        <section class="jds-brief"><h2>"What’s new"</h2><p>{if module.changelog.is_empty(){"No changelog provided.".into()}else{module.changelog}}</p></section>
        <section class="jds-brief"><h2>"Recently"</h2>
            {if module.activity.is_empty(){view!{<p>"No recent activity."</p>}.into_any()}else{module.activity.into_iter().map(|a|view!{<div class="catalog-activity"><strong>{a.label}</strong><p class="jds-caption">{format!("{} · {}",activity_date(&a.at),a.source)}</p></div>}).collect_view().into_any()}}
        </section>
    }
}

#[component]
pub fn ModuleSettingsPage(path: String) -> impl IntoView {
    let target = RwSignal::new(None::<Result<Option<ModuleView>, String>>);
    spawn_local(async move {
        target.set(Some(module_catalog::read().await.map(|view| {
            view.modules
                .into_iter()
                .find(|m| m.settings_path.as_deref() == Some(&path))
        })));
    });
    view! {{move || match target.get() {
        None => view!{<p role="status">"Reading module settings…"</p>}.into_any(),
        Some(Err(error)) => view!{<p role="alert">{error}</p><a class="jds-btn jds-btn--link" href="/settings/modules">"Modules"</a><Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_|{let _ = web_sys::window().unwrap().location().reload();})>"Retry"</Button>}.into_any(),
        Some(Ok(None)) => view!{<crate::frame::NotPortedYet/>}.into_any(),
        Some(Ok(Some(module))) => view!{<iframe class="module-screen" title=format!("{} settings", module.name) src=format!("/module-frame?module={}&path={}",js_sys::encode_uri_component(&module.id),js_sys::encode_uri_component(module.settings_path.as_deref().unwrap_or_default()))></iframe>}.into_any(),
    }}}
}

fn activity_date(at: &str) -> String {
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(at));
    if date.to_date_string() == js_sys::Date::new_0().to_date_string() {
        "Today".into()
    } else {
        date.to_locale_date_string("default", &js_sys::Object::new())
            .into()
    }
}
