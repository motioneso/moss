//! Keys an administrator saves for an installed module. Values are write-only. The screen
//! shows only Saved or Not set, and the typed value is cleared as soon as it is sent.
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Badge, BadgeTone, Button, ButtonVariant, Field, FormLabel};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Clone, PartialEq)]
struct Key {
    credential: String,
    field: String,
    label: String,
    saved: bool,
}
#[derive(Deserialize)]
struct Keys {
    keys: Vec<Key>,
}

async fn save(module: &str, key: &Key, value: String) -> Result<Vec<Key>, String> {
    let failed = || "Couldn't save that. The old value is still in place.".to_string();
    let response = Request::put(&format!(
        "/api/modules/{module}/keys/{}/{}",
        key.credential, key.field
    ))
    .json(&json!({ "value": value }))
    .map_err(|_| failed())?
    .send()
    .await
    .map_err(|_| "Connection unavailable".to_string())?;
    if !response.ok() {
        return Err(failed());
    }
    let reply = response.json::<Keys>().await.map_err(|_| failed())?;
    Ok(reply.keys)
}

#[component]
pub fn ModuleKeys(module: String) -> impl IntoView {
    let keys = RwSignal::new(Vec::<Key>::new());
    let id = StoredValue::new(module);
    spawn_local(async move {
        // A module with no keys to fill, or a person who is not an admin, shows nothing.
        let path = format!("/api/modules/{}/keys", id.get_value());
        if let Ok(reply) = crate::api::get_json::<Value>(&path).await {
            if let Ok(found) = serde_json::from_value::<Vec<Key>>(reply["keys"].clone()) {
                keys.set(found);
            }
        }
    });
    view! {{move || (!keys.get().is_empty()).then(|| view!{
        <section class="jds-setting-section"><h2 class="jds-setting-section__title">"Keys"</h2>
            <For each=move || keys.get() key=|k| (k.credential.clone(), k.field.clone(), k.saved) let:key>
                <KeyRow module=id.get_value() key=key keys=keys />
            </For>
        </section>
    })}}
}

#[component]
fn KeyRow(module: String, key: Key, keys: RwSignal<Vec<Key>>) -> impl IntoView {
    let editing = RwSignal::new(false);
    let value = RwSignal::new(String::new());
    let pending = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let control = StoredValue::new(format!("key-{}-{}", key.credential, key.field));
    let label = StoredValue::new(key.label.clone());
    let saved = key.saved;
    let stored = StoredValue::new((module, key));
    let send = move |_| {
        let typed = value.get_untracked();
        if typed.trim().is_empty() || pending.get_untracked() {
            return;
        }
        pending.set(true);
        error.set(None);
        // The typed value leaves the page state as soon as it is sent.
        value.set(String::new());
        spawn_local(async move {
            let (module, key) = stored.get_value();
            let result = save(&module, &key, typed).await;
            pending.set(false);
            match result {
                Ok(next) => {
                    editing.set(false);
                    keys.set(next);
                }
                Err(message) => error.set(Some(message)),
            }
        });
    };
    view! {
        <div class="catalog-row">
            <div>
                <strong>{label.get_value()}</strong>
                {move || editing.get().then(|| view!{
                    <Field>
                        <FormLabel control_id=control.get_value()>{format!("New value for {}", label.get_value())}</FormLabel>
                        <input id=control.get_value() class="jds-input" type="password" autocomplete="off" disabled=move || pending.get() prop:value=move || value.get() on:input=move |e| value.set(event_target_value(&e))/>
                    </Field>
                })}
                {move || error.get().map(|message| view!{<p class="jds-hint jds-hint--error" role="alert">{message}</p>})}
            </div>
            <div class="catalog-actions">
                {move || if editing.get() { view!{
                    <Button variant=ButtonVariant::Secondary disabled=pending on_click=Callback::new(send)>"Save"</Button>
                    <Button variant=ButtonVariant::Quiet disabled=pending on_click=Callback::new(move |_| { editing.set(false); value.set(String::new()); error.set(None); })>"Cancel"</Button>
                }.into_any() } else { view!{
                    {if saved { view!{<Badge>"Saved"</Badge>}.into_any() } else { view!{<Badge tone=BadgeTone::Amber>"Not set"</Badge>}.into_any() }}
                    <Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_| editing.set(true))>{if saved { "Replace" } else { "Add" }}</Button>
                }.into_any() }}
            </div>
        </div>
    }
}
