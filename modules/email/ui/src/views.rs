//! Markup for the settings form. Pure rendering, so tests can render it on the server.
use crate::model::{self, AskFirstSwitch};
use leptos::prelude::*;
use serde_json::{json, Value};

#[component]
fn Section(#[prop(into)] title: String, children: Children) -> impl IntoView {
    view! {
        <section class="jds-setting-section" aria-label=title.clone()>
            <h2 class="jds-setting-section__title">{title.clone()}</h2>
            {children()}
        </section>
    }
}

/// One setting: the label on the left, its switch on the right. The whole row toggles.
#[component]
fn Switch(
    #[prop(into)] label: String,
    checked: bool,
    busy: Signal<bool>,
    on_toggle: Callback<bool>,
) -> impl IntoView {
    view! {
        <label class="jds-setting">
            <span class="jds-setting__label">{label}</span>
            <span class="jds-setting__control jds-switch">
                <input type="checkbox" checked=checked prop:checked=checked disabled=move || busy.get()
                    on:change=move |event| on_toggle.run(event_target_checked(&event))/>
                <span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>
            </span>
        </label>
    }
}

#[component]
fn Time(
    id: &'static str,
    label: &'static str,
    value: String,
    disabled: Signal<bool>,
    on_change: Callback<Value>,
) -> impl IntoView {
    view! {
        <label class="jds-label" for=id>{label}</label>
        <input id=id type="time" class="jds-input email-time" value=value.clone() prop:value=value
            disabled=move || disabled.get()
            on:change=move |event| on_change.run(json!(event_target_value(&event)))/>
    }
}

#[component]
pub fn AskFirstSection(
    switches: Vec<AskFirstSwitch>,
    busy: Signal<bool>,
    #[prop(default = false)] load_failed: bool,
    #[prop(default = false)] save_failed: bool,
    on_toggle: Callback<(String, bool)>,
) -> impl IntoView {
    view! {
        <Section title="Ask me first">
            {load_failed.then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">
                    "Your ask-first switches could not be loaded. Reload the page to try again."
                </p>
            })}
            {switches.into_iter().map(|item| {
                let key = item.key.clone();
                view! {
                    <Switch
                        label=item.label
                        checked=item.ask
                        busy
                        on_toggle=Callback::new(move |on: bool| on_toggle.run((key.clone(), on)))/>
                }
            }).collect_view()}
            {save_failed.then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">
                    "Could not save your ask-first choice. Returned to your saved setting. Try again."
                </p>
            })}
        </Section>
    }
}

#[component]
pub fn SettingsForm(
    settings: Value,
    busy: Signal<bool>,
    on_change: Callback<(String, Value)>,
    #[prop(default = Vec::new())] ask_first: Vec<AskFirstSwitch>,
    #[prop(default = false)] ask_first_load_failed: bool,
    #[prop(default = false)] ask_first_failed: bool,
    #[prop(default = Callback::new(|_| {}))] on_ask_first_change: Callback<(String, bool)>,
) -> impl IntoView {
    let flag = |key: &str| settings[key].as_bool().unwrap_or(false);
    let in_briefings = flag("enabled");
    let tasks_in_briefings = flag("createTasks");
    let suggest_replies = flag("suggestReplies");
    let draft_replies = flag("draftReplies");
    let auto_send = flag("autoSend");
    let alerts_enabled = settings["alertsEnabled"].as_bool().unwrap_or(true);
    let qh_enabled = flag("quietHoursEnabled");
    let qh_start = settings["quietHoursStart"]
        .as_str()
        .unwrap_or("22:00")
        .to_string();
    let qh_end = settings["quietHoursEnd"]
        .as_str()
        .unwrap_or("07:00")
        .to_string();
    let mode = settings["mode"].as_str().unwrap_or("suggest").to_string();
    let toggle = move |key: &'static str| {
        Callback::new(move |on: bool| on_change.run((key.to_string(), json!(on))))
    };
    let options = model::MODES
        .iter()
        .map(|(value, label, _)| {
            view! {
                <option value=*value selected=*value == mode>{*label}</option>
            }
        })
        .collect_view();
    let mode_detail = model::MODES
        .iter()
        .find(|(value, _, _)| *value == mode)
        .map(|(_, _, text)| *text);
    let times_off = Signal::derive(move || busy.get() || !qh_enabled);
    view! {
        <Section title="Alerts">
            <Switch label="Raise important email in chat" checked=alerts_enabled busy
                on_toggle=toggle("alertsEnabled")/>
            <Switch label="Quiet hours" checked=qh_enabled busy
                on_toggle=toggle("quietHoursEnabled")/>
            <div class="jds-setting jds-setting--stack">
                <span class="jds-setting__label">"Quiet between"</span>
                <span class="jds-setting__control">
                    <Time id="email-quiet-start" label="Start" value=qh_start disabled=times_off
                        on_change=Callback::new(move |value| on_change.run(("quietHoursStart".into(), value)))/>
                    <Time id="email-quiet-end" label="End" value=qh_end disabled=times_off
                        on_change=Callback::new(move |value| on_change.run(("quietHoursEnd".into(), value)))/>
                </span>
            </div>
        </Section>
        <Section title="Briefings">
            <Switch label="Include important email in briefings" checked=in_briefings busy
                on_toggle=toggle("enabled")/>
            <Switch label="Suggest tasks in briefings" checked=tasks_in_briefings busy
                on_toggle=toggle("createTasks")/>
        </Section>
        <Section title="Tasks">
            <div class="jds-setting jds-setting--stack">
                <label class="jds-setting__label" for="email-task-mode">"Task creation"
                    <span class="jds-setting__detail" id="email-task-mode-help">{mode_detail}</span>
                </label>
                <span class="jds-setting__control"><span class="jds-selectwrap">
                    <select id="email-task-mode" class="jds-select"
                        aria-describedby="email-task-mode-help" disabled=move || busy.get()
                        on:change=move |event| on_change.run(("mode".into(), json!(event_target_value(&event))))>
                        {options}
                    </select>
                </span></span>
            </div>
        </Section>
        <Section title="Replies">
            <Switch label="Suggest replies" checked=suggest_replies busy
                on_toggle=toggle("suggestReplies")/>
            <Switch label="Draft replies" checked=draft_replies busy
                on_toggle=toggle("draftReplies")/>
            <Switch label="Suggest sending replies" checked=auto_send busy
                on_toggle=toggle("autoSend")/>
        </Section>
        <AskFirstSection
            switches=ask_first
            busy
            load_failed=ask_first_load_failed
            save_failed=ask_first_failed
            on_toggle=on_ask_first_change/>
    }
}
