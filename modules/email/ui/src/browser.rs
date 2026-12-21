use crate::{
    model::{self, AskFirstSwitch},
    views::SettingsForm,
};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{EmptyState, Masthead};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=emailBridge, js_name=request)]
    fn bridge_request(method: &str, path: &str, body: &str) -> js_sys::Promise;
}

async fn request(method: &str, path: &str, body: Value) -> Result<Value, ()> {
    let result = JsFuture::from(bridge_request(method, path, &body.to_string()))
        .await
        .map_err(|_| ())?;
    serde_json::from_str(&result.as_string().ok_or(())?).map_err(|_| ())
}

async fn load() -> Result<(Value, Vec<AskFirstSwitch>), ()> {
    let alerts = request("GET", "/alert-settings", Value::Null).await?;
    let source = request("GET", "/briefing-source", Value::Null).await?;
    let briefing = request("GET", "/briefing-settings", Value::Null).await?;
    let mode = request("GET", "/task-creation-mode", Value::Null).await?;
    let mut switches = model::parse_ask_first(&request("GET", "/ask-first", Value::Null).await?);
    if let Ok(policy) = request("GET", "/draft-policy", Value::Null).await {
        if model::needs_draft_policy_fold(&policy, &switches) {
            let (method, path, body) = model::ask_first_save_request("save_draft", false);
            if request(method, &path, body).await.is_ok() {
                let _ = request("PUT", "/draft-policy", json!({"tier": "ask_each_time"})).await;
                for switch in &mut switches {
                    if switch.key == "save_draft" {
                        switch.ask = false;
                    }
                }
            }
        }
    }
    Ok((model::combine(&alerts, &source, &briefing, &mode), switches))
}

#[component]
pub fn EmailSettings() -> impl IntoView {
    let settings = RwSignal::new(None::<Value>);
    let ask_first = RwSignal::new(Vec::<AskFirstSwitch>::new());
    let load_failed = RwSignal::new(false);
    let refresh_failed = RwSignal::new(false);
    let save_failed = RwSignal::new(false);
    let ask_first_failed = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let refresh = move || {
        spawn_local(async move {
            match load().await {
                Ok((next, switches)) => {
                    load_failed.set(false);
                    refresh_failed.set(false);
                    ask_first.set(switches);
                    settings.set(Some(next));
                }
                Err(()) if settings.get_untracked().is_some() => refresh_failed.set(true),
                Err(()) => load_failed.set(true),
            }
        });
    };
    refresh();
    let on_change = Callback::new(move |(key, value): (String, Value)| {
        let Some((method, path, body)) = model::save_request(&key, &value) else {
            return;
        };
        busy.set(true);
        save_failed.set(false);
        spawn_local(async move {
            if request(method, path, body).await.is_err() {
                save_failed.set(true);
            }
            busy.set(false);
            refresh();
        });
    });
    let on_ask_first_change = Callback::new(move |(key, ask): (String, bool)| {
        let (method, path, body) = model::ask_first_save_request(&key, ask);
        busy.set(true);
        ask_first_failed.set(false);
        spawn_local(async move {
            match request(method, &path, body).await {
                Ok(_) => {
                    ask_first.update(|items| {
                        if let Some(item) = items.iter_mut().find(|s| s.key == key) {
                            item.ask = ask;
                        }
                    });
                    busy.set(false);
                    refresh();
                }
                Err(()) => {
                    ask_first_failed.set(true);
                    // Re-emit saved switches so the toggled checkbox returns to its saved state.
                    ask_first.set(ask_first.get_untracked());
                    busy.set(false);
                }
            }
        });
    });
    view! {
        <main class="email-settings">
            <Masthead title="Email" compact=true lede="How your assistant uses your email."/>
            {move || (settings.get().is_none() && !load_failed.get()).then(|| view! {
                <p role="status">"Loading email settings…"</p>
            })}
            {move || load_failed.get().then(|| view! {
                <div role="alert"><EmptyState title="Could not load email settings."
                    description="Use Reload page above to try again. Nothing was changed."/></div>
            })}
            {move || refresh_failed.get().then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">
                    "Could not refresh email settings. Showing the last saved choices."</p>
            })}
            {move || save_failed.get().then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">"Could not save email settings. Try again."</p>
            })}
            {move || settings.get().map(|value| view! {
                <SettingsForm
                    settings=value
                    busy=busy.into()
                    on_change
                    ask_first=ask_first.get()
                    ask_first_failed=ask_first_failed.get()
                    on_ask_first_change/>
            })}
        </main>
    }
}
