//! Approved S1 installed, S2 browse and S3 detail. All state comes from the host catalog.
use crate::pane_head::PaneHead;
use crate::{
    frame::Icon,
    module_catalog,
    module_controls::{AccountSwitch, Preferences, ServerControl},
    module_detail::ModuleDetail,
};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{
    Badge, BadgeTone, Button, ButtonVariant, EmptyState, Field, FormLabel, IconButton, TabLink,
};
use moss_shell_contract::catalog_view::{CatalogView, ModuleView};

#[component]
pub fn ModulesPage() -> impl IntoView {
    if module_catalog::query("screen").as_deref() == Some("install") {
        return view! {<crate::module_install::ModuleInstall/>}.into_any();
    }
    if module_catalog::query("screen").as_deref() == Some("request") {
        return view! {<crate::module_requests::RequestPage/>}.into_any();
    }
    match module_catalog::query("screen").as_deref() {
        Some("trust") => return view! {<crate::module_trust::TrustPage/>}.into_any(),
        Some("update") => return view! {<crate::module_update::ModuleUpdate/>}.into_any(),
        Some("remove") => {
            return view! {<crate::module_lifecycle::ModuleLifecycleScreen restore=false/>}
                .into_any()
        }
        Some("restore") => {
            return view! {<crate::module_lifecycle::ModuleLifecycleScreen restore=true/>}
                .into_any()
        }
        _ => {}
    }
    let catalog = RwSignal::new(None::<Result<CatalogView, String>>);
    let reload = Callback::new(move |()| {
        catalog.set(None);
        spawn_local(async move {
            catalog.set(Some(module_catalog::read().await));
        });
    });
    reload.run(());
    let browse = RwSignal::new(module_catalog::query("view").as_deref() == Some("browse"));
    let selected = module_catalog::query("module");
    let source = module_catalog::query("source");
    let search = RwSignal::new(String::new());
    let publisher = RwSignal::new(String::new());
    let category = RwSignal::new(String::new());
    let registry = RwSignal::new(String::new());
    let preferences = RwSignal::new(false);
    let clear = move |_| {
        search.set(String::new());
        publisher.set(String::new());
        category.set(String::new());
        registry.set(String::new());
    };
    let selected = StoredValue::new(selected);
    let source = StoredValue::new(source);
    view! {
        <div class="catalog-page">
            {move || match catalog.get() {
                None => view!{{selected.get_value().is_none().then(||view!{<PaneHead title="Modules"/>})}<p class="jds-load" role="status" aria-busy="true">{if selected.get_value().is_some(){"Loading module details"}else if browse.get(){"Checking registries"}else{"Loading installed modules"}}</p>}.into_any(),
                Some(Err(message)) => view!{<PaneHead title="Modules"/><EmptyState title="Modules could not be loaded" description=message><Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button></EmptyState>}.into_any(),
                Some(Ok(view)) => {
                    if let Some(id)=selected.get_value() {
                        return match view.modules.into_iter().find(|m|m.id==id && source.with_value(|s|s.as_deref()==Some(&m.source))) {
                            Some(module)=>view!{<ModuleDetail module=module can_manage=view.management.is_some() reload=reload/>}.into_any(),
                            None=>view!{<EmptyState title="This module is not available"><a class="jds-btn jds-btn--link" href="/settings/modules?view=browse">"Browse modules"</a><Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button></EmptyState>}.into_any(),
                        };
                    }
                    let can_manage = view.management.is_some();
                    let modules = StoredValue::new(view.modules.clone());
                    let mut categories:Vec<_>=view.modules.iter().map(|m|m.category.clone()).filter(|c|!c.is_empty()).collect();categories.sort();categories.dedup();
                    let categories=StoredValue::new(categories);
                    let sources=StoredValue::new(view.sources.clone());
                    let management=StoredValue::new(view.management.clone());
                    view! {
                        <PaneHead title="Modules">
                            {(can_manage && !browse.get()).then(||view!{<IconButton aria_label="Module management settings" on_click=Callback::new(move |_|preferences.update(|v|*v = !*v))><Icon svg=r#"<path d="m9 3-1 3-3 1-2 3 2 2-1 3 2 3 3-1 2 3h3l1-3 3-1 2-3-2-2 1-3-2-3-3 1-2-3Z"/><circle cx="12" cy="12" r="3"/>"# name="settings"/></IconButton>})}
                        </PaneHead>
                        {move ||view!{<ModuleTabs open=if browse.get(){"browse"}else{"installed"} admin=can_manage/>}}
                        {move ||preferences.get().then(||view!{<Preferences on_close=Callback::new(move |_|preferences.set(false))/>})}
                        <crate::module_requests::RequestsPanel admin=can_manage/>
                        {view.sources.iter().filter(|s|s.error.is_some()).map(|s|view!{<div class="catalog-notice" role="alert"><span>{format!("{} is offline.",s.name)}</span><Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button></div>}).collect_view()}
                        <Show when=move ||browse.get()>
                            <div class="catalog-filters">
                                <Field><FormLabel control_id="catalog-search">"Search"</FormLabel><input id="catalog-search" class="jds-input" type="search" placeholder="Find a module" prop:value=move ||search.get() on:input=move |e|search.set(event_target_value(&e))/></Field>
                                <Field><FormLabel control_id="catalog-publisher">"Publisher"</FormLabel><select id="catalog-publisher" class="jds-select" prop:value=move ||publisher.get() on:change=move |e|publisher.set(event_target_value(&e))><option value="">"All publishers"</option><option value="first">"First-party"</option></select></Field>
                                <Field><FormLabel control_id="catalog-category">"Category"</FormLabel><select id="catalog-category" class="jds-select" prop:value=move ||category.get() on:change=move |e|category.set(event_target_value(&e))><option value="">"All categories"</option>{categories.get_value().into_iter().map(|c|view!{<option value=c.clone()>{c.clone()}</option>}).collect_view()}</select></Field>
                                <Field><FormLabel control_id="catalog-source">"Source"</FormLabel><select id="catalog-source" class="jds-select" prop:value=move ||registry.get() on:change=move |e|registry.set(event_target_value(&e))><option value="">"All registries"</option>{sources.get_value().into_iter().filter(|s|!s.id.is_empty()).map(|s|view!{<option value=s.id>{s.name}</option>}).collect_view()}</select></Field>
                            </div>
                        </Show>
                        <Show when=move ||!browse.get()><div class="catalog-list-head"><span>"Module"</span><span>"On for you"</span></div></Show>
                        {move || {
                            let browsing=browse.get();let query=search.get().trim().to_lowercase();
                            let rows:Vec<_>=modules.get_value().into_iter().filter(|m| {
                                if !browsing {return m.installed_version.is_some();}
                                (query.is_empty() || format!("{} {} {}",m.name,m.description,m.id).to_lowercase().contains(&query))
                                && (publisher.get().is_empty() || m.first_party)
                                && (category.get().is_empty() || m.category==category.get())
                                && (registry.get().is_empty() || m.source==registry.get())
                            }).collect();
                            if rows.is_empty() {
                                if browsing {view!{<EmptyState title="No modules match"><Button variant=ButtonVariant::Link on_click=Callback::new(clear)>"Clear filters"</Button></EmptyState>}.into_any()}
                                else {view!{<EmptyState title="No modules installed"><a class="jds-btn jds-btn--link" href="/settings/modules?view=browse">"Browse modules"</a></EmptyState>}.into_any()}
                            }else{view!{<div aria-label=if browsing{"Available modules"}else{"Installed modules"}>{rows.into_iter().map(|m|view!{<CatalogRow module=m installed= !browsing reload=reload/>}).collect_view()}</div>}.into_any()}
                        }}
                        <Show when=move ||!browse.get()>
                            {management.get_value().map(|controls|view!{
                                <details class="catalog-admin jds-details"><summary>"Server controls"</summary>
                                    {controls.into_iter().filter_map(|control| modules.get_value().into_iter().find(|m|m.id==control.id && m.source==control.source).map(|module|view!{<ServerControl module=module control=control reload=reload/>})).collect_view()}
                                    <div class="catalog-row"><div><strong>"Module list"</strong></div><div class="catalog-actions"><a class="jds-btn jds-btn--link" href="/api/modules/list/export" download="moss-modules.json">"Export"</a><a class="jds-btn jds-btn--link" href="/settings/modules/registries#import">"Import"</a></div></div>
                                </details>
                            })}
                        </Show>
                    }.into_any()
                }
            }}
        </div>
    }.into_any()
}
/// The tabs over every Modules page.
#[component]
pub fn ModuleTabs(open: &'static str, admin: bool) -> impl IntoView {
    let tab = move |name: &'static str| Signal::derive(move || open == name);
    view! {
        <nav class="catalog-tabs jds-tabs__list" aria-label="Modules views">
            <TabLink active=tab("installed") href="/settings/modules">"Installed"</TabLink>
            <TabLink active=tab("browse") href="/settings/modules?view=browse">"Browse"</TabLink>
            {admin.then(|| view! { <TabLink active=tab("registries") href="/settings/modules/registries">"Registries"</TabLink> })}
            <TabLink active=tab("local") href="/settings/modules/local">"Local package"</TabLink>
        </nav>
    }
}
#[component]
fn CatalogRow(module: ModuleView, installed: bool, reload: Callback<()>) -> impl IntoView {
    let tone = match module.status.as_str() {
        "Blocked" => BadgeTone::Red,
        "Registry warning" => BadgeTone::Amber,
        _ => BadgeTone::Neutral,
    };
    let url = module_catalog::detail_url(&module.id, &module.source);
    let maker = module_catalog::maker(&module.publisher, &module.source_name);
    let last = if installed {
        module.installed_version.clone().unwrap_or_default()
    } else {
        module.category.clone()
    };
    let meta = [maker, last]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let show_status = module.status != "Up to date";
    let status = module.status.clone();
    let is_installed = module.installed_version.is_some();
    let switch_module = module.clone();
    let always_on = !module.supports_user_disable && module.enabled.unwrap_or(false);
    view! {
        <article class="catalog-row" data-module=module.id.clone() data-source=module.source.clone()>
            <div><strong><a class="catalog-row__name" href=url.clone()>{module.name.clone()}</a></strong><p class="jds-caption">{meta}</p></div>
            <div class="catalog-actions">
                {if installed {view!{
                    {show_status.then(||view!{<Badge tone=tone>{status}</Badge>})}
                    {module.update_available.then(||view!{<Badge tone=BadgeTone::Amber>"Update available"</Badge>})}
                    {module.pinned.then(||view!{<Badge>"Pinned"</Badge>})}
                    {match (always_on, module.status == "Blocked") {
                        (true, _) => view!{<span class="catalog-fixed">"Always on"</span>}.into_any(),
                        (_, true) => ().into_any(),
                        _ => view!{<AccountSwitch module=switch_module reload=reload/>}.into_any(),
                    }}
                }.into_any()}else{view!{<Badge>{if is_installed{"Installed"}else{"Available"}}</Badge>{(!is_installed).then(||view!{<a class="jds-btn jds-btn--secondary jds-btn--sm" href=url>"View"</a>})}}.into_any()}}
            </div>
        </article>
    }
}
