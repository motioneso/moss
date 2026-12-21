//! Markup for the settings form. Pure rendering, so tests can render it on the server.
use crate::model::{self, AskFirstSwitch};
use leptos::prelude::*;
use moss_module_ui::{Field, FormLabel};
use serde_json::{json, Value};

#[component]
fn Switch(
    label: String,
    checked: bool,
    busy: Signal<bool>,
    on_toggle: Callback<bool>,
) -> impl IntoView {
    view! {
        <label class="jds-switch">
            <input type="checkbox" checked=checked prop:checked=checked disabled=move || busy.get()
                on:change=move |event| on_toggle.run(event_target_checked(&event))/>
            <span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>
            <span class="jds-switch__label">{label}</span>
        </label>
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
        <section class="email-settings-section" aria-label="Ask me first">
            <h2>"Ask me first"</h2>
            {load_failed.then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">
                    "Could not load your ask-first switches. Reload the page to try again."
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
        </section>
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
    let alerts_enabled = settings["alertsEnabled"].as_bool().unwrap_or(true);
    let qh_enabled = settings["quietHoursEnabled"].as_bool().unwrap_or(false);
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
    let hint = model::MODES
        .iter()
        .map(|(_, _, text)| *text)
        .collect::<Vec<_>>()
        .join(" ");
    view! {
        <section class="email-settings-section" aria-label="Alerts">
            <h2>"Alerts"</h2>
            <Switch label="Raise important email in chat".into() checked=alerts_enabled busy
                on_toggle=toggle("alertsEnabled")/>
            <Switch label="Quiet hours".into() checked=qh_enabled busy
                on_toggle=toggle("quietHoursEnabled")/>
            <div class="email-quiet-hours">
                <Field><FormLabel control_id="email-quiet-start">"Start"</FormLabel>
                    <input id="email-quiet-start" type="time" class="jds-input"
                        value=qh_start.clone() prop:value=qh_start
                        disabled=move || busy.get() || !qh_enabled
                        on:change=move |event| on_change.run(("quietHoursStart".into(), json!(event_target_value(&event))))/>
                </Field>
                <Field><FormLabel control_id="email-quiet-end">"End"</FormLabel>
                    <input id="email-quiet-end" type="time" class="jds-input"
                        value=qh_end.clone() prop:value=qh_end
                        disabled=move || busy.get() || !qh_enabled
                        on:change=move |event| on_change.run(("quietHoursEnd".into(), json!(event_target_value(&event))))/>
                </Field>
            </div>
        </section>
        <section class="email-settings-section" aria-label="Briefings">
            <h2>"Briefings"</h2>
            <Switch label="Include important email in briefings".into() checked=flag("enabled") busy
                on_toggle=toggle("enabled")/>
        </section>
        <section class="email-settings-section" aria-label="Tasks">
            <h2>"Tasks"</h2>
            <Field><FormLabel control_id="email-task-mode">"Task creation"</FormLabel>
                <p class="jds-hint" id="email-task-mode-help">{hint}</p>
                <span class="jds-selectwrap"><select id="email-task-mode" class="jds-select"
                    aria-describedby="email-task-mode-help" disabled=move || busy.get()
                    on:change=move |event| on_change.run(("mode".into(), json!(event_target_value(&event))))>
                    {options}
                </select></span>
            </Field>
            <Switch label="Suggest tasks in briefings".into() checked=flag("createTasks") busy
                on_toggle=toggle("createTasks")/>
        </section>
        <section class="email-settings-section" aria-label="Replies">
            <h2>"Replies"</h2>
            <Switch label="Suggest replies".into() checked=flag("suggestReplies") busy
                on_toggle=toggle("suggestReplies")/>
            <Switch label="Draft replies".into() checked=flag("draftReplies") busy
                on_toggle=toggle("draftReplies")/>
            <Switch label="Suggest sending replies".into() checked=flag("autoSend") busy
                on_toggle=toggle("autoSend")/>
        </section>
        <AskFirstSection
            switches=ask_first
            busy
            load_failed=ask_first_load_failed
            save_failed=ask_first_failed
            on_toggle=on_ask_first_change/>
    }
}
