//! Notification parity: the old page's authored layout and shared Park Press components.
use crate::{api, frame::Icon, icons};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonVariant, EmptyState, IconButton, Segmented};
use moss_shell_contract::notifications::{
    personalize, Notification, NotificationLocale, Notifications,
};
use wasm_bindgen::{JsCast, JsValue};

fn format_with(
    date: &js_sys::Date,
    method: &str,
    region: &str,
    options: &[(&str, &str)],
) -> String {
    let bag = js_sys::Object::new();
    for (key, value) in options {
        let _ = js_sys::Reflect::set(&bag, &(*key).into(), &(*value).into());
    }
    js_sys::Reflect::get(date, &method.into())
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call2(date, &region.into(), &bag).ok())
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

/// Reads "Today 14:05", "Yesterday 09:30" or "Mon, Dec 21", with the year only when it differs.
fn date_text(instant: Option<&str>, locale: &NotificationLocale) -> String {
    let Some(instant) = instant else {
        return "No date".into();
    };
    let date = js_sys::Date::new(&JsValue::from_str(instant));
    if date.get_time().is_nan() {
        return "No date".into();
    }
    let zone = ("timeZone", locale.timezone.as_str());
    let day = |date: &js_sys::Date| {
        format_with(
            date,
            "toLocaleDateString",
            "en-CA",
            &[zone, ("dateStyle", "short")],
        )
    };
    let now = js_sys::Date::now();
    let days_ago = |days: f64| day(&js_sys::Date::new(&(now - days * 86_400_000.0).into()));
    let own = day(&date);
    let cycle = if locale.date_format == "12" {
        "h12"
    } else {
        "h23"
    };
    let time = || {
        format_with(
            &date,
            "toLocaleTimeString",
            &locale.region,
            &[zone, ("timeStyle", "short"), ("hourCycle", cycle)],
        )
    };
    if own == days_ago(0.0) {
        return format!("Today {}", time());
    }
    if own == days_ago(1.0) {
        return format!("Yesterday {}", time());
    }
    let mut options = vec![zone, ("month", "short"), ("day", "numeric")];
    if own.get(..4) == days_ago(0.0).get(..4) {
        options.push(("weekday", "short"));
    } else {
        options.push(("year", "numeric"));
    }
    format_with(&date, "toLocaleDateString", &locale.region, &options)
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
        <section class="jds-page notifications-page" aria-label="Notifications">
            <div class="jds-toolbar" role="group" aria-label="Notification filters">
                {move || {
                    let options = list.with(|v| match v {
                        Some(v) => vec![("all".into(), format!("All ({})",v.notifications.len())), ("unread".into(),format!("Unread ({})",v.unread_count))],
                        None => vec![("all".into(),"All".into()),("unread".into(),"Unread".into())],
                    });
                    view! { <Segmented aria_label="Read filter" value=filter.into() options=options on_change=Callback::new(move |v| filter.set(v))/> }
                }}
                <div class="jds-toolbar__end">
                    <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move || pending.get().is_some() || loading.get() || list.with(|v|v.as_ref().is_none_or(|v|v.unread_count==0))) on_click=Callback::new(move |_|mark.run("all".into()))>
                        {move || if pending.with(|v|v.as_deref()==Some("all")) { "Marking all read" } else { "Mark all read" }}
                    </Button>
                </div>
            </div>
            <Show when=move || mutation_error.with(|v|v.as_deref()==Some("all"))><p class="jds-hint jds-hint--error" role="alert">"The notifications could not be marked read."</p></Show>
            <Show when=move || load_error.get() && list.with(Option::is_some)>
                <p class="jds-hint jds-hint--error" role="status">"Notifications could not be refreshed. "
                    <Button variant=ButtonVariant::Link on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button>
                </p>
            </Show>
            <section aria-label="Notification list">
                {move || match list.get() {
                    None => view!{
                        <Show when=move ||loading.get()><p class="jds-load" role="status">"Loading notifications"</p></Show>
                        <Show when=move ||load_error.get() && !loading.get()>
                            <EmptyState title="Notifications could not be loaded"><Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_|reload.run(()))>"Try again"</Button></EmptyState>
                        </Show>
                    }.into_any(),
                    Some(v) => {
                        let items = v.filtered(filter.get()=="unread");
                        if items.is_empty() {
                            return view!{<EmptyState page=true title=if filter.get()=="unread" {"All caught up"} else {"Nothing has needed you yet"}/>}.into_any();
                        }
                        view!{<ul class="jds-rows notifications-list">
                            {items.into_iter().map(|notice|view!{<NotificationRow notice=notice locale=v.locale.clone() name=name.get_value() pending=pending loading=loading mutation_error=mutation_error mark=mark/>}).collect_view()}
                        </ul>}.into_any()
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
        <li class="notifications-row" class:notifications-row--unread=unread aria-busy=move ||pending.with(|v|v.as_ref()==Some(&id.get_value()))>
            <span class="notifications-row__dot" aria-hidden="true"></span>
            <div class="jds-rows__main">
                <span class="jds-rows__title">
                    {unread.then(||view!{<span class="jds-sr-only">"Unread. "</span>})}
                    {match link {
                        Some((href,label))=>view!{<a href=href title=label>{title}</a>}.into_any(),
                        None=>title.into_any(),
                    }}
                </span>
                {body.map(|v|view!{<p class="notifications-row__body">{v}</p>})}
                <Show when=move ||mutation_error.with(|v|v.as_ref()==Some(&id.get_value()))><p class="jds-hint jds-hint--error" role="alert">"This notification could not be marked read."</p></Show>
            </div>
            <span class="notifications-row__date">{date}</span>
            {unread.then(||view!{<div class="notifications-row__action">
                <IconButton aria_label=label disabled=Signal::derive(move ||loading.get() ||pending.get().is_some()) on_click=Callback::new(move |_|mark.run(id.get_value()))><Icon svg=icons::CHECK name="check" size=18/></IconButton>
            </div>})}
        </li>
    }
}
