//! The Settings page: the index on the left, the chosen pane on the right.
//!
//! The server decides which panes this person sees (`ShellView::settings`). Hiding a pane is
//! not the guard; every admin pane's routes refuse members on the server too.
//!
//! AI, Modules, Updates and the You panes are Leptos screens. Your data, Sharing and Backups
//! are server fragments with their own scripts. Their scripts declare top-level names, so a
//! document runs them once: after one has loaded, leaving the pane is a full page load.

use gloo_net::http::Request;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_shell_contract::settings::{pane_for_path, SettingsGroup, SettingsPane};
use wasm_bindgen::JsCast;

use crate::frame::{Icon, Navigate, NotPortedYet};
use crate::icons;
use crate::pane_head::PaneHead;

const LOADED_FLAG: &str = "mossSettingsPaneLoaded";

/// The module settings page open at this address, or the one belonging to `module`.
pub fn module_pane<'a>(
    groups: &'a [SettingsGroup],
    matches: impl Fn(&SettingsPane) -> bool,
) -> Option<&'a SettingsPane> {
    groups
        .iter()
        .flat_map(|g| g.panes.iter())
        .find(|p| p.slug.starts_with("module-") && matches(p))
}

/// True once a fragment pane's scripts have run in this document.
pub fn pane_scripts_loaded() -> bool {
    js_sys::Reflect::get(&window(), &LOADED_FLAG.into()).is_ok_and(|v| v.is_truthy())
}

fn in_app() -> bool {
    js_sys::Reflect::get(&window(), &"mossApp".into()).is_ok_and(|v| v.is_truthy())
}

fn replace_url(to: &str) {
    let _ = window()
        .history()
        .and_then(|h| h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(to)));
}

fn is_fragment(slug: &str) -> bool {
    matches!(slug, "data" | "sharing" | "backups")
}

#[component]
pub fn SettingsPage(groups: Vec<SettingsGroup>, path: String) -> impl IntoView {
    let navigate = use_context::<Navigate>().map(|n| n.0);
    let go = move |to: String| match navigate {
        Some(cb) => cb.run(to),
        None => {
            let _ = window().location().assign(&to);
        }
    };

    let app = in_app();
    let groups: Vec<SettingsGroup> = groups
        .into_iter()
        .filter(|g| app || !g.desktop_only)
        .collect();
    let open: Vec<String> = groups
        .iter()
        .flat_map(|g| g.panes.iter())
        .filter(|p| p.href.starts_with('/'))
        .map(|p| p.slug.clone())
        .collect();

    // Only admins are offered People, so it doubles as the admin flag for Devices.
    let admin = open.iter().any(|s| s == "people");
    // A module's settings page is a pane whose address the server lists beside the others.
    let module_pane = module_pane(&groups, |p| p.opens(&path)).cloned();
    let wanted = pane_for_path(&path).flatten();
    // Old links and panes this person cannot open settle on a real address.
    if path.trim_end_matches('/') == "/settings/export" {
        replace_url("/settings/data");
    }
    if let Some(slug) = wanted {
        if !open.iter().any(|s| s == slug) {
            replace_url("/settings");
            request_animation_frame(move || go("/settings".into()));
            return ().into_any();
        }
    }
    // A bare /settings shows the index alone on a phone and the first pane beside it on desktop.
    let bare = wanted.is_none() && module_pane.is_none();
    let shown = module_pane
        .as_ref()
        .map(|p| p.slug.clone())
        .or_else(|| wanted.map(str::to_string))
        .or_else(|| open.first().cloned());

    let nav = groups
        .iter()
        .map(|group| {
            let items = group
                .panes
                .iter()
                .map(|pane| {
                    let active = shown.as_deref() == Some(pane.slug.as_str());
                    let class = if active {
                        "set2__navitem settings-nav__item is-active"
                    } else {
                        "set2__navitem settings-nav__item"
                    };
                    let href = pane.href.clone();
                    let target = pane.href.clone();
                    view! {
                        <a
                            class=class
                            href=href
                            aria-current=active.then_some("page")
                            on:click=move |event: leptos::ev::MouseEvent| {
                                // The desktop app opens its own screens from moss-app links.
                                if !target.starts_with('/') || event.ctrl_key() || event.meta_key() || event.shift_key() {
                                    return;
                                }
                                event.prevent_default();
                                go(target.clone());
                            }
                        >
                            <Icon svg=icons::by_name(&pane.icon) name=pane.icon.clone() size=17 class="ic" />
                            <span class="lbl">{pane.label.clone()}</span>
                            <span class="settings-nav__chev">
                                <Icon svg=icons::CHEVRON_RIGHT name="chevron-right" size=16 />
                            </span>
                        </a>
                    }
                })
                .collect_view();
            view! {
                <div class="settings-nav__group">
                    <p class="set2__navgroup settings-nav__label">{group.label.clone()}</p>
                    {items}
                </div>
            }
        })
        .collect_view();

    let pane = match shown.as_deref() {
        Some("profile") => view! { <crate::you_settings::ProfilePane /> }.into_any(),
        Some("appearance") => view! { <crate::you_settings::AppearancePane /> }.into_any(),
        Some("assistant") => view! { <crate::you_assistant::AssistantPane /> }.into_any(),
        Some("alerts") => view! { <crate::you_assistant::AlertsPane /> }.into_any(),
        Some("activity") => view! { <crate::you_activity::ActivityPane /> }.into_any(),
        Some("whatsnew") => view! { <crate::you_activity::WhatsNewPane /> }.into_any(),
        Some("log") => view! { <crate::you_activity::ServerLogPane /> }.into_any(),
        Some("people") => view! { <crate::server_people::PeoplePane /> }.into_any(),
        Some("devices") => {
            view! { <crate::server_people::DevicesPane is_admin=admin /> }.into_any()
        }
        Some("ai") => view! { <crate::ai_settings::AiSettings /> }.into_any(),
        Some("updates") => view! { <crate::server_updates::UpdatesPane /> }.into_any(),
        Some("modules") => match path.trim_end_matches('/') {
            "/settings/modules" => view! { <crate::modules_page::ModulesPage /> }.into_any(),
            "/settings/modules/registries" => {
                view! { <crate::module_registries::RegistriesPage /> }.into_any()
            }
            "/settings/modules/local" => {
                view! { <crate::module_trust::LocalPackagePage is_admin=admin /> }.into_any()
            }
            _ => view! { <NotPortedYet /> }.into_any(),
        },
        Some(slug) if is_fragment(slug) => {
            let title = groups
                .iter()
                .flat_map(|g| g.panes.iter())
                .find(|p| p.slug == slug)
                .map(|p| p.label.clone())
                .unwrap_or_default();
            let slug = slug.to_string();
            view! { <PaneHead title=title /> <FragmentPane slug=slug /> }.into_any()
        }
        _ => match module_pane {
            Some(pane) => view! { <ModulePane pane path=path.clone() /> }.into_any(),
            None => ().into_any(),
        },
    };

    if let Some(slug) = shown.filter(|s| crate::setup_steps::is_step(s)) {
        return view! { <crate::setup_steps::SetupScreen slug=slug>{pane}</crate::setup_steps::SetupScreen> }
            .into_any();
    }

    request_animation_frame(show_current);

    view! {
        <div class="settings-frame" data-view=if bare { "index" } else { "pane" }>
            <nav class="settings-nav" aria-label="Settings">{nav}</nav>
            <div class="settings-pane">
                {pane}
            </div>
        </div>
    }
    .into_any()
}

/// Scrolls the index just far enough to show the open pane's entry.
fn show_current() {
    let Some(item) = web_sys::window().and_then(|w| w.document()).and_then(|d| {
        d.query_selector(".settings-nav__item.is-active")
            .ok()
            .flatten()
    }) else {
        return;
    };
    let options = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&options, &"block".into(), &"nearest".into());
    if let Some(scroll) = js_sys::Reflect::get(&item, &"scrollIntoView".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
    {
        let _ = scroll.call1(&item, &options);
    }
}

/// A module's settings page under the same title every other pane has. One of its further
/// pages gets its own title and an arrow back to the first.
#[component]
fn ModulePane(pane: SettingsPane, path: String) -> impl IntoView {
    let module = pane.slug.trim_start_matches("module-");
    let sub = pane.page(&path).cloned();
    let href = sub.as_ref().map_or(&pane.href, |s| &s.href);
    let src = format!(
        "/module-frame?module={}&path={}",
        js_sys::encode_uri_component(module),
        js_sys::encode_uri_component(href)
    );
    // The Scratchpad settings tell the shell about a new shortcut, from this frame alone.
    let id = (module == "scratchpad").then_some("scratchpad-settings-frame");
    let title = sub.as_ref().map_or(&pane.label, |s| &s.label).clone();
    let head = if sub.is_some() {
        view! { <PaneHead title=title.clone() parent=(pane.href, pane.label) /> }.into_any()
    } else {
        view! { <PaneHead title=title.clone() /> }.into_any()
    };
    view! {
        <div class="settings-module">
            {head}
            <iframe id=id class="module-screen" title=title src=src></iframe>
        </div>
    }
}

/// Loads a server-rendered pane, then its stylesheets and scripts, in order.
#[component]
fn FragmentPane(slug: String) -> impl IntoView {
    let host = NodeRef::<html::Div>::new();
    let problem = RwSignal::new(None::<&'static str>);
    let started = StoredValue::new(false);
    Effect::new(move |_| {
        let Some(el) = host.get() else { return };
        if started.get_value() {
            return;
        }
        started.set_value(true);
        let slug = slug.clone();
        spawn_local(async move {
            let response = match Request::get(&format!("/settings-pane/{slug}")).send().await {
                Ok(r) => r,
                Err(_) => return problem.set(Some("This setting could not be loaded.")),
            };
            // A signed-out request is redirected to the sign-in page.
            if response.redirected() {
                let _ = window().location().assign("/sign-in");
                return;
            }
            match response.status() {
                200 => {}
                401 => {
                    let _ = window().location().assign("/sign-in");
                    return;
                }
                403 => return problem.set(Some("Only an administrator can open this.")),
                _ => return problem.set(Some("This setting could not be loaded.")),
            }
            let Ok(text) = response.text().await else {
                return problem.set(Some("This setting could not be loaded."));
            };
            // The person may have moved to another pane while this one loaded.
            if !el.is_connected() {
                return;
            }
            el.set_inner_html(&text);

            // Only a real pane carries its asset list. Anything else, such as the app page
            // served for a pane this server does not run, is cleared.
            match el.first_element_child() {
                Some(root) if root.has_attribute("data-pane-scripts") => run_assets(&root),
                _ => {
                    el.set_inner_html("");
                    problem.set(Some("This setting could not be loaded."));
                }
            }
        });
    });
    view! {
        {move || problem.get().map(|text| view! {
            <div class="jds-empty"><div class="jds-empty__title">{text}</div></div>
        })}
        <div class="settings-fragment" node_ref=host></div>
    }
}

fn run_assets(root: &web_sys::Element) {
    let document = document();
    let list = |name: &str| {
        root.get_attribute(name)
            .unwrap_or_default()
            .split_whitespace()
            // Same-origin paths only.
            .filter(|path| path.starts_with('/') && !path.starts_with("//"))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    if let Some(head) = document.head() {
        for href in list("data-pane-styles") {
            let present = document
                .query_selector(&format!("link[rel=\"stylesheet\"][href=\"{href}\"]"))
                .ok()
                .flatten()
                .is_some();
            if present {
                continue;
            }
            if let Ok(link) = document.create_element("link") {
                let _ = link.set_attribute("rel", "stylesheet");
                let _ = link.set_attribute("href", &href);
                let _ = head.append_child(&link);
            }
        }
    }
    let Some(body) = document.body() else { return };
    let _ = js_sys::Reflect::set(&window(), &LOADED_FLAG.into(), &true.into());
    for src in list("data-pane-scripts") {
        if let Ok(script) = document.create_element("script") {
            let _ = script.set_attribute("src", &src);
            // Injected scripts run as they arrive unless told to keep their order.
            let _ = js_sys::Reflect::set(script.unchecked_ref(), &"async".into(), &false.into());
            let _ = body.append_child(&script);
        }
    }
}
