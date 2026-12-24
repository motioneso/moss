//! App frame: sidebar navigation, top bar, the page area and the chat drawer slot.
//! Markup and class names follow `apps/web/src/shell/app-shell.tsx` and `shell-nav.tsx`.

use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_shell_contract::{settings::pane_for_path, NavLink, ShellView};
use wasm_bindgen::{closure::Closure, JsCast};

use crate::{api, chat::ChatDrawer, focus, icons, today::TodayPage};

/// In-app navigation for links rendered below the frame.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Navigate(pub Callback<String>);

/// Opens the chat drawer directly to a specific agent coordinator or task chat.
#[derive(Clone, Copy)]
pub struct OpenAgentChat(pub Callback<crate::agents_drawer::ActiveAgentChat>);

const WIDE_QUERY: &str = "(min-width: 1280px)";
const PHONE_QUERY: &str = "(max-width: 720px)";
const NAV_STORAGE_KEY: &str = "jarvis.nav:v1";

#[component]
pub fn Icon(
    svg: &'static str,
    #[prop(into)] name: String,
    #[prop(default = 24)] size: u32,
    #[prop(optional, into)] class: String,
) -> impl IntoView {
    let classes = if class.is_empty() {
        format!("lucide lucide-{name}")
    } else {
        format!("lucide lucide-{name} {class}")
    };
    view! {
        <svg
            xmlns="http://www.w3.org/2000/svg"
            width=size
            height=size
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            class=classes
            aria-hidden="true"
            inner_html=svg
        ></svg>
    }
}

#[component]
pub fn BrandMark(#[prop(default = 24)] size: u32) -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" width=size height=size fill="none" aria-hidden="true" inner_html=icons::BRAND_MARK></svg>
    }
}

/// The briefing reader. Today links to it, so it has no sidebar entry.
const BRIEFING: &str = "/briefing";

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

/// A signal that follows a CSS media query.
fn media_signal(query: &'static str) -> ReadSignal<bool> {
    let list = window().match_media(query).ok().flatten();
    let (matches, set_matches) = signal(list.as_ref().map(|l| l.matches()).unwrap_or(false));
    if let Some(list) = list {
        let watched = list.clone();
        let on_change = Closure::<dyn Fn()>::new(move || set_matches.set(watched.matches()));
        list.set_onchange(Some(on_change.as_ref().unchecked_ref()));
        on_change.forget();
    }
    matches
}

fn current_url() -> String {
    let location = window().location();
    format!(
        "{}{}",
        location.pathname().unwrap_or_default(),
        location.search().unwrap_or_default()
    )
}

/// The `focus` preset in the address, if it is a short lowercase word. The module decides
/// whether it knows the preset.
fn focus_of(search: &str) -> String {
    let query = search.trim_start_matches('?');
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("focus="))
        .filter(|v| !v.is_empty() && v.len() <= 20 && v.bytes().all(|b| b.is_ascii_lowercase()))
        .unwrap_or_default()
        .to_string()
}

fn current_focus() -> String {
    focus_of(&window().location().search().unwrap_or_default())
}

fn current_path() -> String {
    let path = window()
        .location()
        .pathname()
        .unwrap_or_else(|_| "/".into());
    // Mac and Android apps already in the field open the old approval address. It now lands on
    // Meetings, which keeps the one-time code after the "#" and asks for the approval.
    if path == "/link/trail-marker" {
        let to = format!(
            "/meetings{}",
            window().location().hash().unwrap_or_default()
        );
        let _ = window()
            .history()
            .and_then(|h| h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&to)));
        return "/meetings".into();
    }
    if path == "/" || path.is_empty() {
        let _ = window().history().and_then(|h| {
            h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some("/today"))
        });
        "/today".into()
    } else {
        path
    }
}

fn load_nav_rail() -> bool {
    window()
        .local_storage()
        .ok()
        .flatten()
        .and_then(|s| s.get_item(NAV_STORAGE_KEY).ok().flatten())
        .is_some_and(|v| v.trim() == "rail")
}

fn save_nav_rail(rail: bool) {
    if let Some(storage) = window().local_storage().ok().flatten() {
        let _ = storage.set_item(NAV_STORAGE_KEY, if rail { "rail" } else { "expanded" });
    }
}

/// "Sat · Nov 7", the shape the current top bar shows under Today.
fn today_subtitle() -> String {
    let now = js_sys::Date::new_0();
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} · {} {}",
        DAYS[now.get_day() as usize],
        MONTHS[now.get_month() as usize],
        now.get_date()
    )
    .to_uppercase()
}

async fn pause(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[component]
pub fn App() -> impl IntoView {
    let shell = RwSignal::new(None::<Result<ShellView, String>>);
    let modules = RwSignal::new(Vec::<api::ModuleNav>::new());
    let install_failed = RwSignal::new(false);
    spawn_local(async move {
        match api::shell().await {
            Ok(view) => {
                crate::dates::set_clock(view.account.twelve_hour_clock);
                shell.set(Some(Ok(view)));
            }
            Err(error) => {
                shell.set(Some(Err(error)));
                return;
            }
        }
        // First-start module installation can outlast the shell request. Publish the
        // shell first, then update its navigation without remounting the chat drawer.
        let (links, failed) = api::module_navigation_state().await;
        modules.set(links);
        install_failed.set(failed);
        // The server retries a failed install by itself. Reload once it reports success.
        while install_failed.get_untracked() {
            pause(30_000).await;
            let (_, failed) = api::module_navigation_state().await;
            if !failed {
                let _ = window().location().reload();
                break;
            }
        }
    });

    view! {
        {move || match shell.get() {
            None => view! { <div class="loading-screen" aria-busy="true"></div> }.into_any(),
            Some(Err(error)) => view! {
                <main class="auth-screen">
                    <crate::pane_head::LoadFailed message="Moss could not be loaded" detail=error />
                </main>
            }.into_any(),
            Some(Ok(view)) => view! {
                {move || install_failed.get().then(|| view! {
                    <p class="install-banner" role="alert">
                        "Default modules could not be installed. Moss will try again; the server log has the reason."
                    </p>
                })}
                <Frame shell=view modules=modules.read_only() />
            }.into_any(),
        }}
    }
}

/// Puts installed modules' links into the navigation. A link whose path the shell already
/// lists is replaced in place; the others go in a "Modules" section at the end.
fn merge_modules(
    mut view: ShellView,
    modules: Vec<api::ModuleNav>,
) -> (ShellView, Vec<api::ModuleNav>) {
    let mut extra = Vec::new();
    for m in &modules {
        let link = NavLink {
            path: m.path.clone(),
            label: m.label.clone(),
            icon: m.icon.clone(),
            unread: 0,
        };
        let existing = view
            .nav
            .iter_mut()
            .flat_map(|s| s.links.iter_mut())
            .find(|l| l.path == m.path);
        match existing {
            Some(slot) => *slot = link,
            None => extra.push(link),
        }
    }
    if !extra.is_empty() {
        view.nav.insert(
            view.nav.len(),
            moss_shell_contract::NavSection {
                label: Some("Modules".into()),
                links: extra,
            },
        );
    }
    (view, modules)
}

#[component]
fn Frame(shell: ShellView, modules: ReadSignal<Vec<api::ModuleNav>>) -> impl IntoView {
    let wide = media_signal(WIDE_QUERY);
    let phone = media_signal(PHONE_QUERY);
    let path = RwSignal::new(current_path());
    let focus = RwSignal::new(current_focus());
    let rail = RwSignal::new(load_nav_rail());
    let mobile_nav_open = RwSignal::new(false);
    let chat_open = RwSignal::new(false);
    let scratchpad_open = RwSignal::new(false);
    let chat_expanded_wish = RwSignal::new(false);
    let chat_unread = RwSignal::new(shell.chat_unread);
    let active_agent = RwSignal::new(None::<crate::agents_drawer::ActiveAgentChat>);

    let dock_chat = Memo::new(move |_| wide.get() && !scratchpad_open.get());
    let expanded = Memo::new(move |_| {
        chat_expanded_wish.get() && dock_chat.get() && chat_open.get() && !phone.get()
    });

    let on_pop = Closure::<dyn Fn()>::new(move || {
        if crate::settings_page::pane_scripts_loaded() {
            let _ = window().location().reload();
            return;
        }
        path.set(current_path());
        focus.set(current_focus());
    });
    window().set_onpopstate(Some(on_pop.as_ref().unchecked_ref()));
    on_pop.forget();

    let nav_ref = NodeRef::<html::Aside>::new();
    let open_nav_button = NodeRef::<html::Button>::new();

    let navigate = move |to: String| {
        if crate::settings_page::pane_scripts_loaded() {
            let _ = window().location().assign(&to);
            return;
        }
        let route = to.split('?').next().unwrap_or_default().to_string();
        if current_url() != to {
            let _ = window()
                .history()
                .and_then(|h| h.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&to)));
        }
        focus.set(focus_of(to.split_once('?').map_or("", |(_, q)| q)));
        path.set(route);
        if mobile_nav_open.get_untracked() {
            if let Some(button) = open_nav_button.get_untracked() {
                let _ = button.focus();
            }
        }
        mobile_nav_open.set(false);
        chat_expanded_wish.set(false);
    };

    provide_context(Navigate(Callback::new(navigate)));
    provide_context(OpenAgentChat(Callback::new(move |chat| {
        if phone.get_untracked() {
            scratchpad_open.set(false);
        }
        active_agent.set(Some(chat));
        chat_open.set(true);
        chat_unread.set(0);
    })));
    moss_module_ui::ActionStore::provide();

    let chat_button = NodeRef::<html::Button>::new();

    // Closing the phone navigation by hand returns focus to the menu button.
    let close_nav = move || {
        mobile_nav_open.set(false);
        if let Some(button) = open_nav_button.get_untracked() {
            let _ = button.focus();
        }
    };
    Effect::new(move |_| {
        if mobile_nav_open.get() {
            request_animation_frame(move || {
                if let Some(nav) = nav_ref.get_untracked() {
                    focus::focus_first(&nav);
                }
            });
        }
    });
    let on_nav_keydown = move |event: ev::KeyboardEvent| {
        if !mobile_nav_open.get_untracked() {
            return;
        }
        match event.key().as_str() {
            "Escape" => {
                event.prevent_default();
                event.stop_propagation();
                close_nav();
            }
            "Tab" => {
                if let Some(nav) = nav_ref.get_untracked() {
                    focus::trap_tab(&event, &nav);
                }
            }
            _ => {}
        }
    };

    let settings_groups = StoredValue::new(shell.settings.clone());
    let in_settings = move |current: &str| {
        pane_for_path(current).is_some()
            || settings_groups.with_value(|g| {
                crate::settings_page::module_pane(g, |p| p.opens(current)).is_some()
            })
    };
    let settings_href = move || {
        let current = path.get();
        let module = if current == BRIEFING {
            "briefings".to_string()
        } else {
            modules
                .get()
                .into_iter()
                .find(|m| m.path == current)?
                .module
        };
        settings_groups.with_value(|g| {
            crate::settings_page::module_pane(g, |p| p.slug == format!("module-{module}"))
                .map(|p| p.href.clone())
        })
    };
    let base_shell = shell.clone();
    let nav = Memo::new(move |_| merge_modules(base_shell.clone(), modules.get()).0.nav);
    let title = move || {
        let current = path.get();
        if in_settings(&current) {
            return "Settings".to_string();
        }
        if current == "/agents" || current.starts_with("/agents/") {
            return "Agents".to_string();
        }
        if current == BRIEFING {
            return "Briefing".to_string();
        }
        nav.get()
            .into_iter()
            .flat_map(|section| section.links)
            .find(|l| l.path == current)
            .map(|l| l.label.clone())
            .unwrap_or_else(|| "Moss".into())
    };
    let subtitle = move || {
        let mut text = if path.get() == "/today" {
            today_subtitle()
        } else {
            String::new()
        };
        if shell.sample_data {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str("SAMPLE DATA");
        }
        text
    };
    let assistant_name = shell.assistant_name.clone();
    let chat_label = format!("Chat with {assistant_name}");
    let account = shell.account.clone();
    let account_is_admin = account.is_admin;
    let notice_unread = RwSignal::new(account.unread_notifications);
    provide_context(crate::notifications::NotificationUnread(notice_unread));
    // The desktop app marks its server pages so the menu can offer Switch server.
    let in_app = js_sys::Reflect::get(&window(), &"mossApp".into())
        .map(|v| v.is_truthy())
        .unwrap_or(false);
    let account_menu_open = RwSignal::new(false);
    let account_name = RwSignal::new(account.display_name.clone());
    provide_context(crate::you_settings::AccountName(account_name));
    crate::you_settings::load_appearance();
    let initial = move || account_name.get().chars().next().unwrap_or('?').to_string();

    let on_toggle_chat = move |_| {
        if chat_open.get_untracked() {
            chat_open.set(false);
            chat_expanded_wish.set(false);
        } else {
            if phone.get_untracked() {
                scratchpad_open.set(false);
            }
            chat_open.set(true);
            chat_unread.set(0);
        }
    };

    view! {
        <div
            class="app-frame"
            data-nav=move || if rail.get() { "rail" } else { "expanded" }
            data-chat-expanded=move || expanded.get().then_some("true")
        >
            <aside
                id="moss-main-navigation"
                inert=move || phone.get() && scratchpad_open.get()
                class=move || if mobile_nav_open.get() { "sidebar open" } else { "sidebar" }
                role=move || mobile_nav_open.get().then_some("dialog")
                aria-modal=move || mobile_nav_open.get().then_some("true")
                aria-label=move || mobile_nav_open.get().then_some("Navigation")
                node_ref=nav_ref
                on:keydown=on_nav_keydown
            >
                <div class="brand-row">
                    <div class="brand-lockup">
                        <span class="brand-mark"><BrandMark /></span>
                        <span class="brand-wordmark">"Moss"</span>
                    </div>
                    <Show when=move || mobile_nav_open.get()>
                        <span class="sidebar-mobile-close">
                            <button
                                type="button"
                                class="jds-iconbtn"
                                aria-label="Close navigation"
                                on:click=move |_| close_nav()
                            >
                                <Icon svg=icons::X name="x" />
                            </button>
                        </span>
                    </Show>
                    <span class="nav-collapse">
                        <button
                            type="button"
                            class="jds-iconbtn"
                            aria-expanded=move || if rail.get() { "false" } else { "true" }
                            aria-label=move || if rail.get() { "Expand navigation" } else { "Collapse navigation" }
                            title=move || if rail.get() { "Expand navigation" } else { "Collapse navigation" }
                            on:click=move |_| {
                                let next = !rail.get_untracked();
                                rail.set(next);
                                save_nav_rail(next);
                            }
                        >
                            {move || if rail.get() {
                                view! { <Icon svg=icons::CHEVRONS_RIGHT name="chevrons-right" /> }
                            } else {
                                view! { <Icon svg=icons::CHEVRONS_LEFT name="chevrons-left" /> }
                            }}
                        </button>
                    </span>
                </div>
                <nav class="module-nav" aria-label="Main">
                    {move || nav.get().into_iter().map(|section| view! {
                        <div class="nav-group">
                            {section.label.map(|label| view! { <p class="nav-group__label">{label}</p> })}
                            {section.links.into_iter().map(|link| {
                                let href = link.path.clone();
                                let target = link.path.clone();
                                let active = {
                                    let p = link.path.clone();
                                    move || {
                                        let current = path.get();
                                        current == p
                                            || (p == "/agents" && current.starts_with("/agents/"))
                                            || (p == "/settings" && in_settings(&current))
                                    }
                                };
                                let active_class = active.clone();
                                view! {
                                    <a
                                        href=href
                                        class=move || if active_class() { "module-link active" } else { "module-link" }
                                        aria-current=move || active().then_some("page")
                                        title=link.label.clone()
                                        on:click=move |event: ev::MouseEvent| {
                                            if event.ctrl_key() || event.meta_key() || event.shift_key() { return; }
                                            event.prevent_default();
                                            navigate(target.clone());
                                        }
                                    >
                                        <Icon svg=icons::by_name(&link.icon) name=link.icon.clone() size=17 />
                                        <span class="module-link__label">{link.label.clone()}</span>
                                        {if link.path == "/notifications" {
                                            (move || (notice_unread.get() > 0).then(|| view! {
                                                <span class="jds-badge-count">{notice_unread.get()}</span>
                                            })).into_any()
                                        } else {
                                            (link.unread > 0).then(|| view! { <span class="jds-badge-count">{link.unread}</span> }).into_any()
                                        }}
                                    </a>
                                }
                            }).collect_view()}
                        </div>
                    }).collect_view()}
                </nav>
                <div class="rail-foot">
                    <div
                        class="jds-menu jds-menu--content shell-account-menu"
                        on:keydown=move |ev: ev::KeyboardEvent| {
                            if ev.key() == "Escape" { account_menu_open.set(false); }
                        }
                    >
                        <button
                            type="button"
                            class="jds-menu__trigger jds-menu__trigger--content"
                            aria-label="Account menu"
                            aria-haspopup="menu"
                            aria-expanded=move || if account_menu_open.get() { "true" } else { "false" }
                            title="Account and settings"
                            on:click=move |_| account_menu_open.update(|open| *open = !*open)
                        >
                            <span class="jds-avatar jds-avatar--sm" aria-hidden="true">{initial}</span>
                            <span class="jds-usermenu__id">
                                <span class="jds-usermenu__nm">{move || account_name.get()}</span>
                            </span>
                            <Icon svg=icons::CHEVRON_UP name="chevron-up" size=16 />
                        </button>
                        <Show when=move || account_menu_open.get()>
                            <div class="jds-menu__list jds-menu__list--top" role="menu">
                                {account_items(in_app).into_iter().map(|(label, to)| view! {
                                    <button
                                        type="button"
                                        role="menuitem"
                                        on:click=move |_| {
                                            account_menu_open.set(false);
                                            if to.starts_with('/') {
                                                navigate(to.to_string());
                                            } else {
                                                let _ = window().location().set_href(to);
                                            }
                                        }
                                    >
                                        {label}
                                    </button>
                                }).collect_view()}
                                <button
                                    type="button"
                                    role="menuitem"
                                    on:click=move |_| {
                                        account_menu_open.set(false);
                                        spawn_local(async {
                                            let _ = match gloo_net::http::Request::post("/api/auth/sign-out")
                                                .header("content-type", "application/json")
                                                .body("{}")
                                            {
                                                Ok(request) => request.send().await.ok(),
                                                Err(_) => None,
                                            };
                                            let _ = window().location().assign("/sign-in");
                                        });
                                    }
                                >
                                    "Sign out"
                                </button>
                            </div>
                        </Show>
                    </div>
                </div>
            </aside>
            <Show when=move || mobile_nav_open.get()>
                <div aria-hidden="true" class="sidebar-scrim" on:click=move |_| close_nav()></div>
            </Show>

            <div class="workspace-area">
                <header class="topbar" hidden=move || expanded.get()>
                    <button
                        aria-label="Open navigation"
                        aria-controls="moss-main-navigation"
                        aria-expanded=move || if mobile_nav_open.get() { "true" } else { "false" }
                        class="icon-button mobile-only"
                        title="Open navigation"
                        type="button"
                        node_ref=open_nav_button
                        on:click=move |_| mobile_nav_open.set(true)
                    >
                        <Icon svg=icons::MENU name="menu" size=20 />
                    </button>
                    <div class="topbar-titles">
                        <div class="topbar-title-row">
                            <span class="topbar-title">{title}</span>
                            {move || settings_href().map(|href| {
                                let target = href.clone();
                                let label = move || format!("{} settings", title());
                                view! {
                                    <a
                                        class="topbar-settings-button"
                                        href=href
                                        aria-label=label
                                        title=label
                                        on:click=move |event: ev::MouseEvent| {
                                            if event.ctrl_key() || event.meta_key() || event.shift_key() { return; }
                                            event.prevent_default();
                                            navigate(target.clone());
                                        }
                                    >
                                        <Icon svg=icons::SETTINGS name="settings" size=17 />
                                    </a>
                                }
                            })}
                        </div>
                        <span class="topbar-subtitle">{subtitle}</span>
                    </div>
                    <div class="topbar-actions">
                        <crate::scratchpad::Scratchpad open=scratchpad_open chat_open=chat_open phone=phone />
                        <button
                            aria-label=chat_label
                            aria-pressed=move || if chat_open.get() { "true" } else { "false" }
                            class=move || if chat_open.get() { "icon-button chat-unread-button active" } else { "icon-button chat-unread-button" }
                            title=format!("Ask {}", shell.assistant_name)
                            type="button"
                            node_ref=chat_button
                            on:click=on_toggle_chat
                        >
                            <Icon svg=icons::MESSAGE_SQUARE name="message-square" size=19 />
                            {move || (!chat_open.get() && chat_unread.get() > 0).then(|| view! {
                                <span class="chat-unread-button__badge">
                                    <span aria-hidden="true">
                                        <span class="jds-badge jds-badge--solid-pine jds-badge--pill">{chat_unread.get()}</span>
                                    </span>
                                </span>
                            })}
                        </button>
                        {move || (!chat_open.get() && chat_unread.get() > 0).then(|| {
                            let n = chat_unread.get();
                            view! {
                                <span class="jds-sr-only">
                                    {format!("{n} unread {}", if n == 1 { "message" } else { "messages" })}
                                </span>
                            }
                        })}
                    </div>
                </header>

                <div inert=move || phone.get() && scratchpad_open.get() class=move || {
                    let mut class = String::from("workspace-body");
                    if dock_chat.get() && chat_open.get() { class.push_str(" workspace-body--docked"); }
                    if expanded.get() { class.push_str(" workspace-body--expanded"); }
                    class
                }>
                    <main class="content-surface" hidden=move || expanded.get()>
                        {move || if in_settings(&path.get()) {
                            view! { <crate::settings_page::SettingsPage groups=settings_groups.get_value() path=path.get() /> }.into_any()
                        } else if path.get() == "/today" {
                            view! { <TodayPage /> }.into_any()
                        } else if path.get() == "/agents" || path.get().starts_with("/agents/") {
                            view! { <crate::agents_pages::AgentsPage path=path.read_only() is_admin=account_is_admin /> }.into_any()
                        } else if path.get() == "/notifications" {
                            view! { <crate::notifications::NotificationsPage assistant_name=assistant_name.clone()/> }.into_any()
                        } else if path.get() == BRIEFING {
                            view! {
                                <iframe class="module-screen" title="Briefing" src="/module-frame?module=briefings&path=%2Fbriefing"></iframe>
                            }.into_any()
                        } else if path.get() == "/modules" {
                            view! { <crate::modules_page::ModulesPage /> }.into_any()
                        } else if let Some(m) = modules.get().into_iter().find(|m| m.path == path.get()) {
                            let mut src = format!(
                                "/module-frame?module={}&path={}",
                                js_sys::encode_uri_component(&m.module),
                                js_sys::encode_uri_component(&m.path)
                            );
                            let wanted = focus.get();
                            if !wanted.is_empty() {
                                src.push_str("&focus=");
                                src.push_str(&wanted);
                            }
                            view! {
                                <iframe class="module-screen" title=m.label.clone() src=src></iframe>
                            }.into_any()
                        } else {
                            view! { <crate::module_detail::ModuleSettingsPage path=path.get()/> }.into_any()
                        }}
                    </main>
                    <ChatDrawer
                        assistant_name=shell.assistant_name.clone()
                        owner_id=shell.account.owner_id.clone()
                        open=chat_open
                        active_agent=active_agent
                        docked=dock_chat
                        expanded=expanded
                        phone=phone
                        on_toggle_expanded=Callback::new(move |_| chat_expanded_wish.update(|v| *v = !*v))
                        on_close=Callback::new(move |_| {
                            chat_open.set(false);
                            chat_expanded_wish.set(false);
                            if let Some(button) = chat_button.get_untracked() {
                                let _ = button.focus();
                            }
                        })
                    />
                </div>
            </div>
            <moss_module_ui::Toasts />
        </div>
    }
}

/// The account menu. Settings panes (data, sharing, backups, updates) open from inside Settings.
fn account_items(in_app: bool) -> Vec<(&'static str, &'static str)> {
    let mut items = vec![
        ("Notifications", "/notifications"),
        ("Settings", "/settings"),
    ];
    if in_app {
        items.push(("Switch server", "moss-app://servers"));
    }
    items
}

#[component]
pub(crate) fn NotPortedYet() -> impl IntoView {
    view! {
        <div class="jds-page">
            <div class="jds-empty jds-empty--page">
                <div class="jds-empty__title">"Not available yet"</div>
                <div class="jds-empty__actions">
                    <a class="jds-btn jds-btn--secondary" href="/today">"Open Today"</a>
                </div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::{account_items, focus_of};

    #[test]
    fn focus_is_a_short_lowercase_word_or_nothing() {
        assert_eq!(focus_of("?focus=atrisk"), "atrisk");
        assert_eq!(focus_of("?a=1&focus=donetoday"), "donetoday");
        assert_eq!(focus_of("?focus=At-Risk"), "");
        assert_eq!(focus_of("?focus="), "");
        assert_eq!(focus_of("?focus=aaaaaaaaaaaaaaaaaaaaaaaaa"), "");
        assert_eq!(focus_of(""), "");
    }

    #[test]
    fn account_menu_holds_only_notifications_settings_and_switch_server() {
        let labels = |app| {
            account_items(app)
                .into_iter()
                .map(|i| i.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(false), ["Notifications", "Settings"]);
        assert_eq!(labels(true), ["Notifications", "Settings", "Switch server"]);
    }
}
