//! P1 subscription rows and modal. Names, availability and login state come from the server.
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonSize, ButtonVariant, Dialog, Field, FormLabel};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Agent {
    id: String,
    name: String,
    state: String,
    can_manage: bool,
    can_install: bool,
    can_sign_in: bool,
    #[serde(default)]
    can_sign_in_again: bool,
}
#[derive(Clone, Deserialize)]
struct List {
    agents: Vec<Agent>,
    /// Installed agents that have no sign-in here yet.
    #[serde(default)]
    found: Vec<Found>,
}
#[derive(Clone, Deserialize)]
struct Found {
    name: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    login_id: String,
    provider_kind: String,
    status: String,
    authorization_url: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    user_code: Option<String>,
}
fn polls(flow: &Login) -> bool {
    flow.mode.as_deref() == Some("poll")
}

pub async fn post(path: &str, body: Value) -> Result<Value, String> {
    let response = Request::post(path)
        .json(&body)
        .map_err(|_| "Check the form and try again.")?
        .send()
        .await
        .map_err(|_| "Connection unavailable. Try again.")?;
    let value: Value = response
        .json()
        .await
        .map_err(|_| "Response unavailable. Try again.")?;
    if response.ok() {
        Ok(value)
    } else {
        Err(value["message"]
            .as_str()
            .unwrap_or("The action failed. Try again.")
            .to_string())
    }
}
fn poll(
    flow: RwSignal<Option<Login>>,
    error: RwSignal<Option<String>>,
    on_connected: Callback<()>,
) {
    set_timeout(
        move || {
            let Some(Some(current)) = flow.try_get_untracked() else {
                return;
            };
            if current.status == "ready" {
                return;
            }
            spawn_local(async move {
                match post(
                    "/api/onboarding/provider-login/poll",
                    json!({"providerKind":current.provider_kind,"loginId":current.login_id}),
                )
                .await
                .and_then(|v| {
                    serde_json::from_value::<Login>(v)
                        .map_err(|_| "Moss could not read the reply. Try again.".into())
                }) {
                    Ok(next) => {
                        if flow
                            .try_get_untracked()
                            .flatten()
                            .is_none_or(|v| v.login_id != current.login_id || v.status == "ready")
                        {
                            return;
                        }
                        let ready = next.status == "ready";
                        flow.set(Some(next));
                        if ready {
                            on_connected.run(());
                        } else {
                            poll(flow, error, on_connected);
                        }
                    }
                    Err(e) => {
                        if flow
                            .try_get_untracked()
                            .flatten()
                            .is_some_and(|v| v.login_id == current.login_id && v.status != "ready")
                        {
                            error.set(Some(e));
                        }
                    }
                }
            });
        },
        std::time::Duration::from_secs(2),
    );
}
#[component]
pub fn AgentConnections(on_connected: Callback<()>) -> impl IntoView {
    let agents = RwSignal::new(None::<Vec<Agent>>);
    let found = RwSignal::new(Vec::<Found>::new());
    let flow = RwSignal::new(None::<Login>);
    let name = RwSignal::new(String::new());
    let active_agent = RwSignal::new(None::<Agent>);
    let error = RwSignal::new(None::<String>);
    let pending = RwSignal::new(false);
    let code = RwSignal::new(String::new());
    let refresh = Callback::new(move |()| {
        spawn_local(async move {
            match crate::api::get_json::<List>("/api/onboarding/status").await {
                Ok(v) => {
                    found.set(v.found);
                    agents.set(Some(v.agents));
                }
                Err(_) => error.set(Some("AI agents could not be loaded.".into())),
            }
        })
    });
    refresh.run(());
    let connected = Callback::new(move |()| {
        refresh.run(());
        on_connected.run(());
    });
    let close = Callback::new(move |()| {
        if let Some(current) = flow.get_untracked() {
            spawn_local(async move {
                let _ = post(
                    "/api/onboarding/provider-login/cancel",
                    json!({"providerKind":current.provider_kind,"loginId":current.login_id}),
                )
                .await;
            });
        }
        flow.set(None);
        code.set(String::new());
        pending.set(false);
        error.set(None);
        refresh.run(());
    });
    on_cleanup(move || {
        if let Some(current) = flow.get_untracked() {
            spawn_local(async move {
                let _ = post(
                    "/api/onboarding/provider-login/cancel",
                    json!({"providerKind":current.provider_kind,"loginId":current.login_id}),
                )
                .await;
            });
        }
    });
    let act = Callback::new(move |agent: Agent| {
        pending.set(true);
        error.set(None);
        name.set(agent.name.clone());
        active_agent.set(Some(agent.clone()));
        let installing = agent.state == "not_installed";
        spawn_local(async move {
            let path = if installing {
                "/api/onboarding/provider-install"
            } else {
                "/api/onboarding/provider-login/begin"
            };
            match post(path, json!({"providerKind":agent.id})).await {
                Ok(value) => {
                    if installing {
                        refresh.run(());
                    } else if let Ok(login) = serde_json::from_value::<Login>(value) {
                        let ready = login.status == "ready";
                        flow.set(Some(login));
                        if ready {
                            connected.run(());
                        } else {
                            poll(flow, error, connected);
                        }
                    } else {
                        error.set(Some("Sign-in response unavailable. Try again.".into()));
                    }
                }
                Err(e) => error.set(Some(e)),
            }
            pending.set(false);
        });
    });
    let finish = Callback::new(move |_| {
        let Some(current) = flow.get_untracked() else {
            return;
        };
        pending.set(true);
        error.set(None);
        let token = code.get_untracked();
        code.set(String::new());
        spawn_local(async move {
            match post("/api/onboarding/provider-login/submit-token",json!({"providerKind":current.provider_kind,"loginId":current.login_id,"token":token})).await {
                Ok(v)=>{if let Ok(next)=serde_json::from_value::<Login>(v){let ready=next.status=="ready";flow.set(Some(next));if ready {connected.run(());}}},
                Err(e)=>error.set(Some(e))
            }
            pending.set(false);
        });
    });
    view! {
        <section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">"AI agents"</h2></div>
            <Show when=move ||agents.get().is_none() && error.get().is_none()><p class="jds-load" role="status">"Looking for AI agents"</p></Show>
            <Show when=move ||agents.get().is_some_and(|v|v.is_empty()) && found.get().is_empty()><p class="jds-hint">"No AI agents on this server yet"</p></Show>
            <ul class="jds-rows jds-rows--inline">{move ||agents.get().map(|rows|rows.into_iter().map(|agent|{
                let ready=agent.state=="ready";let missing=agent.state=="not_installed";
                let available=if missing{agent.can_install}else{agent.can_sign_in};
                let label=if missing{"Install"}else{"Sign in"};
                let item=agent.clone();
                view!{<li><span class="jds-rows__main"><span class="jds-rows__title">{agent.name}</span></span>
                    <span class="jds-rows__actions">{if ready {let again=agent.can_sign_in_again;let item=item.clone();view!{<span class="jds-badge jds-badge--forest">"Connected"</span>{again.then(||view!{<Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=pending on_click=Callback::new(move |_|act.run(item.clone()))>"Sign in again"</Button>})}}.into_any()}
                    else if available {view!{<Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=pending on_click=Callback::new(move |_|act.run(item.clone()))>{label}</Button>}.into_any()}
                    else{view!{<span class="jds-badge jds-badge--neutral">{if agent.can_manage {"Not available here"} else {"Ask an administrator"}}</span>}.into_any()}}</span>
                </li>}
            }).collect_view())}
                {move ||found.get().into_iter().map(|agent|view!{<li><span class="jds-rows__main"><span class="jds-rows__title">{agent.name}</span><span class="jds-rows__detail">"Not signed in"</span></span>
                    <span class="jds-rows__actions"><span class="jds-badge jds-badge--neutral">"Not tested"</span></span></li>}).collect_view()}
            </ul>
            {move ||if flow.get().is_none(){error.get().map(|e|view!{<crate::pane_head::RetryLine message=e on_retry=Callback::new(move |_|refresh.run(()))/>})}else{None}}
        </section>
        <Show when=move ||flow.get().is_some()>
            <Dialog title=move_title(name) on_close=close>
                <div class="jds-dialog__head"><h2 class="jds-dialog__title">{move ||format!("Sign in to {}",name.get())}</h2></div>
                <div class="jds-dialog__body catalog-choice">
                    <Show when=move ||flow.get().is_some_and(|v|v.status=="ready") fallback=move ||view!{
                        {move ||flow.get().and_then(|v|v.authorization_url).map(|url|view!{<div><a class="jds-btn jds-btn--secondary" href=url target="_blank" rel="noopener noreferrer">"Open sign-in page"</a></div>})}
                        {move ||flow.get().and_then(|v|v.user_code).map(|c|view!{<div class="jds-field"><span class="jds-label">"Enter this code there"</span><strong class="catalog-code" data-testid="device-code">{c}</strong></div>})}
                        <Show when=move ||flow.get().is_some_and(|v|!polls(&v))>
                            <Field><FormLabel control_id="agent-code">"Sign-in code"</FormLabel><input id="agent-code" class="jds-input" type="password" autocomplete="off" placeholder="Paste the code here" maxlength="4096" prop:value=move ||code.get() on:input=move |e|code.set(event_target_value(&e))/></Field>
                        </Show>
                        <p class="jds-load" role="status">{move ||if pending.get(){"Finishing sign-in"}else{"Waiting for sign-in"}}</p>
                    }><p role="status">"Connected. Choose a model, then check chat."</p></Show>
                    {move ||error.get().map(|e|view!{<crate::pane_head::RetryLine message=e on_retry=Callback::new(move |_|{let agent=active_agent.get_untracked();close.run(());if let Some(agent)=agent{act.run(agent);}})/>})}
                </div>
                <div class="jds-dialog__foot">
                    <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_|close.run(()))>{move ||if flow.get().is_some_and(|v|v.status=="ready"){"Done"}else{"Cancel"}}</Button>
                    <Show when=move ||flow.get().is_some_and(|v|v.status!="ready"&&!polls(&v))><Button disabled=Signal::derive(move ||pending.get() ||code.get().is_empty()) on_click=finish>"Finish sign-in"</Button></Show>
                </div>
            </Dialog>
        </Show>
    }
}
fn move_title(name: RwSignal<String>) -> String {
    format!("Sign in to {}", name.get_untracked())
}
