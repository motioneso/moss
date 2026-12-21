//! Markup for the Personal-mode Google connect flow. Pure rendering, so tests can render it on the server.
use crate::model;
use leptos::prelude::*;
use moss_module_ui::{Button, ButtonSize, ButtonVariant, Field, FormLabel};

pub const GOOGLE_PERSONAL_APP_URL: &str = "https://console.cloud.google.com/auth/overview/personal";
pub const GOOGLE_CALENDAR_API_URL: &str =
    "https://console.cloud.google.com/apis/library/calendar-json.googleapis.com";
pub const GOOGLE_GMAIL_API_URL: &str =
    "https://console.cloud.google.com/apis/library/gmail.googleapis.com";

/// Which part of the flow is showing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Credentials,
    Redirect,
}

#[component]
pub fn GoogleConnect(
    phase: Signal<Phase>,
    has_gmail_imap: Signal<bool>,
    client_id: RwSignal<String>,
    client_secret: RwSignal<String>,
    redirect: RwSignal<String>,
    error: Signal<Option<String>>,
    consent_url: Signal<Option<String>>,
    busy: Signal<bool>,
    on_open: Callback<()>,
    on_finish: Callback<()>,
    on_cancel: Callback<()>,
    on_file: Callback<()>,
) -> impl IntoView {
    let can_open = Signal::derive(move || {
        busy.get() || !model::google_credentials_ok(&client_id.get(), &client_secret.get())
    });
    let can_finish =
        Signal::derive(move || busy.get() || !model::google_redirect_ok(&redirect.get()));
    view! {
        <section class="conn-google" aria-label="Connect Google">
            <h2 class="conn-google__title">"Connect Google"</h2>
            <ol class="conn-google__steps">
                <li>
                    "Open Google's "
                    <a href=GOOGLE_PERSONAL_APP_URL target="_blank" rel="noopener noreferrer">"Personal app page"</a>
                    " while signed in as the Google account you are connecting."
                </li>
                <li>"Pick Desktop app, accept the terms, and press Continue."</li>
                <li>"Copy the Client ID and Client secret below, or load the downloaded client JSON file. Google shows the secret once."</li>
                <li>
                    "Turn on the "
                    <a href=GOOGLE_CALENDAR_API_URL target="_blank" rel="noopener noreferrer">"Google Calendar API"</a>
                    {move || (!has_gmail_imap.get()).then(|| view! {
                        " and the "
                        <a href=GOOGLE_GMAIL_API_URL target="_blank" rel="noopener noreferrer">"Gmail API"</a>
                    })}
                    " for this project."
                </li>
                <li>"Press Open consent screen and approve access. The browser ends on a localhost page that will not load (expected) \u{2014} copy that full address and paste it below."</li>
            </ol>
            {move || has_gmail_imap.get().then(|| view! {
                <p class="conn-google__note">
                    "Gmail is already connected by app password, so Moss will connect Google Calendar only and will not duplicate your mail."
                </p>
            })}
            <Field>
                <FormLabel control_id="google-client-id">"Client ID"</FormLabel>
                <input id="google-client-id" class="jds-input" autocomplete="off"
                    prop:value=move || client_id.get()
                    on:input=move |e| client_id.set(event_target_value(&e))/>
            </Field>
            <Field>
                <FormLabel control_id="google-client-secret">"Client secret"</FormLabel>
                <input id="google-client-secret" class="jds-input" type="password" autocomplete="off"
                    prop:value=move || client_secret.get()
                    on:input=move |e| client_secret.set(event_target_value(&e))/>
            </Field>
            <div class="conn-google__actions">
                <Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=busy
                    on_click=Callback::new(move |_| on_file.run(()))>"Use client JSON file"</Button>
                <Button variant=ButtonVariant::Primary disabled=can_open
                    on_click=Callback::new(move |_| on_open.run(()))>"Open consent screen"</Button>
                {move || (phase.get() == Phase::Credentials).then(|| view! {
                    <Button variant=ButtonVariant::Quiet disabled=busy
                        on_click=Callback::new(move |_| on_cancel.run(()))>"Cancel"</Button>
                })}
            </div>
            {move || (phase.get() == Phase::Redirect).then(|| view! {
                <h3 class="conn-google__sub">"Finish the connection"</h3>
                {move || consent_url.get().map(|address| view! {
                    <Field>
                        <FormLabel control_id="google-consent">"Consent address. If no window opened, copy this into a new browser tab."</FormLabel>
                        <input id="google-consent" class="jds-input" readonly=true value=address/>
                    </Field>
                })}
                <Field>
                    <FormLabel control_id="google-redirect">"Address Google sent you to"</FormLabel>
                    <input id="google-redirect" class="jds-input" autocomplete="off"
                        placeholder="http://localhost:1/?code=..."
                        prop:value=move || redirect.get()
                        on:input=move |e| redirect.set(event_target_value(&e))/>
                </Field>
                <div class="conn-google__actions">
                    <Button variant=ButtonVariant::Quiet disabled=busy
                        on_click=Callback::new(move |_| on_cancel.run(()))>"Cancel"</Button>
                    <Button variant=ButtonVariant::Primary disabled=can_finish
                        on_click=Callback::new(move |_| on_finish.run(()))>"Finish connection"</Button>
                </div>
            })}
            {move || error.get().map(|text| view! { <p class="conn-google__error" role="alert">{text}</p> })}
            <p class="conn-google__hint">
                "Personal apps only allow the Google account that created them to sign in, and do not expire every 7 days. Existing Testing apps cannot be switched \u{2014} create a new Personal app once. Stored encrypted on this server."
            </p>
        </section>
    }
}
