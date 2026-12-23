//! Markup for the account list. Pure rendering, so tests can render it on the server.
use crate::model;
use leptos::prelude::*;
use moss_module_ui::{Button, ButtonSize, ButtonVariant, Dialog, EmptyState};
use serde_json::Value;

#[component]
pub fn AccountRow(
    account: Value,
    grants: Value,
    busy: Signal<bool>,
    on_switch: Callback<(String, String, bool)>,
    on_revoke: Callback<String>,
    on_delete: Callback<String>,
) -> impl IntoView {
    let id = account["id"].as_str().unwrap_or("").to_string();
    let name = account["providerDisplayName"]
        .as_str()
        .unwrap_or("Account")
        .to_string();
    let word = model::health(&account);
    let (label, tone) = model::health_label(word);
    let revoked = word == "revoked";
    let switches = ["email", "calendar"]
        .into_iter()
        .filter(|feature| model::offers(&account, feature))
        .map(|feature| {
            let checked = model::granted(&grants, feature);
            let title = if feature == "email" { "Email" } else { "Calendar" };
            let (id, feature) = (id.clone(), feature.to_string());
            view! {
                <label class="jds-switch">
                    <input type="checkbox" aria-label=format!("{title} for {name}") prop:checked=checked
                        disabled=move || busy.get() || revoked
                        on:change=move |event| on_switch.run((id.clone(), feature.clone(), event_target_checked(&event)))/>
                    <span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>
                    <span class="jds-switch__label">{title}</span>
                </label>
            }
        })
        .collect_view();
    let revoke_id = id.clone();
    let delete_id = id.clone();
    view! {
        <li data-account=id>
            <div class="jds-rows__main">
                <span class="conn-row__name">
                    <h3 class="jds-rows__title">{name.clone()}</h3>
                    <span class=format!("jds-badge jds-badge--{tone}")>{label}</span>
                </span>
                {revoked.then(|| view! {
                    <p class="jds-rows__detail">{model::revoked_note(&account)}</p>
                })}
            </div>
            <div class="conn-row__switches">{switches}</div>
            <div class="jds-rows__actions">
                {(!revoked).then(|| view! {
                    <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=busy
                        on_click=Callback::new(move |_| on_revoke.run(revoke_id.clone()))>"Revoke"</Button>
                })}
                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=busy
                    on_click=Callback::new(move |_| on_delete.run(delete_id.clone()))>"Delete"</Button>
            </div>
        </li>
    }
}

#[component]
pub fn AccountList(
    accounts: Vec<(Value, Value)>,
    busy: Signal<bool>,
    on_switch: Callback<(String, String, bool)>,
    on_revoke: Callback<String>,
    on_delete: Callback<String>,
) -> impl IntoView {
    if accounts.is_empty() {
        return view! {
            <EmptyState title="No connections yet"
                description="Connect an account to bring in mail and calendar events."/>
        }
        .into_any();
    }
    view! {
        <ul class="jds-rows conn-rows">
            {accounts.into_iter().map(|(account, grants)| view! {
                <AccountRow account grants busy on_switch on_revoke on_delete/>
            }).collect_view()}
        </ul>
    }
    .into_any()
}

/// The count with thousands separators, for the confirmation text.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What the confirmation says will be removed, with counts.
pub fn removal_sentence(emails: u64, events: u64) -> String {
    let noun = |n: u64, one: &str, many: &str| {
        format!("{} {}", grouped(n), if n == 1 { one } else { many })
    };
    format!(
        "{} and {} from this account will be removed, along with its saved sign-in. This cannot be undone.",
        noun(emails, "saved email", "saved emails"),
        noun(events, "calendar event", "calendar events"),
    )
}

#[component]
pub fn DeleteConfirm(
    name: String,
    emails: u64,
    events: u64,
    busy: Signal<bool>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    view! {
        <Dialog title=format!("Delete {name}?") on_close=on_cancel>
            <div class="jds-dialog__head">
                <h2 class="jds-dialog__title">{format!("Delete {name}?")}</h2>
            </div>
            <div class="jds-dialog__body"><p>{removal_sentence(emails, events)}</p></div>
            <div class="jds-dialog__foot">
                <Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_| on_cancel.run(()))>"Cancel"</Button>
                <Button variant=ButtonVariant::Danger disabled=busy
                    on_click=Callback::new(move |_| on_confirm.run(()))>"Delete connection"</Button>
            </div>
        </Dialog>
    }
}
