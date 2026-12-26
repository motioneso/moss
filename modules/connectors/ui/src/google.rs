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
        <section class="jds-setting-section" aria-label="Connect Google">
            <div class="jds-setting-section__head">
                <h2 class="jds-setting-section__title">"Connect Google"</h2>
                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=busy
                    on_click=Callback::new(move |_| on_cancel.run(()))>"Cancel"</Button>
            </div>
            <div class="conn-google">
                <ol class="conn-google__steps">
                    <li>
                        "Open Google's "
                        <a class="jds-link" href=GOOGLE_PERSONAL_APP_URL target="_blank" rel="noopener noreferrer">"Personal app page"</a>
                        ", signed in as the account you are connecting."
                    </li>
                    <li>"Pick Desktop app, accept the terms, and press Continue. An older Testing app cannot be switched, so create a new one."</li>
                    <li>"Copy the Client ID and Client secret, or load the client JSON file. Google shows the secret once."</li>
                    <li>
                        "Turn on the "
                        <a class="jds-link" href=GOOGLE_CALENDAR_API_URL target="_blank" rel="noopener noreferrer">"Google Calendar API"</a>
                        " and the "
                        <a class="jds-link" href=GOOGLE_GMAIL_API_URL target="_blank" rel="noopener noreferrer">"Gmail API"</a>
                        " for this project."
                    </li>
                    <li>"Under Audience, if the status says Testing, press Publish app and skip verification. Google will warn that the app is unverified when you sign in."</li>
                    <li>"Press Open consent screen and approve access. The browser ends on a localhost page that does not load. Copy its full address and paste it here."</li>
                </ol>
                <div class="jds-form">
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
                        <Button variant=ButtonVariant::Secondary disabled=busy
                            on_click=Callback::new(move |_| on_file.run(()))>"Use client JSON file"</Button>
                        <Button variant=ButtonVariant::Primary disabled=can_open
                            on_click=Callback::new(move |_| on_open.run(()))>"Open consent screen"</Button>
                    </div>
                    {move || (phase.get() == Phase::Redirect).then(|| view! {
                        {move || consent_url.get().map(|address| view! {
                            <Field>
                                <FormLabel control_id="google-consent">"Consent address"</FormLabel>
                                <input id="google-consent" class="jds-input" readonly=true value=address
                                    aria-describedby="google-consent-hint"/>
                                <span id="google-consent-hint" class="jds-hint">"If no window opened, copy this into a new tab."</span>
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
                            <Button variant=ButtonVariant::Primary disabled=can_finish
                                on_click=Callback::new(move |_| on_finish.run(()))>"Finish connection"</Button>
                        </div>
                    })}
                    {move || error.get().map(|text| view! { <p class="jds-hint jds-hint--error" role="alert">{text}</p> })}
                </div>
            </div>
        </section>
    }
}
