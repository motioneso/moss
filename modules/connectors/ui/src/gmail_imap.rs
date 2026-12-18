//! Markup for the Gmail app-password IMAP connect flow. Pure rendering, so tests can
//! render it on the server.
use crate::model;
use leptos::prelude::*;
use moss_module_ui::{Button, ButtonVariant, Field, FormLabel};

pub const GOOGLE_SECURITY_URL: &str = "https://myaccount.google.com/security";
pub const GOOGLE_APP_PASSWORDS_URL: &str = "https://myaccount.google.com/apppasswords";

#[component]
pub fn GmailImapConnect(
    email: RwSignal<String>,
    password: RwSignal<String>,
    error: Signal<Option<String>>,
    busy: Signal<bool>,
    on_connect: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    let can_connect = Signal::derive(move || {
        busy.get() || !model::gmail_imap_credentials_ok(&email.get(), &password.get())
    });
    view! {
        <section class="conn-google" aria-label="Connect Gmail with an app password">
            <h2 class="conn-google__title">"Connect Gmail"</h2>
            <ol class="conn-google__steps">
                <li>
                    "Turn on 2-Step Verification in your "
                    <a href=GOOGLE_SECURITY_URL target="_blank" rel="noopener noreferrer">"Google Account security"</a>
                    " settings (skip if already on)."
                </li>
                <li>
                    "Open Google's "
                    <a href=GOOGLE_APP_PASSWORDS_URL target="_blank" rel="noopener noreferrer">"App passwords page"</a>
                    "."
                </li>
                <li>"Name the app password \"Moss\", click Create, and copy the 16-letter password."</li>
                <li>"Paste your Gmail address and app password below."</li>
            </ol>
            <Field>
                <FormLabel control_id="gmail-imap-email">"Gmail address"</FormLabel>
                <input id="gmail-imap-email" class="jds-input" type="email" autocomplete="email"
                    placeholder="you@gmail.com"
                    prop:value=move || email.get()
                    on:input=move |e| email.set(event_target_value(&e))/>
            </Field>
            <Field>
                <FormLabel control_id="gmail-imap-password">"App password"</FormLabel>
                <input id="gmail-imap-password" class="jds-input" type="password" autocomplete="off"
                    placeholder="xxxx xxxx xxxx xxxx"
                    prop:value=move || password.get()
                    on:input=move |e| password.set(event_target_value(&e))/>
            </Field>
            <div class="conn-google__actions">
                <Button variant=ButtonVariant::Quiet disabled=busy
                    on_click=Callback::new(move |_| on_cancel.run(()))>"Cancel"</Button>
                <Button variant=ButtonVariant::Primary disabled=can_connect
                    on_click=Callback::new(move |_| on_connect.run(()))>"Connect Gmail"</Button>
            </div>
            {move || error.get().map(|text| view! { <p class="conn-google__error" role="alert">{text}</p> })}
            <p class="conn-google__hint">"Moss checks your sign-in before saving and stores the app password encrypted on this server. Use Connect Google if you also need Google Calendar."</p>
        </section>
    }
}
