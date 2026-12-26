//! The title row every settings pane opens with, so they all share one size and position.

use leptos::prelude::*;
use moss_module_ui::{Button, ButtonVariant};

use crate::frame::{Icon, Navigate};
use crate::icons;

/// `back` and `parent` name the page this one belongs to: `back` loads it afresh, `parent`
/// opens it in place. Without either the arrow shows only on a phone, where the settings index
/// is its own screen.
#[component]
pub fn PaneHead(
    #[prop(into)] title: Signal<String>,
    #[prop(optional)] back: Option<(&'static str, &'static str)>,
    #[prop(optional)] parent: Option<(String, String)>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    let navigate = use_context::<Navigate>().map(|n| n.0);
    let class = if back.is_some() || parent.is_some() {
        "pane-head pane-head--sub"
    } else {
        "pane-head"
    };
    // A module page reads its address once, when it loads, so its back link is a full load.
    let in_place = back.is_none();
    let (href, label) = back
        .map(|(href, label)| (href.to_string(), label.to_string()))
        .or(parent)
        .unwrap_or_else(|| ("/settings".into(), "All settings".into()));
    let target = href.clone();
    view! {
        <header class=class>
            <a
                class="jds-iconbtn pane-head__back"
                href=href
                aria-label=label
                on:click=move |event: leptos::ev::MouseEvent| {
                    let Some(navigate) = navigate else { return };
                    if !in_place || event.ctrl_key() || event.meta_key() || event.shift_key() {
                        return;
                    }
                    event.prevent_default();
                    navigate.run(target.clone());
                }
            >
                <Icon svg=icons::ARROW_LEFT name="arrow-left" size=18 />
            </a>
            <h1 class="pane__title pane-head__title">{move || title.get()}</h1>
            {children.map(|actions| view! { <div class="pane-head__actions">{actions()}</div> })}
        </header>
    }
}

/// The module pages under Settings / Modules lead back to the module list.
pub const MODULES: (&str, &str) = ("/settings/modules", "Modules");

fn reload_page() {
    let _ = window().location().reload();
}

/// A page that could not load, with a way to load it again. `detail` is the server's own reason.
/// Without `on_retry` the whole page reloads.
#[component]
pub fn LoadFailed(
    #[prop(into)] message: String,
    #[prop(optional, into)] detail: Option<String>,
    #[prop(optional)] on_retry: Option<Callback<()>>,
) -> impl IntoView {
    let title = message.trim_end_matches('.').to_string();
    view! {
        <div class="jds-empty" role="alert">
            <div class="jds-empty__title">{title}</div>
            {detail.map(|text| view! { <div class="jds-empty__sub">{text}</div> })}
            <div class="jds-empty__actions">
                <Button
                    variant=ButtonVariant::Secondary
                    on_click=Callback::new(move |_| on_retry.map_or_else(reload_page, |retry| retry.run(())))
                >
                    "Try again"
                </Button>
            </div>
        </div>
    }
}

/// One failure line inside a section, with "Try again" at its end.
#[component]
pub fn RetryLine(
    #[prop(into)] message: String,
    on_retry: Callback<()>,
    #[prop(optional, into)] disabled: Signal<bool>,
) -> impl IntoView {
    view! {
        <p class="jds-hint jds-hint--error" role="alert">
            {format!("{message} ")}
            <button
                type="button"
                class="jds-btn jds-btn--link"
                disabled=disabled
                on:click=move |_| on_retry.run(())
            >
                "Try again"
            </button>
        </p>
    }
}

/// The rows of one section while they load, or a line to load them again when they did not.
/// `what` is lower case, as in "release notes".
#[component]
pub fn SectionWait(what: &'static str, #[prop(into)] failed: Signal<bool>) -> impl IntoView {
    let capital = what
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + &what[first.len_utf8()..])
        .unwrap_or_default();
    view! {
        <Show
            when=move || failed.get()
            fallback=move || view! { <p class="jds-load" role="status">{format!("Loading {what}")}</p> }
        >
            <RetryLine
                message=format!("{capital} could not be loaded.")
                on_retry=Callback::new(move |_| reload_page())
            />
        </Show>
    }
}
