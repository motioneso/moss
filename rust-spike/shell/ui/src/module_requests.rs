//! S11 member request/status and the explicit admin queue (admins also get a notice in the bell).
use crate::pane_head::{PaneHead, MODULES};
use crate::{api, module_catalog};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Badge, BadgeTone, Button, ButtonSize, ButtonVariant, EmptyState};
use moss_shell_contract::{catalog_view::ModuleView, install_requests::InstallRequest};
use serde::Deserialize;
use serde_json::json;
#[derive(Clone, Deserialize)]
struct Requests {
    requests: Vec<InstallRequest>,
}
fn status(value: &str) -> &str {
    match value {
        "pending" => "Waiting for an admin",
        "declined" => "Declined",
        "succeeded" => "Approved and installed",
        "failed" => "Install failed",
        "unavailable" => "Status unavailable",
        "reviewed" => "Awaiting approval",
        _ => "Installing",
    }
}
#[component]
pub fn RequestsPanel(admin: bool) -> impl IntoView {
    let rows = RwSignal::new(None::<Result<Requests, String>>);
    let pending = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let reload = Callback::new(move |()| {
        spawn_local(async move {
            rows.set(Some(api::get_json("/api/modules/requests").await));
        })
    });
    reload.run(());
    // An empty queue shows nothing.
    let quiet = move || {
        matches!(rows.get(), None) || matches!(rows.get(), Some(Ok(r)) if r.requests.is_empty())
    };
    view! {<Show when=move ||!quiet()><section class="jds-setting-section" aria-label="Install requests">
        <div class="jds-setting-section__head"><h2 class="jds-setting-section__title">{if admin {"Install requests"}else{"Your requests"}}</h2><Button variant=ButtonVariant::Quiet size=ButtonSize::Small on_click=Callback::new(move |_|reload.run(()))>"Check status"</Button></div>
        {move ||error.get().map(|e|view!{<p class="jds-hint jds-hint--error" role="alert">{e}</p>})}
        {move ||match rows.get() {
            None=>().into_any(),
            Some(Err(_))=>view!{<p class="jds-hint jds-hint--error" role="alert">"Requests could not be loaded. "<Button variant=ButtonVariant::Link on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button></p>}.into_any(),
            Some(Ok(mut list))=>{
                list.requests.sort_by_key(|r|r.status!="pending");
                view!{
                    <ul class="jds-rows">{list.requests.into_iter().map(|r|{
                        let id=r.id.clone();let label=status(&r.status).to_owned();
                        let review=format!("{}&screen=install&request={}",module_catalog::detail_url(&r.module,&r.source),r.id);
                        let detail=match r.declined_at {Some(at)=>format!("{} · Declined {at}",r.source),None=>r.source.clone()};
                        view!{<li data-request=r.id><div class="jds-rows__main"><span class="jds-rows__title">{r.module}</span><span class="jds-rows__detail">{detail}</span></div><div class="jds-rows__actions"><Badge tone=if r.status=="pending"{BadgeTone::Amber}else{BadgeTone::Neutral}>{label}</Badge>
                        {(admin && r.status=="pending").then(||view!{<Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=pending on_click=Callback::new(move |_|{
                            if pending.get_untracked(){return;}pending.set(true);error.set(None);
                            let id=id.clone();spawn_local(async move{match module_catalog::post::<InstallRequest>(&format!("/api/modules/requests/{id}/decline"),json!({})).await{Ok(_)=>reload.run(()),Err(_)=>error.set(Some("Request could not be declined. Check again.".into()))}pending.set(false);});
                        })>"Decline"</Button>})}
                        {(admin && (r.status=="pending" || r.status=="failed")).then(||view!{<a class="jds-btn jds-btn--secondary jds-btn--sm" href=review>"Review"</a>})}
                        </div></li>}
                    }).collect_view()}</ul>
                }.into_any()
            }
        }}
    </section></Show>}
}
#[component]
pub fn RequestPage() -> impl IntoView {
    let module = RwSignal::new(None::<Result<Option<ModuleView>, String>>);
    let sent = RwSignal::new(None::<InstallRequest>);
    let pending = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let read = Callback::new(move |()| {
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        spawn_local(async move {
            let id = module_catalog::query("module").unwrap_or_default();
            let source = module_catalog::query("source").unwrap_or_default();
            let loaded = module_catalog::read().await.map(|v| {
                v.modules
                    .into_iter()
                    .find(|m| m.id == id && m.source == source)
            });
            match api::get_json::<Requests>("/api/modules/requests").await {
                Ok(list) => sent.set(
                    list.requests
                        .into_iter()
                        .find(|r| r.module == id && r.source == source),
                ),
                Err(_) => error.set(Some("Request status unavailable. Check again.".into())),
            }
            module.set(Some(loaded));
            pending.set(false);
        })
    });
    read.run(());
    view! {<div class="catalog-page catalog-install"><PaneHead title=Signal::derive(move ||module.get().and_then(Result::ok).flatten().map(|m|format!("Request {}",m.name)).unwrap_or_else(||"Request to install".into())) back=MODULES />
        {move ||error.get().map(|e|view!{<p class="jds-hint jds-hint--error" role="alert">{e}</p>})}
        {move ||match module.get(){
            None=>view!{<p class="jds-load" role="status">"Loading module"</p>}.into_any(),
            Some(Err(_))=>view!{<EmptyState title="This module is not available"><a class="jds-btn jds-btn--secondary" href="/settings/modules">"Modules"</a></EmptyState>}.into_any(),
            Some(Ok(None))=>view!{<EmptyState title="This module is not available"><a class="jds-btn jds-btn--secondary" href="/settings/modules">"Modules"</a></EmptyState>}.into_any(),
            Some(Ok(Some(m)))=>{
                let name=m.name.clone();
                view!{<p class="jds-caption">{format!("{} · {}",crate::module_catalog::maker(&m.publisher,&m.source_name),m.version)}</p><p>{m.description}</p>
                    {move ||match sent.get(){
                        Some(r)=>view!{<section class="jds-setting-section"><h2 class="jds-setting-section__title">{if r.status=="declined" {"Request declined"}else{"Request sent"}}</h2><p>{name.clone()}</p><Badge tone=BadgeTone::Amber>{status(&r.status).to_owned()}</Badge></section>}.into_any(),
                        None=>{let id=m.id.clone();let source=m.source.clone();view!{<Button disabled=pending on_click=Callback::new(move |_|{
                            if pending.get_untracked(){return;} pending.set(true);error.set(None);let id=id.clone();let source=source.clone();spawn_local(async move{match module_catalog::post("/api/modules/requests",json!({"module":id,"source":source})).await {Ok(r)=>sent.set(Some(r)),Err(_)=>error.set(Some("Request not sent. Try again.".into()))}pending.set(false);});
                        })>"Ask an admin"</Button>}.into_any()}
                    }}
                }.into_any()
            }
        }}
        <div class="catalog-actions"><Button variant=ButtonVariant::Secondary disabled=pending on_click=Callback::new(move |_|read.run(()))>"Check status"</Button><a class="jds-btn jds-btn--quiet" href="/settings/modules?view=browse">{move ||if sent.get().is_some(){"Browse"}else{"Cancel"}}</a></div>
    </div>}
}
