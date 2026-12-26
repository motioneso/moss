//! A check is a real drawer turn, not an endpoint ping or a sample answer.
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonSize, ButtonVariant};
use moss_shell_contract::{ChatRole, ChatThread};

fn wait(
    pending: RwSignal<bool>,
    result: RwSignal<Option<Result<String, String>>>,
    before: Vec<String>,
    started: f64,
    passed: Option<RwSignal<bool>>,
) {
    set_timeout(
        move || {
            spawn_local(async move {
                if pending.try_get_untracked() != Some(true) {
                    return;
                }
                if js_sys::Date::now() - started > 120_000.0 {
                    pending.set(false);
                    result.set(Some(
                        Err("The test message got no reply. Try again.".into()),
                    ));
                    return;
                }
                match crate::api::chat_thread().await {
                    Ok(thread) if !thread.running => {
                        pending.set(false);
                        let reply = thread
                            .messages
                            .iter()
                            .find(|m| m.role == ChatRole::Assistant && !before.contains(&m.id));
                        let ok = reply.is_some_and(|m| m.is_successful_reply());
                        if let Some(passed) = passed {
                            passed.set(ok);
                        }
                        result.set(Some(if ok {
                            Ok(format!(
                                "Chat works · {:.1} s",
                                (js_sys::Date::now() - started) / 1000.0
                            ))
                        } else {
                            Err("The test message got no reply. Try again.".into())
                        }));
                    }
                    Ok(_) => wait(pending, result, before, started, passed),
                    Err(_) => {
                        pending.set(false);
                        result.set(Some(Err("Chat could not be checked. Try again.".into())));
                    }
                }
            })
        },
        std::time::Duration::from_millis(500),
    );
}
#[component]
pub fn ChatCheck(
    ready: Signal<bool>,
    #[prop(optional)] passed: Option<RwSignal<bool>>,
) -> impl IntoView {
    let pending = RwSignal::new(false);
    let result = RwSignal::new(None::<Result<String, String>>);
    let send = Callback::new(move |_| {
        pending.set(true);
        if let Some(passed) = passed {
            passed.set(false);
        }
        result.set(None);
        spawn_local(async move {
            let before = crate::api::chat_thread()
                .await
                .map(|t| t.messages.into_iter().map(|m| m.id).collect())
                .unwrap_or_default();
            let started = js_sys::Date::now();
            let outcome=crate::agent_signin::post("/api/chat/messages",serde_json::json!({"text":"Say hello in one short sentence.","fresh_conversation":true})).await;
            match outcome.and_then(|v| {
                serde_json::from_value::<ChatThread>(v)
                    .map_err(|_| "Moss could not read the reply. Try again.".into())
            }) {
                Ok(_) => wait(pending, result, before, started, passed),
                Err(e) => {
                    pending.set(false);
                    result.set(Some(Err(e)));
                }
            }
        });
    });
    view! {
        <div class="jds-setting">
            <span class="jds-setting__label">"Check chat"
                {move ||result.get().map(|v|match v {
                    Ok(text)=>view!{<span class="jds-setting__detail" role="status">{text}</span>}.into_any(),
                    Err(text)=>view!{<span class="jds-hint jds-hint--error" role="alert">{text}</span>}.into_any(),
                })}
                <Show when=move ||pending.get()><span class="jds-setting__detail" role="status">"Waiting for a reply"</span></Show>
            </span>
            <div class="jds-setting__control">
                <Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=Signal::derive(move ||pending.get() ||!ready.get()) on_click=send>"Send a test message"</Button>
            </div>
        </div>
    }
}
