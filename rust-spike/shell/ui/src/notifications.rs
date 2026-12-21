//! Notification parity: the old page's authored layout and shared Park Press components.
use crate::{api, frame::Icon, icons};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{
    Button, ButtonVariant, EmptyState, IconButton, RowIndex, RowIndexItem, Segmented,
};
use moss_shell_contract::notifications::{
    personalize, Notification, NotificationLocale, Notifications,
};
use wasm_bindgen::{JsCast, JsValue};

fn date_text(instant: Option<&str>, locale: &NotificationLocale) -> String {
    let Some(instant) = instant else {
        return "No date".into();
    };
    let date = js_sys::Date::new(&JsValue::from_str(instant));
    if date.get_time().is_nan() {
        return "No date".into();
    }
    let options = js_sys::Object::new();
    for (key, value) in [
        ("timeZone", locale.timezone.as_str()),
        ("dateStyle", "medium"),
        ("timeStyle", "short"),
        (
            "hourCycle",
            if locale.date_format == "12" {
                "h12"
            } else {
                "h23"
            },
        ),
    ] {
        let _ = js_sys::Reflect::set(&options, &key.into(), &value.into());
    }
    js_sys::Reflect::get(&date, &"toLocaleString".into())
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call2(&date, &locale.region.clone().into(), &options).ok())
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| instant.into())
}

#[derive(Clone, Copy)]
pub struct NotificationUnread(pub RwSignal<u32>);

#[component]
pub fn NotificationsPage(assistant_name: String) -> impl IntoView {
    let list = RwSignal::new(None::<Notifications>);
    let loading = RwSignal::new(false);
    let load_error = RwSignal::new(false);
    let mutation_error = RwSignal::new(None::<String>);
    let pending = RwSignal::new(None::<String>);
    let filter = RwSignal::new("all".to_string());
    let badge = expect_context::<NotificationUnread>().0;
    let reload = Callback::new(move |()| {
        if loading.get_untracked() {
            return;
        }
        loading.set(true);
        spawn_local(async move {
            match api::get_json::<Notifications>("/api/notifications").await {
                Ok(reply) => {
                    badge.set(reply.unread_count);
                    list.set(Some(reply));
                    load_error.set(false);
                }
                Err(_) => load_error.set(true),
            }
            loading.set(false);
        });
    });
    let mark = Callback::new(move |id: String| {
        if pending.get_untracked().is_some() {
            return;
        }
        pending.set(Some(id.clone()));
        mutation_error.set(None);
        spawn_local(async move {
            let path = if id == "all" {
                "/api/notifications/read-all".into()
            } else {
                format!("/api/notifications/{id}/read")
            };
            match api::patch_notifications(&path).await {
                Ok(()) => reload.run(()),
                Err(_) => mutation_error.set(Some(id)),
            }
            pending.set(None);
        });
    });
    reload.run(());
    let name = StoredValue::new(assistant_name);
    view! {
        <section class="notifications-page" aria-label="Notifications">
            <section class="notifications-toolbar" aria-label="Notification filters">
                {move || {
                    let options = list.with(|v| match v {
                        Some(v) => vec![("all".into(), format!("All ({})",v.notifications.len())), ("unread".into(),format!("Unread ({})",v.unread_count))],
                        None => vec![("all".into(),"All".into()),("unread".into(),"Unread".into())],
                    });
                    view! { <Segmented aria_label="Read filter" value=filter.into() options=options on_change=Callback::new(move |v| filter.set(v))/> }
                }}
                <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move || pending.get().is_some() || loading.get() || list.with(|v|v.as_ref().is_none_or(|v|v.unread_count==0))) on_click=Callback::new(move |_|mark.run("all".into()))>
                    {move || if pending.with(|v|v.as_deref()==Some("all")) { "Marking all read…" } else { "Mark all read" }}
                </Button>
            </section>
            <Show when=move || mutation_error.with(|v|v.as_deref()==Some("all"))><p role="alert">"Could not mark notifications read. Try again."</p></Show>
            <Show when=move || load_error.get()>
                <p role="status">{move || if list.get().is_some() { "Could not refresh notifications. Showing the last loaded list. " } else { "Could not load notifications. " }}
                    <Button variant=ButtonVariant::Link on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button>
                </p>
            </Show>
            <section aria-label="Notification list">
                {move || match list.get() {
                    None => view!{<Show when=move ||loading.get()><p role="status">"Loading notifications…"</p></Show>}.into_any(),
                    Some(v) => {
                        let items = v.filtered(filter.get()=="unread");
                        if items.is_empty() {
                            return view!{<EmptyState title=if filter.get()=="unread" {"No unread notifications"} else {"No notifications"}/>}.into_any();
                        }
                        view!{<RowIndex compact=true>
                            {items.into_iter().map(|notice|view!{<NotificationRow notice=notice locale=v.locale.clone() name=name.get_value() pending=pending loading=loading mutation_error=mutation_error mark=mark/>}).collect_view()}
                        </RowIndex>}.into_any()
                    }
                }}
            </section>
        </section>
    }
}

#[component]
fn NotificationRow(
    notice: Notification,
    locale: NotificationLocale,
    name: String,
    loading: RwSignal<bool>,
    pending: RwSignal<Option<String>>,
    mutation_error: RwSignal<Option<String>>,
    mark: Callback<String>,
) -> impl IntoView {
    let id = StoredValue::new(notice.id.clone());
    let title = personalize(&notice.title, &name);
    let body = notice.body.clone().map(|v| personalize(&v, &name));
    let link = notice
        .source_link()
        .map(|(href, label)| (href.to_string(), label.to_string()));
    let unread = notice.read_at.is_none();
    let date = date_text(notice.created_at.as_deref(), &locale);
    let label = format!("Mark {title} read");
    view! {
        <article aria-busy=move ||pending.with(|v|v.as_ref()==Some(&id.get_value()))>
            <RowIndexItem
                title=ViewFn::from(move ||view!{<span class="notifications-title"><Icon svg=icons::BELL name="bell" size=18/>{title.clone()}</span>})
                excerpt=ViewFn::from(move ||view!{<div class="notifications-body">
                    {body.clone().map(|v|view!{<p>{v}</p>})}
                    {link.clone().map(|(href,label)|view!{<a class="jds-btn jds-btn--link jds-btn--sm" href=href>{label}</a>})}
                    <Show when=move ||mutation_error.with(|v|v.as_ref()==Some(&id.get_value()))><p role="alert">"Could not mark this notification read. Try again."</p></Show>
                </div>})
                meta=ViewFn::from(move ||view!{<span class="notifications-meta">
                    <span>{if unread {"Unread"} else {"Read"}}</span><span>{date.clone()}</span>
                    <IconButton aria_label=label.clone() disabled=Signal::derive(move ||!unread ||loading.get() ||pending.get().is_some()) on_click=Callback::new(move |_|mark.run(id.get_value()))><Icon svg=icons::CHECK name="check" size=18/></IconButton>
                </span>})
            />
        </article>
    }
}
