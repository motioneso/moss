//! P1's compatible-endpoint block and account model choice. Subscription sign-in is pending.
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonType, ButtonVariant, Field, FormLabel};
use serde::Deserialize;
use serde_json::{json, Value};
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    id: String,
    name: String,
    provider: String,
    needs_activation: bool,
}
#[derive(Clone, Deserialize)]
struct Provider {
    id: String,
    name: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    models: Vec<Model>,
    providers: Vec<Provider>,
    selected_model_id: Option<String>,
    can_add_provider: bool,
    credential_storage_ready: bool,
    override_enabled: bool,
}
async fn write(path: &str, method: &str, body: Value) -> Result<Settings, String> {
    let request = if method == "PUT" {
        Request::put(path)
    } else {
        Request::post(path)
    };
    let response = request
        .json(&body)
        .map_err(|_| "Check the form and try again.")?
        .send()
        .await
        .map_err(|_| "Connection unavailable. Try again.")?;
    if !response.ok() {
        // The server's response is bounded plain guidance, never a provider error body.
        let value: Value = response.json().await.unwrap_or_default();
        return Err(value["message"]
            .as_str()
            .unwrap_or("AI settings could not be saved. Try again.")
            .to_string());
    }
    response
        .json()
        .await
        .map_err(|_| "AI settings could not be read. Try again.".into())
}
#[component]
pub fn AiSettings() -> impl IntoView {
    let settings = RwSignal::new(None::<Settings>);
    let selected = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let status = RwSignal::new(String::new());
    let pending = RwSignal::new(false);
    let name = RwSignal::new(String::new());
    let address = RwSignal::new(String::new());
    let key = RwSignal::new(String::new());
    let accept = Callback::new(move |value: Settings| {
        selected.set(value.selected_model_id.clone().unwrap_or_default());
        settings.set(Some(value));
    });
    let reload = Callback::new(move |()| {
        pending.set(true);
        error.set(None);
        status.set("Reading AI settings…".into());
        spawn_local(async move {
            match crate::api::get_json::<Settings>("/api/ai/providers").await {
                Ok(v) => {
                    accept.run(v);
                    status.set(String::new());
                }
                Err(_) => {
                    error.set(Some("AI settings could not be read. Try again.".into()));
                    status.set(String::new());
                }
            }
            pending.set(false);
        });
    });
    reload.run(());
    let add = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        if pending.get_untracked() {
            return;
        }
        let body = json!({"name":name.get_untracked(),"address":address.get_untracked(),"apiKey":key.get_untracked()});
        key.set(String::new());
        pending.set(true);
        error.set(None);
        status.set("Reading the provider's models…".into());
        spawn_local(async move {
            match write("/api/ai/providers", "POST", body).await {
                Ok(v) => {
                    accept.run(v);
                    name.set(String::new());
                    address.set(String::new());
                    status.set("Provider added. Choose a model.".into());
                }
                Err(e) => {
                    error.set(Some(e));
                    status.set(String::new());
                }
            }
            pending.set(false);
        });
    };
    let save = Callback::new(move |_| {
        if pending.get_untracked() {
            return;
        }
        let id = selected.get_untracked();
        pending.set(true);
        error.set(None);
        status.set("Saving model…".into());
        spawn_local(async move {
            match write(
                "/api/ai/chat-model-override",
                "PUT",
                json!({"modelId":if id.is_empty(){None}else{Some(id)}}),
            )
            .await
            {
                Ok(v) => {
                    accept.run(v);
                    status.set("Model saved.".into());
                }
                Err(e) => {
                    error.set(Some(e));
                    status.set(String::new());
                }
            }
            pending.set(false);
        });
    });
    view! {
        <div class="catalog-page ai-settings">
            <header class="catalog-head"><div><p class="jds-eyebrow">"Settings / AI"</p><h1>"Connect your AI"</h1></div></header>
            <p role="status" aria-live="polite">{move ||status.get()}</p>
            {move ||error.get().map(|e|view!{<p role="alert">{e}</p><Button variant=ButtonVariant::Secondary disabled=pending on_click=Callback::new(move |_|reload.run(()))>"Retry"</Button>})}
            <div class="ai-settings-grid">
                <div>
                    <section class="jds-brief"><h2>"Sign in with a subscription"</h2><p>"Subscription sign-in isn't available here yet."</p></section>
                    <section class="jds-brief"><h2>"Use an API key"</h2>
                        {move ||settings.get().map(|v|view!{
                            <For each=move ||v.providers.clone() key=|p|p.id.clone() let:p><div class="catalog-row"><strong>{p.name}</strong></div></For>
                        })}
                        <Show when=move ||settings.get().is_some_and(|s|s.can_add_provider && s.credential_storage_ready)>
                            <form class="ai-settings-form" on:submit=add>
                                <Field><FormLabel control_id="ai-name">"Name"</FormLabel><input id="ai-name" class="jds-input" required maxlength="128" disabled=move ||pending.get() prop:value=move ||name.get() on:input=move |e|name.set(event_target_value(&e))/></Field>
                                <Field><FormLabel control_id="ai-address">"Address"</FormLabel><input id="ai-address" class="jds-input" type="url" required placeholder="https://your-endpoint.example" disabled=move ||pending.get() prop:value=move ||address.get() on:input=move |e|address.set(event_target_value(&e))/></Field>
                                <Field><FormLabel control_id="ai-key">"API key"</FormLabel><input id="ai-key" class="jds-input" type="password" autocomplete="off" maxlength="16384" disabled=move ||pending.get() prop:value=move ||key.get() on:input=move |e|key.set(event_target_value(&e))/></Field>
                                <Button kind=ButtonType::Submit disabled=pending>"Add and check"</Button>
                            </form>
                        </Show>
                        <Show when=move ||settings.get().is_some_and(|s|s.can_add_provider && !s.credential_storage_ready)><p>"AI connections aren't available on this install yet."</p></Show>
                        <Show when=move ||settings.get().is_some_and(|s|!s.can_add_provider)><p>"Ask an administrator to add a provider."</p></Show>
                    </section>
                </div>
                <section class="jds-brief"><h2>"Chat model"</h2><p>"API-key chat isn't available here yet."</p><p>"Choose a model that supports chat. Saving a disabled model enables it for chat."</p>
                    <Show when=move ||settings.get().is_some_and(|s|!s.override_enabled)><p>"Personal model choices are turned off by an administrator."</p></Show>
                    <div class="ai-settings-form">
                        <Field><FormLabel control_id="ai-model">"Model"</FormLabel><select id="ai-model" class="jds-select" disabled=move ||pending.get() prop:value=move ||selected.get() on:change=move |e|selected.set(event_target_value(&e))>
                            <option value="">"Use the default"</option>
                            {move ||settings.get().map(|v|v.models.into_iter().map(|m|view!{<option value=m.id.clone() selected=move ||selected.get()==m.id>{format!("{} · {}{}",m.provider,m.name,if m.needs_activation {" · not enabled"} else {""})}</option>}).collect_view())}
                        </select></Field>
                        <div class="catalog-actions"><Button variant=ButtonVariant::Quiet disabled=pending on_click=Callback::new(move |_|reload.run(()))>"Reload models"</Button><Button disabled=Signal::derive(move ||pending.get() ||settings.get().is_none()) on_click=save>"Save as chat model"</Button></div>
                    </div>
                </section>
            </div>
        </div>
    }
}
