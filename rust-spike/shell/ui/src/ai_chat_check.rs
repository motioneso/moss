//! A check is a real drawer turn, not an endpoint ping or a sample answer.
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonVariant};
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
                        let ok = reply.is_some_and(|m| {
                            !m.text.is_empty()
                                && !m.text.starts_with("Moss could not reach your agent:")
                        });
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
                    .map_err(|_| "Chat response unavailable.".into())
            }) {
                Ok(_) => wait(pending, result, before, started, passed),
                Err(e) => {
                    pending.set(false);
                    result.set(Some(Err(e)));
                }
            }
        });
    });
    view! {<section class="jds-brief"><div class="jds-brief__head"><h2 class="jds-brief__title">"Check chat"</h2></div><div class="catalog-actions">
        <Button variant=ButtonVariant::Secondary disabled=Signal::derive(move ||pending.get() ||!ready.get()) on_click=send>"Send a test message"</Button>
        <Show when=move ||pending.get()><p role="status">"Waiting for a reply…"</p></Show>
        {move ||result.get().map(|v|match v {Ok(text)=>view!{<p role="status">{text}</p>}.into_any(),Err(text)=>view!{<p role="alert">{text}</p>}.into_any()})}
    </div></section>}
}
