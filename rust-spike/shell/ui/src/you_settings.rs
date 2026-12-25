//! Settings / You: the Profile and Appearance panes.

use gloo_net::http::{Method, RequestBuilder};
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{
    ActionFailure, ActionState, ActionStore, Button, ButtonSize, ButtonType, ButtonVariant,
    Segmented, StoredActionStatus,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::pane_head::{LoadFailed, PaneHead, SectionWait};

const TIMEOUT_MS: u32 = 15_000;

/// Tracks a key's Working state, so a control re-enables when its save ends.
pub(crate) fn busy(store: ActionStore, key: &'static str) -> Signal<bool> {
    Signal::derive(move || matches!(store.state(key).get(), ActionState::Working(_)))
}

/// The signed-in person's display name, shared with the account menu.
#[derive(Clone, Copy)]
pub struct AccountName(pub RwSignal<String>);

#[derive(Deserialize, Clone, PartialEq)]
struct Choice {
    id: String,
    #[serde(alias = "name")]
    label: String,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Locale {
    timezone: String,
    region: String,
    date_format: String,
}

#[derive(Deserialize, Clone, PartialEq)]
struct LocaleView {
    locale: Locale,
    zones: Vec<Choice>,
    regions: Vec<Choice>,
}

#[derive(Deserialize, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskColors {
    #[serde(default)]
    pub working: Option<String>,
    #[serde(default)]
    pub needs_you: Option<String>,
    #[serde(default)]
    pub ready: Option<String>,
    #[serde(default)]
    pub waiting: Option<String>,
}

impl TaskColors {
    fn is_custom(&self) -> bool {
        self.working.is_some()
            || self.needs_you.is_some()
            || self.ready.is_some()
            || self.waiting.is_some()
    }
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Appearance {
    theme: String,
    mode: String,
    #[serde(default)]
    task_colors: TaskColors,
}

#[derive(Deserialize, Clone, PartialEq)]
struct AppearanceView {
    appearance: Appearance,
    themes: Vec<Choice>,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Session {
    id: String,
    is_current: bool,
    last_seen_at: Option<String>,
    device: String,
}

#[derive(Deserialize)]
struct SessionList {
    sessions: Vec<Session>,
}

/// Sends one change. A refusal carries the server's reason; a lost reply is unconfirmed.
pub(crate) async fn send(
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, ActionFailure> {
    send_within(method, path, body, TIMEOUT_MS).await
}

/// `send` for an action the server may take longer than the usual limit to answer.
pub(crate) async fn send_within(
    method: Method,
    path: &str,
    body: Option<Value>,
    timeout_ms: u32,
) -> Result<Value, ActionFailure> {
    let signal = web_sys::AbortSignal::timeout_with_u32(timeout_ms);
    let builder = RequestBuilder::new(path)
        .method(method)
        .abort_signal(Some(&signal));
    let request = match body {
        Some(body) => builder.json(&body),
        None => builder.build(),
    }
    .map_err(|_| ActionFailure::Refused("Change could not be sent".into()))?;
    let response = request
        .send()
        .await
        .map_err(|_| ActionFailure::Unconfirmed)?;
    if !response.ok() {
        return Err(ActionFailure::Refused(
            response
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| {
                    v["error"]
                        .as_str()
                        .or_else(|| v["message"].as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "Change could not be saved".into()),
        ));
    }
    if response.status() == 204 {
        return Ok(Value::Null);
    }
    response
        .json()
        .await
        .map_err(|_| ActionFailure::Unconfirmed)
}

/// Puts a theme and colour mode on the page and remembers them for the next first paint.
pub fn apply_appearance(theme: &str, mode: &str) {
    let window = window();
    let shown = match mode {
        "light" | "dark" => mode.to_string(),
        _ => window
            .match_media("(prefers-color-scheme: dark)")
            .ok()
            .flatten()
            .map(|q| if q.matches() { "dark" } else { "light" })
            .unwrap_or("light")
            .to_string(),
    };
    let theme = if theme.is_empty() || theme == "dark" {
        "light"
    } else {
        theme
    };
    let document = document();
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute("data-theme", theme);
        let _ = root.set_attribute("data-color-mode", &shown);
    }
    if let Ok(Some(meta)) = document.query_selector("meta[name=\"theme-color\"]") {
        let paper = if shown == "dark" {
            "#1c1a16"
        } else {
            "#f2eee4"
        };
        let _ = meta.set_attribute("content", paper);
    }
    if let Ok(Some(storage)) = window.local_storage() {
        let _ = storage.set_item("jarvis.theme:v1", theme);
        let _ = storage.remove_item("jarvis.page-tone:v1");
        let _ = match mode {
            "light" | "dark" => storage.set_item("jarvis.color-mode:v1", mode),
            _ => storage.remove_item("jarvis.color-mode:v1"),
        };
    }
}

fn computed_task_color_hex(var: &str) -> String {
    let raw = document()
        .document_element()
        .and_then(|root| window().get_computed_style(&root).ok().flatten())
        .and_then(|style| style.get_property_value(var).ok())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if raw.len() == 7 && raw.starts_with('#') && raw[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return raw;
    }
    // Parse rgb(r, g, b) if a browser normalises the computed property.
    if let Some(inner) = raw.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if parts.len() == 3 {
            return format!("#{:02x}{:02x}{:02x}", parts[0], parts[1], parts[2]);
        }
    }
    String::new()
}

/// Applies user task dot colour overrides (or removes them to restore theme tokens).
pub fn apply_task_colors(colors: &TaskColors) {
    use wasm_bindgen::JsCast;
    if let Some(root) = document()
        .document_element()
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let style = root.style();
        for (var, value) in [
            ("--jds-task-working", colors.working.as_deref()),
            ("--jds-task-needs-you", colors.needs_you.as_deref()),
            ("--jds-task-ready", colors.ready.as_deref()),
            ("--jds-task-waiting", colors.waiting.as_deref()),
        ] {
            match value {
                Some(hex) => {
                    let _ = style.set_property(var, hex);
                }
                None => {
                    let _ = style.remove_property(var);
                }
            }
        }
    }
    if let Ok(Some(storage)) = window().local_storage() {
        if colors.is_custom() {
            let body = json!({
                "working": colors.working,
                "needsYou": colors.needs_you,
                "ready": colors.ready,
                "waiting": colors.waiting,
            });
            let _ = storage.set_item("jarvis.task-colors:v1", &body.to_string());
        } else {
            let _ = storage.remove_item("jarvis.task-colors:v1");
        }
    }
}

/// Reads the saved appearance and applies it. The frame calls this once at load.
pub fn load_appearance() {
    spawn_local(async {
        if let Ok(view) = crate::api::get_json::<AppearanceView>("/api/me/appearance").await {
            apply_appearance(&view.appearance.theme, &view.appearance.mode);
            apply_task_colors(&view.appearance.task_colors);
        }
    });
}

fn seen_label(stamp: Option<&str>) -> String {
    stamp
        .and_then(|stamp| crate::dates::moment_after("Last active", stamp))
        .unwrap_or_else(|| "Last active unknown".into())
}

#[component]
pub(crate) fn Row(
    #[prop(into)] label: String,
    #[prop(optional, into)] control_id: Option<String>,
    /// Puts a tall control under its label at full width.
    #[prop(optional)]
    wide: bool,
    /// Says under the label why the control cannot be used yet.
    #[prop(optional, into)]
    reason: Signal<Option<&'static str>>,
    children: Children,
) -> impl IntoView {
    let detail = move || {
        reason
            .get()
            .map(|text| view! { <span class="jds-setting__detail">{text}</span> })
    };
    let label = match control_id {
        Some(id) => {
            view! { <label class="jds-setting__label" for=id>{label}{detail}</label> }.into_any()
        }
        None => view! { <span class="jds-setting__label">{label}{detail}</span> }.into_any(),
    };
    view! {
        <div class="jds-setting" class:you-wide=wide>
            {label}
            <div class="jds-setting__control jds-setting__control--stack">{children()}</div>
        </div>
    }
}

#[component]
pub fn ProfilePane() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let account = use_context::<AccountName>();
    let saved_name = RwSignal::new(String::new());
    let name = RwSignal::new(String::new());
    let locale = RwSignal::new(None::<LocaleView>);
    let error = RwSignal::new(None::<String>);

    let load_name = move || {
        spawn_local(async move {
            if let Ok(v) = crate::api::get_json::<Value>("/api/me/profile").await {
                let text = v["name"].as_str().unwrap_or_default().to_string();
                saved_name.set(text.clone());
                name.set(text);
            }
        });
    };
    let load_locale = move || {
        spawn_local(async move {
            match crate::api::get_json::<LocaleView>("/api/me/locale").await {
                Ok(view) => {
                    error.set(None);
                    locale.set(Some(view));
                }
                Err(message) => error.set(Some(message)),
            }
        });
    };
    load_name();
    load_locale();

    let save_name = move || {
        if store.is_busy("profile:name") {
            return;
        }
        let next = name.get_untracked();
        store.working("profile:name", "Saving");
        spawn_local(async move {
            let outcome = send(
                Method::PATCH,
                "/api/me/profile",
                Some(json!({ "name": next })),
            )
            .await;
            let outcome = outcome.map(|v| {
                let kept = v["name"].as_str().unwrap_or_default().to_string();
                saved_name.set(kept.clone());
                name.set(kept.clone());
                if let Some(AccountName(shown)) = account {
                    shown.set(kept);
                }
                "Name saved".to_string()
            });
            store.finish("profile:name", outcome, "Saved", true, "Profile");
        });
    };

    // One locale field per save; the server merges it into the rest.
    let save_locale = move |key: &'static str, field: &'static str, next: String| {
        if store.is_busy(key) {
            return;
        }
        let Some(before) = locale.get_untracked() else {
            return;
        };
        locale.update(|view| {
            if let Some(view) = view {
                match field {
                    "timezone" => view.locale.timezone = next.clone(),
                    "region" => view.locale.region = next.clone(),
                    _ => {
                        view.locale.date_format = next.clone();
                        crate::dates::set_clock(next == "12");
                    }
                }
            }
        });
        store.working(key, "Saving");
        spawn_local(async move {
            let outcome = send(Method::PUT, "/api/me/locale", Some(json!({ field: next }))).await;
            if let Err(ActionFailure::Refused(_)) = outcome {
                crate::dates::set_clock(before.locale.date_format == "12");
                locale.set(Some(before));
            }
            let done = match field {
                "timezone" => "Time zone saved",
                "region" => "Language and region saved",
                _ => "Clock saved",
            };
            store.finish(
                key,
                outcome.map(|_| done.to_string()),
                "Saved",
                true,
                "Profile",
            );
        });
    };
    let check = move |key: &'static str| {
        Callback::new(move |_| {
            store.set(key, ActionState::Idle);
            load_locale();
        })
    };

    let name_busy = busy(store, "profile:name");
    let name_unchanged = Signal::derive(move || name.get().trim() == saved_name.get().trim());

    let locale_rows = move || {
        let Some(view) = locale.get() else {
            return view! {
                <SectionWait what="time and place" failed=Signal::derive(move || error.with(Option::is_some)) />
            }
            .into_any();
        };
        let zone = view.locale.timezone.clone();
        let mut zones = view.zones.clone();
        if !zones.iter().any(|z| z.id == zone) {
            zones.insert(
                0,
                Choice {
                    id: zone.clone(),
                    label: zone.replace('_', " "),
                },
            );
        }
        let region = view.locale.region.clone();
        let clock = Signal::derive(move || {
            locale
                .get()
                .map(|v| v.locale.date_format)
                .unwrap_or_default()
        });
        view! {
            <Row label="Time zone" control_id="you-zone">
                <span class="jds-selectwrap">
                    <select id="you-zone" class="jds-select"
                        prop:value=zone.clone()
                        on:change=move |e| save_locale("profile:timezone", "timezone", event_target_value(&e))>
                        {zones.into_iter().map(|z| {
                            let selected = z.id == zone;
                            view! { <option value=z.id selected=selected>{z.label}</option> }
                        }).collect_view()}
                    </select>
                </span>
                <StoredActionStatus key="profile:timezone"
                    on_retry=Callback::new(move |_| {
                        let zone = locale.get_untracked().map(|v| v.locale.timezone).unwrap_or_default();
                        save_locale("profile:timezone", "timezone", zone);
                    })
                    on_check=check("profile:timezone") />
            </Row>
            <Row label="Clock">
                <Segmented aria_label="Clock" value=clock
                    options=vec![("24".into(), "24 hour".into()), ("12".into(), "12 hour".into())]
                    on_change=Callback::new(move |next| save_locale("profile:clock", "dateFormat", next)) />
                <StoredActionStatus key="profile:clock"
                    on_retry=Callback::new(move |_| save_locale("profile:clock", "dateFormat", clock.get_untracked()))
                    on_check=check("profile:clock") />
            </Row>
            <Row label="Language and region" control_id="you-region">
                <span class="jds-selectwrap">
                    <select id="you-region" class="jds-select"
                        prop:value=region.clone()
                        on:change=move |e| save_locale("profile:region", "region", event_target_value(&e))>
                        {view.regions.into_iter().map(|r| {
                            let selected = r.id == region;
                            view! { <option value=r.id selected=selected>{r.label}</option> }
                        }).collect_view()}
                    </select>
                </span>
                <StoredActionStatus key="profile:region"
                    on_retry=Callback::new(move |_| {
                        let region = locale.get_untracked().map(|v| v.locale.region).unwrap_or_default();
                        save_locale("profile:region", "region", region);
                    })
                    on_check=check("profile:region") />
            </Row>
        }
        .into_any()
    };

    view! {
        <div class="catalog-page you-pane">
            <PaneHead title="Profile" />
            <section class="jds-setting-section" aria-labelledby="you-name-time">
                <div class="jds-setting-section__head">
                    <h2 id="you-name-time" class="jds-setting-section__title">"Name and time"</h2>
                </div>
                <Row label="Display name" control_id="you-name">
                    <form class="you-inline" on:submit=move |e| { e.prevent_default(); save_name(); }>
                        <input id="you-name" class="jds-input" autocomplete="name" maxlength="120"
                            prop:value=move || name.get()
                            on:input=move |e| {
                                name.set(event_target_value(&e));
                                // An edit answers a refusal, so its message goes.
                                if matches!(store.state("profile:name").get_untracked(),
                                    ActionState::Failed { .. }) {
                                    store.set("profile:name", ActionState::Idle);
                                }
                            } />
                        <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary
                            disabled=Signal::derive(move || name_busy.get() || name_unchanged.get())>
                            "Save"
                        </Button>
                    </form>
                    <StoredActionStatus key="profile:name"
                        on_retry=Callback::new(move |_| save_name())
                        on_check=Callback::new(move |_| {
                            store.set("profile:name", ActionState::Idle);
                            load_name();
                        }) />
                </Row>
                {locale_rows}
            </section>
            <Sessions />
        </div>
    }
}

#[component]
fn Sessions() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let sessions = RwSignal::new(None::<Result<Vec<Session>, String>>);
    let load = move || {
        spawn_local(async move {
            let list = crate::api::get_json::<SessionList>("/api/me/sessions").await;
            sessions.set(Some(list.map(|l| l.sessions)));
        });
    };
    load();

    let end = move |key: String, path: String, done: &'static str| {
        if store.is_busy(&key) {
            return;
        }
        store.working(&key, "Signing out");
        spawn_local(async move {
            let outcome = send(Method::DELETE, &path, None).await;
            let ok = outcome.is_ok();
            store.finish(
                &key,
                outcome.map(|_| done.to_string()),
                "Signed out",
                true,
                "Profile",
            );
            if ok {
                load();
            }
        });
    };
    let others = Memo::new(move |_| {
        sessions
            .get()
            .and_then(Result::ok)
            .is_some_and(|list| list.iter().any(|s| !s.is_current))
    });

    view! {
        <section class="jds-setting-section" aria-labelledby="you-sessions">
            <div class="jds-setting-section__head">
                <h2 id="you-sessions" class="jds-setting-section__title">"Where you're signed in"</h2>
                <Show when=move || others.get()>
                    <Button variant=ButtonVariant::Quiet size=ButtonSize::Small
                        disabled=busy(store, "sessions:others")
                        on_click=Callback::new(move |_| end("sessions:others".into(), "/api/me/sessions/others".into(), "Signed out everywhere else"))>
                        "Sign out others"
                    </Button>
                </Show>
            </div>
            <StoredActionStatus key="sessions:others"
                on_retry=Callback::new(move |_| end("sessions:others".into(), "/api/me/sessions/others".into(), "Signed out everywhere else"))
                on_check=Callback::new(move |_| { store.set("sessions:others", ActionState::Idle); load(); }) />
            {move || match sessions.get() {
                None => view! { <p class="jds-load" role="status">"Loading devices"</p> }.into_any(),
                Some(Err(_)) => view! { <SectionWait what="devices" failed=true /> }.into_any(),
                Some(Ok(list)) => view! {
                    <ul class="jds-rows jds-rows--inline">
                        {list.into_iter().map(|s| {
                            let key = format!("sessions:{}", s.id);
                            let path = format!("/api/me/sessions/{}", s.id);
                            let meta = if s.is_current { "This device · now".to_string() } else { seen_label(s.last_seen_at.as_deref()) };
                            let (k1, p1) = (key.clone(), path.clone());
                            let (k2, p2) = (key.clone(), path);
                            let k3 = key.clone();
                            view! {
                                <li>
                                    <div class="jds-rows__main">
                                        <span class="jds-rows__title">{s.device}</span>
                                        <span class="jds-rows__detail">{meta}</span>
                                    </div>
                                    {(!s.is_current).then(|| view! {
                                        <div class="jds-rows__actions">
                                            <Button variant=ButtonVariant::Quiet size=ButtonSize::Small
                                                on_click=Callback::new(move |_| end(k1.clone(), p1.clone(), "Signed out"))>
                                                "Sign out"
                                            </Button>
                                            <StoredActionStatus key=key
                                                on_retry=Callback::new(move |_| end(k2.clone(), p2.clone(), "Signed out"))
                                                on_check=Callback::new(move |_| { store.set(&k3, ActionState::Idle); load(); }) />
                                        </div>
                                    })}
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                }.into_any(),
            }}
        </section>
    }
}

#[component]
pub fn AppearancePane() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let view_state = RwSignal::new(None::<Result<AppearanceView, String>>);
    let load = move || {
        spawn_local(async move {
            let view = crate::api::get_json::<AppearanceView>("/api/me/appearance").await;
            if let Ok(v) = &view {
                apply_appearance(&v.appearance.theme, &v.appearance.mode);
                apply_task_colors(&v.appearance.task_colors);
            }
            view_state.set(Some(view));
        });
    };
    load();

    let current = move || view_state.get().and_then(Result::ok).map(|v| v.appearance);
    let save = move |key: &'static str, field: &'static str, next: String| {
        if store.is_busy(key) {
            return;
        }
        let Some(before) = view_state.get_untracked().and_then(Result::ok) else {
            return;
        };
        let mut after = before.clone();
        if field == "theme" {
            after.appearance.theme = next.clone();
        } else {
            after.appearance.mode = next.clone();
        }
        apply_appearance(&after.appearance.theme, &after.appearance.mode);
        view_state.set(Some(Ok(after)));
        store.working(key, "Saving");
        spawn_local(async move {
            let outcome = send(
                Method::PUT,
                "/api/me/appearance",
                Some(json!({ field: next })),
            )
            .await;
            if let Err(ActionFailure::Refused(_)) = outcome {
                apply_appearance(&before.appearance.theme, &before.appearance.mode);
                view_state.set(Some(Ok(before)));
            }
            let done = if field == "theme" {
                "Theme saved"
            } else {
                "Color mode saved"
            };
            store.finish(
                key,
                outcome.map(|_| done.to_string()),
                "Saved",
                true,
                "Appearance",
            );
        });
    };
    let save_task_color = move |slot: &'static str, hex: String| {
        if store.is_busy("appearance:task-colors") {
            return;
        }
        let Some(before) = view_state.get_untracked().and_then(Result::ok) else {
            return;
        };
        let mut after = before.clone();
        match slot {
            "working" => after.appearance.task_colors.working = Some(hex.clone()),
            "needsYou" => after.appearance.task_colors.needs_you = Some(hex.clone()),
            "ready" => after.appearance.task_colors.ready = Some(hex.clone()),
            _ => after.appearance.task_colors.waiting = Some(hex.clone()),
        }
        apply_task_colors(&after.appearance.task_colors);
        view_state.set(Some(Ok(after)));
        store.working("appearance:task-colors", "Saving");
        spawn_local(async move {
            let outcome = send(
                Method::PUT,
                "/api/me/appearance",
                Some(json!({ "taskColors": { slot: hex } })),
            )
            .await;
            if let Err(ActionFailure::Refused(_)) = outcome {
                apply_task_colors(&before.appearance.task_colors);
                view_state.set(Some(Ok(before)));
            }
            store.finish(
                "appearance:task-colors",
                outcome.map(|_| "Task colors saved".to_string()),
                "Saved",
                true,
                "Appearance",
            );
        });
    };
    let reset_task_colors = move || {
        if store.is_busy("appearance:task-colors") {
            return;
        }
        let Some(before) = view_state.get_untracked().and_then(Result::ok) else {
            return;
        };
        let mut after = before.clone();
        after.appearance.task_colors = TaskColors::default();
        apply_task_colors(&after.appearance.task_colors);
        view_state.set(Some(Ok(after)));
        store.working("appearance:task-colors", "Resetting");
        spawn_local(async move {
            let outcome = send(
                Method::PUT,
                "/api/me/appearance",
                Some(json!({ "resetTaskColors": true })),
            )
            .await;
            if let Err(ActionFailure::Refused(_)) = outcome {
                apply_task_colors(&before.appearance.task_colors);
                view_state.set(Some(Ok(before)));
            }
            store.finish(
                "appearance:task-colors",
                outcome.map(|_| "Task colors reset".to_string()),
                "Reset",
                true,
                "Appearance",
            );
        });
    };
    let task_color_busy = busy(store, "appearance:task-colors");
    let reload = move |key: &'static str| {
        Callback::new(move |_| {
            store.set(key, ActionState::Idle);
            load();
        })
    };
    let mode = Signal::derive(move || current().map(|a| a.mode).unwrap_or_default());
    let shown_mode = move || match mode.get().as_str() {
        "dark" => "dark",
        "light" => "light",
        _ => {
            let dark = window()
                .match_media("(prefers-color-scheme: dark)")
                .ok()
                .flatten()
                .is_some_and(|q| q.matches());
            if dark {
                "dark"
            } else {
                "light"
            }
        }
    };

    view! {
        <div class="catalog-page you-pane">
            <PaneHead title="Appearance" />
            {move || match view_state.get() {
                None => view! { <p class="jds-load" role="status">"Loading appearance"</p> }.into_any(),
                Some(Err(_)) => view! { <LoadFailed message="Appearance could not be loaded" /> }.into_any(),
                Some(Ok(state)) => view! {
                    <section class="jds-setting-section" aria-labelledby="you-theme">
                        <div class="jds-setting-section__head">
                            <h2 id="you-theme" class="jds-setting-section__title">"Theme"</h2>
                        </div>
                        <div class="you-themes" role="group" aria-label="Theme">
                            {state.themes.into_iter().map(|t| {
                                let id = t.id.clone();
                                let active = Signal::derive({
                                    let id = id.clone();
                                    move || current().is_some_and(|a| a.theme == id)
                                });
                                let pick = id.clone();
                                view! {
                                    <button type="button" class="theme-card you-theme"
                                        class:is-active=move || active.get()
                                        aria-pressed=move || active.get().to_string()
                                        on:click=move |_| save("appearance:theme", "theme", pick.clone())>
                                        <span class="theme-thumb jds-theme-scope" data-theme=id data-color-mode=shown_mode aria-hidden="true">
                                            <span class="theme-thumb__nav"><i></i><i class="is-active"></i><i></i><i></i></span>
                                            <span class="theme-thumb__body">
                                                <span class="theme-thumb__band"></span>
                                                <span class="theme-thumb__rows"><i></i><i></i><i></i></span>
                                            </span>
                                        </span>
                                        <span class="theme-card__name">{t.label}</span>
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                        <StoredActionStatus key="appearance:theme"
                            on_retry=Callback::new(move |_| {
                                let theme = current().map(|a| a.theme).unwrap_or_default();
                                save("appearance:theme", "theme", theme);
                            })
                            on_check=reload("appearance:theme") />
                    </section>
                    <section class="jds-setting-section" aria-labelledby="you-mode">
                        <div class="jds-setting-section__head">
                            <h2 id="you-mode" class="jds-setting-section__title">"Color mode"</h2>
                        </div>
                        <Row label="Mode">
                            <Segmented aria_label="Color mode" value=mode
                                options=vec![
                                    ("light".into(), "Light".into()),
                                    ("dark".into(), "Dark".into()),
                                    ("system".into(), "Match device".into()),
                                ]
                                on_change=Callback::new(move |next| save("appearance:mode", "mode", next)) />
                            <StoredActionStatus key="appearance:mode"
                                on_retry=Callback::new(move |_| save("appearance:mode", "mode", mode.get_untracked()))
                                on_check=reload("appearance:mode") />
                        </Row>
                    </section>
                    <section class="jds-setting-section" aria-labelledby="you-task-colors">
                        <div class="jds-setting-section__head">
                            <h2 id="you-task-colors" class="jds-setting-section__title">"Task colors"</h2>
                            <Show when=move || current().is_some_and(|a| a.task_colors.is_custom())>
                                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small
                                    disabled=task_color_busy
                                    on_click=Callback::new(move |_| reset_task_colors())>
                                    "Reset to theme defaults"
                                </Button>
                            </Show>
                        </div>
                            <div class="you-task-colors" role="group" aria-label="Task status dot colors">
                                {move || {
                                    let _theme_trigger = current().map(|a| (a.theme, a.mode));
                                    let _mode_trigger = shown_mode();
                                    let tc = current().map(|a| a.task_colors).unwrap_or_default();
                                    let slots = [
                                        ("working", "Working", "jds-indicator--task-working", tc.working, "--jds-task-working"),
                                        ("needsYou", "Needs you", "jds-indicator--task-needs-you", tc.needs_you, "--jds-task-needs-you"),
                                        ("ready", "Ready", "jds-indicator--task-ready", tc.ready, "--jds-task-ready"),
                                        ("waiting", "Waiting", "jds-indicator--task-waiting", tc.waiting, "--jds-task-waiting"),
                                    ];
                                    slots.into_iter().map(|(slot, label, dot_cls, saved, css_var)| {
                                        let current_hex = saved.unwrap_or_else(|| computed_task_color_hex(css_var));
                                        let id = format!("you-task-color-{slot}");
                                        let label_for = id.clone();
                                        view! {
                                            <label class="you-task-color" for=label_for>
                                                <input
                                                    id=id
                                                    type="color"
                                                    class="you-task-color__input"
                                                    prop:value=current_hex.clone()
                                                    disabled=move || task_color_busy.get()
                                                    on:change=move |e| save_task_color(slot, event_target_value(&e))
                                                />
                                                <span class="you-task-color__meta">
                                                    <span class=format!("jds-indicator {dot_cls}")>
                                                        <span class="jds-indicator__dot" aria-hidden="true"></span>
                                                        <span class="you-task-color__label">{label}</span>
                                                    </span>
                                                    <span class="you-task-color__value">{current_hex}</span>
                                                </span>
                                            </label>
                                        }
                                    }).collect_view()
                                }}
                            </div>
                            <StoredActionStatus key="appearance:task-colors"
                                on_retry=Callback::new(move |_| load())
                                on_check=reload("appearance:task-colors") />
                    </section>
                }.into_any(),
            }}
        </div>
    }
}
