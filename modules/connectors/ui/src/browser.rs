use crate::{
    gmail_imap::GmailImapConnect,
    google::{GoogleConnect, Phase},
    model,
    views::{AccountList, DeleteConfirm},
};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonVariant, EmptyState, Masthead};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=connectorsBridge, js_name=request)]
    fn bridge_request(method: &str, path: &str, body: &str) -> js_sys::Promise;
}

/// Like `request`, but keeps the server's status and message for a refused step.
async fn attempt(method: &str, path: &str, body: Value) -> Result<Value, (u16, String)> {
    let result = JsFuture::from(bridge_request(method, path, &body.to_string()))
        .await
        .map_err(|e| {
            let text = js_sys::JSON::stringify(&e)
                .ok()
                .and_then(|s| s.as_string())
                .unwrap_or_default();
            let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let status = parsed["status"].as_u64().unwrap_or(0) as u16;
            let message = parsed["body"]["error"]
                .as_str()
                .or(parsed["body"]["message"].as_str())
                .or(parsed["body"].as_str())
                .or(parsed["error"].as_str())
                .or(parsed["message"].as_str())
                .unwrap_or("")
                .to_string();
            (status, message)
        })?;
    serde_json::from_str(&result.as_string().unwrap_or_default()).map_err(|_| (0, String::new()))
}

async fn request(method: &str, path: &str, body: Value) -> Result<Value, ()> {
    let result = JsFuture::from(bridge_request(method, path, &body.to_string()))
        .await
        .map_err(|_| ())?;
    serde_json::from_str(&result.as_string().ok_or(())?).map_err(|_| ())
}

/// Accounts with each one's saved Email and Calendar choices.
async fn load() -> Result<Vec<(Value, Value)>, ()> {
    let listed = request("GET", "/accounts", Value::Null).await?;
    let mut rows = Vec::new();
    for account in listed["accounts"].as_array().ok_or(())? {
        let path = format!(
            "/accounts/{}/feature-grants",
            account["id"].as_str().ok_or(())?
        );
        let grants = request("GET", &path, Value::Null).await?;
        rows.push((account.clone(), grants));
    }
    Ok(rows)
}

#[component]
pub fn Connections() -> impl IntoView {
    let rows = RwSignal::new(None::<Vec<(Value, Value)>>);
    let failed = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let refresh = move || {
        spawn_local(async move {
            match load().await {
                Ok(next) => {
                    failed.set(false);
                    rows.set(Some(next));
                }
                Err(()) => failed.set(true),
            }
        });
    };
    refresh();
    let on_switch = Callback::new(move |(id, feature, on): (String, String, bool)| {
        busy.set(true);
        spawn_local(async move {
            let body = json!({ feature: on });
            if request("PUT", &format!("/accounts/{id}/feature-grants"), body)
                .await
                .is_err()
            {
                failed.set(true);
            }
            busy.set(false);
            refresh();
        });
    });
    let on_revoke = Callback::new(move |id: String| {
        busy.set(true);
        spawn_local(async move {
            if request("POST", &format!("/accounts/{id}/revoke"), json!({}))
                .await
                .is_err()
            {
                failed.set(true);
            }
            busy.set(false);
            refresh();
        });
    });
    // The account whose deletion is awaiting confirmation: id, name, saved emails, saved events.
    let pending = RwSignal::new(None::<(String, String, u64, u64)>);
    let on_delete = Callback::new(move |id: String| {
        busy.set(true);
        spawn_local(async move {
            let name = rows
                .get_untracked()
                .and_then(|r| {
                    r.iter()
                        .find(|(a, _)| a["id"] == id.as_str())
                        .map(|(a, _)| {
                            a["providerDisplayName"]
                                .as_str()
                                .unwrap_or("this connection")
                                .to_string()
                        })
                })
                .unwrap_or_else(|| "this connection".into());
            match request(
                "GET",
                &format!("/accounts/{id}/removal-preview"),
                Value::Null,
            )
            .await
            {
                Ok(c) => pending.set(Some((
                    id,
                    name,
                    c["emails"].as_u64().unwrap_or(0),
                    c["events"].as_u64().unwrap_or(0),
                ))),
                Err(()) => failed.set(true),
            }
            busy.set(false);
        });
    });
    let on_confirm_delete = Callback::new(move |_: ()| {
        let Some((id, ..)) = pending.get_untracked() else {
            return;
        };
        busy.set(true);
        spawn_local(async move {
            let deleted = request("DELETE", &format!("/accounts/{id}"), Value::Null)
                .await
                .is_ok();
            pending.set(None);
            busy.set(false);
            if deleted {
                refresh();
            } else {
                // Keep the failure on screen: a refresh would clear it.
                failed.set(true);
            }
        });
    });
    let on_cancel_delete = Callback::new(move |_: ()| pending.set(None));
    let phase = RwSignal::new(Phase::Credentials);
    let show_google = RwSignal::new(false);
    let show_gmail_imap = RwSignal::new(false);
    let gmail_email = RwSignal::new(String::new());
    let gmail_password = RwSignal::new(String::new());
    let gmail_error = RwSignal::new(None::<String>);
    let client_id = RwSignal::new(String::new());
    let client_secret = RwSignal::new(String::new());
    let redirect = RwSignal::new(String::new());
    let google_error = RwSignal::new(None::<String>);
    let done = RwSignal::new(None::<String>);
    let consent_url = RwSignal::new(None::<String>);
    let reset = move || {
        phase.set(Phase::Credentials);
        show_google.set(false);
        client_secret.set(String::new());
        redirect.set(String::new());
        consent_url.set(None);
    };
    let reset_gmail = move || {
        show_gmail_imap.set(false);
        gmail_password.set(String::new());
        gmail_error.set(None);
    };
    let on_gmail_connect = Callback::new(move |_| {
        busy.set(true);
        gmail_error.set(None);
        spawn_local(async move {
            let body = json!({
                "providerId": "imap-gmail",
                "username": gmail_email.get_untracked().trim(),
                "password": gmail_password.get_untracked(),
            });
            match attempt("POST", "/imap/connect", body).await {
                Ok(_) => {
                    reset_gmail();
                    done.set(Some(
                        "Connected Gmail. Moss is syncing your inbox and watching for new mail."
                            .into(),
                    ));
                    refresh();
                }
                Err((status, message)) => {
                    gmail_error.set(Some(model::gmail_imap_error_text(status, &message)));
                }
            }
            busy.set(false);
        });
    });
    let on_gmail_cancel = Callback::new(move |_| {
        reset_gmail();
    });
    // The popup opens inside the click so the browser does not block it.
    let on_open = Callback::new(move |_| {
        let popup = web_sys::window().and_then(|w| {
            w.open_with_url_and_target("about:blank", "_blank")
                .ok()
                .flatten()
        });
        busy.set(true);
        google_error.set(None);
        spawn_local(async move {
            let body = json!({"clientId": client_id.get_untracked().trim(), "clientSecret": client_secret.get_untracked().trim()});
            match attempt("POST", "/google/authorize", body).await {
                Ok(answer) => {
                    let url = answer["authUrl"].as_str().unwrap_or("").to_string();
                    // A sandboxed screen may not open windows, so the address always shows too.
                    if let Some(win) = popup {
                        let _ = win.location().set_href(&url);
                    }
                    consent_url.set(Some(url));
                    phase.set(Phase::Redirect);
                }
                Err((status, message)) => {
                    if let Some(win) = popup {
                        let _ = win.close();
                    }
                    google_error.set(Some(model::google_error_text(status, &message)));
                }
            }
            busy.set(false);
        });
    });
    let has_gmail_imap = Signal::derive(move || {
        rows.get()
            .as_ref()
            .is_some_and(|accounts| model::has_active_gmail_imap(accounts))
    });
    let on_finish = Callback::new(move |_| {
        busy.set(true);
        google_error.set(None);
        spawn_local(async move {
            let body = json!({"redirectUrl": redirect.get_untracked().trim()});
            match attempt("POST", "/google/complete", body).await {
                Ok(answer) => {
                    let has_email = model::offers(&answer["account"], "email");
                    reset();
                    let notice = if has_email {
                        "Connected Google. Calendar and email are ready."
                    } else {
                        "Connected Google Calendar. Your calendar is syncing."
                    };
                    done.set(Some(notice.into()));
                    refresh();
                }
                Err((status, message)) => {
                    google_error.set(Some(model::google_error_text(status, &message)))
                }
            }
            busy.set(false);
        });
    });
    let on_cancel = Callback::new(move |_| {
        google_error.set(None);
        reset();
    });
    let on_file = Callback::new(move |_| {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let Ok(el) = doc.create_element("input") else {
            return;
        };
        let _ = el.set_attribute("type", "file");
        let _ = el.set_attribute("accept", ".json,application/json");
        let input: web_sys::HtmlInputElement = el.unchecked_into();
        let picked = input.clone();
        let onchange = Closure::once_into_js(move || {
            let Some(file) = picked.files().and_then(|f| f.get(0)) else {
                return;
            };
            spawn_local(async move {
                let text = JsFuture::from(file.text())
                    .await
                    .ok()
                    .and_then(|t| t.as_string())
                    .unwrap_or_default();
                match model::google_client_from_json(&text) {
                    Some((id, secret)) => {
                        client_id.set(id);
                        client_secret.set(secret);
                        google_error.set(None);
                    }
                    None => google_error.set(Some("That file has no client ID and secret.".into())),
                }
            });
        });
        input.set_onchange(Some(onchange.unchecked_ref()));
        input.click();
    });
    view! {
        <main class="conn">
            <Masthead title="Connections" compact=true lede="Mail and calendar accounts connected to Moss."/>
            {move || failed.get().then(|| view! {
                <div role="alert"><EmptyState title="Connections could not be loaded"
                    description="Use Reload page above to try again. Nothing was changed."/></div>
            })}
            {move || done.get().map(|text| view! { <p role="status">{text}</p> })}
            {move || (!show_google.get() && !show_gmail_imap.get()).then(|| view! {
                <div class="conn-actions">
                    <Button variant=ButtonVariant::Primary on_click=Callback::new(move |_| {
                        done.set(None);
                        show_google.set(false);
                        show_gmail_imap.set(true);
                    })>"Connect Gmail"</Button>
                    <Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_| {
                        done.set(None);
                        show_gmail_imap.set(false);
                        show_google.set(true);
                    })>"Connect Google"</Button>
                </div>
            })}
            {move || show_gmail_imap.get().then(|| view! {
                <GmailImapConnect email=gmail_email password=gmail_password
                    error=gmail_error.into() busy=busy.into()
                    on_connect=on_gmail_connect on_cancel=on_gmail_cancel/>
            })}
            {move || show_google.get().then(|| view! {
                <GoogleConnect phase=phase.into() has_gmail_imap client_id client_secret redirect error=google_error.into() consent_url=consent_url.into()
                    busy=busy.into() on_open on_finish on_cancel on_file/>
            })}
            {move || pending.get().map(|(_, name, emails, events)| view! {
                <DeleteConfirm name emails events busy=busy.into()
                    on_confirm=on_confirm_delete on_cancel=on_cancel_delete/>
            })}
            {move || rows.get().map(|accounts| view! {
                <AccountList accounts busy=busy.into() on_switch on_revoke on_delete/>
            })}
        </main>
    }
}
