//! P1 AI connection and model settings.
use crate::pane_head::PaneHead;
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonSize, ButtonType, ButtonVariant, Field, FormLabel, PlanNote};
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
#[serde(rename_all = "camelCase")]
struct Provider {
    id: String,
    name: String,
    auth_method: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    models: Vec<Model>,
    providers: Vec<Provider>,
    selected_model_id: Option<String>,
    chat_ready: bool,
    can_add_provider: bool,
    credential_storage_ready: bool,
    override_enabled: bool,
    local_sockets_open: bool,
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
        .map_err(|_| "AI settings could not be loaded.".into())
}
#[component]
pub fn AiSettings() -> impl IntoView {
    let setup = crate::setup_steps::active();
    let checked = RwSignal::new(false);
    let settings = RwSignal::new(None::<Settings>);
    let selected = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let status = RwSignal::new(String::new());
    let pending = RwSignal::new(false);
    let name = RwSignal::new(String::new());
    let address = RwSignal::new(String::new());
    let key = RwSignal::new(String::new());
    let accept = Callback::new(move |value: Settings| {
        checked.set(false);
        selected.set(value.selected_model_id.clone().unwrap_or_default());
        settings.set(Some(value));
    });
    let reload = Callback::new(move |()| {
        pending.set(true);
        error.set(None);
        status.set("Loading AI settings".into());
        spawn_local(async move {
            match crate::api::get_json::<Settings>("/api/ai/providers").await {
                Ok(v) => {
                    accept.run(v);
                    status.set(String::new());
                }
                Err(_) => {
                    error.set(Some("AI settings could not be loaded.".into()));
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
        status.set("Loading the provider's models".into());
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
        let path = if settings.get_untracked().is_some_and(|v| v.can_add_provider) {
            "/api/ai/chat-default"
        } else {
            "/api/ai/chat-model-override"
        };
        pending.set(true);
        error.set(None);
        status.set("Saving model".into());
        spawn_local(async move {
            match write(
                path,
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
    let refresh_models = Callback::new(move |_| {
        pending.set(true);
        error.set(None);
        status.set("Refreshing models".into());
        spawn_local(async move {
            match write("/api/ai/models/refresh", "POST", json!({})).await {
                Ok(v) => {
                    accept.run(v);
                    status.set("Models refreshed.".into());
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
            <PaneHead title=if setup {"Connect your AI"} else {"AI"}/>
            <p role="status" aria-live="polite" class="jds-hint ai-settings__status">{move ||status.get()}</p>
            {move ||error.get().map(|e|view!{<crate::pane_head::RetryLine message=e disabled=pending on_retry=Callback::new(move |_|reload.run(()))/>})}
            <Show when=move ||settings.get().is_some_and(|s|s.local_sockets_open)>
                <div role="note" class="ai-settings-warning"><PlanNote>"One person's agent may be able to reach another person's sign-in on this server."</PlanNote></div>
            </Show>
            <crate::agent_signin::AgentConnections on_connected=reload/>
            <section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">"Use an API key"</h2></div>
                <ul class="jds-rows">{move ||settings.get().map(|v|view!{
                    <For each=move ||{v.providers.iter().filter(|p|p.auth_method=="api_key").cloned().collect::<Vec<_>>()} key=|p|p.id.clone() let:p><li><span class="jds-rows__main"><span class="jds-rows__title">{p.name}</span></span></li></For>
                })}</ul>
                <Show when=move ||settings.get().is_some_and(|s|s.can_add_provider && s.credential_storage_ready)>
                    <form class="ai-settings-form" on:submit=add>
                        <Field><FormLabel control_id="ai-name">"Name"</FormLabel><input id="ai-name" class="jds-input" required maxlength="128" disabled=move ||pending.get() prop:value=move ||name.get() on:input=move |e|name.set(event_target_value(&e))/></Field>
                        <Field><FormLabel control_id="ai-address">"Address"</FormLabel><input id="ai-address" class="jds-input" type="url" required placeholder="https://your-endpoint.example" disabled=move ||pending.get() prop:value=move ||address.get() on:input=move |e|address.set(event_target_value(&e))/></Field>
                        <Field><FormLabel control_id="ai-key">"API key"</FormLabel><input id="ai-key" class="jds-input" type="password" autocomplete="off" maxlength="16384" disabled=move ||pending.get() prop:value=move ||key.get() on:input=move |e|key.set(event_target_value(&e))/></Field>
                        <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary disabled=pending>"Add and check"</Button>
                    </form>
                </Show>
                <Show when=move ||settings.get().is_some_and(|s|s.can_add_provider && !s.credential_storage_ready)><p class="jds-hint">"AI connections are not available on this server"</p></Show>
                <Show when=move ||settings.get().is_some_and(|s|!s.can_add_provider)><p class="jds-hint">"Ask an administrator to add a provider."</p></Show>
            </section>
            <section class="jds-setting-section" hidden=move ||setup && !settings.get().is_some_and(|s|s.chat_ready || !s.models.is_empty())><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">"Chat"</h2></div>
                <Show when=move ||settings.get().is_some_and(|s|!s.override_enabled && !s.can_add_provider)><p class="jds-hint">"Personal model choices are turned off by an administrator."</p></Show>
                <div class="jds-setting">
                    <label class="jds-setting__label" for="ai-model">"Chat model"</label>
                    <div class="jds-setting__control ai-settings__model">
                        <span class="jds-selectwrap"><select id="ai-model" class="jds-select" disabled=move ||pending.get() prop:value=move ||selected.get() on:change=move |e|selected.set(event_target_value(&e))>
                            <option value="">"Use the default"</option>
                            {move ||settings.get().map(|v|v.models.into_iter().map(|m|view!{<option value=m.id.clone() selected=move ||selected.get()==m.id>{format!("{} · {}{}",m.provider,m.name,if m.needs_activation {" · not enabled"} else {""})}</option>}).collect_view())}
                        </select></span>
                        <Show when=move ||settings.get().is_some_and(|s|s.can_add_provider)><Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=pending on_click=refresh_models>"Refresh models"</Button></Show>
                        <Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=Signal::derive(move ||pending.get() ||settings.get().is_none()) on_click=save>"Save"</Button>
                    </div>
                </div>
                <crate::ai_chat_check::ChatCheck passed=checked ready=Signal::derive(move ||settings.get().is_some_and(|v|v.chat_ready))/>
            </section>
            <Show when=move || !setup><crate::ai_yolo::YoloSettings is_admin=Signal::derive(move || settings.get().is_some_and(|v| v.can_add_provider))/></Show>
            <Show when=move ||setup><div class="catalog-actions ai-settings__next">
                <a class="jds-btn jds-btn--secondary" href="/settings/sharing?setup=1">"Skip for now"</a>
                <Button disabled=Signal::derive(move ||!checked.get()) on_click=Callback::new(move |_|{if let Some(w)=web_sys::window(){let _=w.location().set_href("/settings/sharing?setup=1");}})>"Continue"</Button>
            </div></Show>
        </div>
    }
}
