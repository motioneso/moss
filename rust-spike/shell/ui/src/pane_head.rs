//! The title row every settings pane opens with, so they all share one size and position.

use leptos::prelude::*;
use moss_module_ui::{Button, ButtonVariant, EmptyState};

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

/// A settings page or section that could not load, with a way to load it again.
#[component]
pub fn LoadFailed(#[prop(into)] message: String) -> impl IntoView {
    let title = message.trim_end_matches('.').to_string();
    view! {
        <div role="alert">
            <EmptyState title=title>
                <Button
                    variant=ButtonVariant::Secondary
                    on_click=Callback::new(move |_| {
                        let _ = window().location().reload();
                    })
                >
                    "Try again"
                </Button>
            </EmptyState>
        </div>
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
            <p class="jds-hint jds-hint--error" role="alert">
                {format!("{capital} could not be loaded. ")}
                <button
                    type="button"
                    class="jds-btn jds-btn--link"
                    on:click=move |_| {
                        let _ = window().location().reload();
                    }
                >
                    "Try again"
                </button>
            </p>
        </Show>
    }
}
