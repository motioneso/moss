//! Agent chat view inside the chat drawer (Stage 1 P5).
//!
//! - Sub-header bar: agent program, **Look only** tag when read-only, **Unmarked senders** chip.
//! - Coordinator chats get the composer for the linked account; task chats are read-only with no
//!   composer.
//! - JS-723 display filter: hides herdr's coordinator setup text in the coordinator's first message
//!   without altering stored or backend data.

use std::time::Duration;

use gloo_net::http::Request;
use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agents_drawer::ActiveAgentChat;
use crate::frame::Icon;
use crate::{api, icons};

const POLL_WORKING: Duration = Duration::from_secs(2);
const POLL_IDLE: Duration = Duration::from_secs(5);

const SETUP_PREFIXES: &[&str] = &[
    "You are the coordinator of one space in Herdr",
    "You are the assistant for one space in Herdr",
];

const SETUP_CLOSERS: &[&str] = &[
    "If the person's first message follows these instructions, it is your first ask: start on it. Otherwise say in one short line that you are ready, then wait for the person.",
    "Otherwise say in one short line that you are ready, then wait for the person.",
];

/// JS-723 display filter: strips herdr's coordinator setup prompt from a coordinator's first
/// message. Returns `None` if the message contains only setup text, or `Some(remainder)` if the
/// person's actual first message follows the setup block. Never modifies stored data.
pub fn strip_coordinator_setup_prefix(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    // Handle optional YAML frontmatter before the setup prompt.
    let body = if let Some(rest) = trimmed.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            rest[end + 4..].trim_start()
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    if !SETUP_PREFIXES.iter().any(|p| body.starts_with(p)) {
        return Some(text.to_string());
    }
    for closer in SETUP_CLOSERS {
        if let Some(pos) = body.find(closer) {
            let after = body[pos + closer.len()..].trim();
            return if after.is_empty() {
                None
            } else {
                Some(after.to_string())
            };
        }
    }
    // Setup prefix present with no recognisable trailing user message: hide the setup block.
    None
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentChatMessage {
    pub id: String,
    pub sender: String,
    #[serde(default)]
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub settled: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentChatViewData {
    pub key: String,
    pub source: String,
    pub reachable: bool,
    pub is_coordinator: bool,
    pub can_send: bool,
    #[serde(default)]
    pub space_name: Option<String>,
    #[serde(default)]
    pub task_ref: Option<String>,
    #[serde(default)]
    pub task_title: Option<String>,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub working: bool,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub unmarked_senders: bool,
    #[serde(default)]
    pub messages: Vec<AgentChatMessage>,
}

fn encode_key(key: &str) -> String {
    js_sys::encode_uri_component(key).into()
}

fn program_label(program: &str) -> String {
    match program.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "opencode" => "OpenCode".into(),
        "gemini" | "agy" => "Gemini".into(),
        other if other.is_empty() => String::new(),
        _ => program.to_string(),
    }
}

fn sender_label(sender: &str) -> &'static str {
    match sender {
        "person" => "You",
        "coordinator" => "Coordinator",
        "agent" => "Agent",
        "moss" => "Moss",
        "schedule" => "Schedule",
        _ => "Unmarked",
    }
}

async fn send_agent_message(key: &str, text: &str) -> Result<(), String> {
    let url = format!("/api/agents/chats/{}/send", encode_key(key));
    let response = Request::post(&url)
        .json(&json!({ "text": text }))
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|_| "Could not reach Moss. Try again.".to_string())?;
    if !response.ok() {
        let msg = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("Send failed ({})", response.status()));
        return Err(msg);
    }
    Ok(())
}

#[component]
pub fn AgentChatView(
    #[prop(into)] active: Signal<ActiveAgentChat>,
) -> impl IntoView {
    let data = RwSignal::new(None::<AgentChatViewData>);
    let load_error = RwSignal::new(None::<String>);
    let send_error = RwSignal::new(None::<String>);
    let draft = RwSignal::new(String::new());
    let sending = RwSignal::new(false);
    let body_ref = NodeRef::<html::Div>::new();
    let poll_gen = StoredValue::new(0u64);

    on_cleanup(move || {
        let _ = poll_gen.try_update_value(|g| *g = g.wrapping_add(1));
    });

    let load_now = move |key: String, gen_id: u64| {
        spawn_local(async move {
            let url = format!("/api/agents/chats/{}", encode_key(&key));
            match api::get_json::<AgentChatViewData>(&url).await {
                Ok(view_data) => {
                    if poll_gen.try_get_value() != Some(gen_id) {
                        return;
                    }
                    load_error.set(None);
                    let is_working = view_data.working;
                    data.set(Some(view_data));
                    schedule_chat_poll(key, data, load_error, poll_gen, gen_id, is_working);
                }
                Err(e) => {
                    if poll_gen.try_get_value() != Some(gen_id) {
                        return;
                    }
                    if data.get_untracked().is_none() {
                        load_error.set(Some(e));
                    }
                    schedule_chat_poll(key, data, load_error, poll_gen, gen_id, false);
                }
            }
        });
    };

    Effect::new(move |_| {
        let current = active.get();
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        data.set(None);
        load_error.set(None);
        send_error.set(None);
        load_now(current.key, next);
    });

    Effect::new(move |_| {
        let _len = data.with(|d| d.as_ref().map_or(0, |v| v.messages.len()));
        request_animation_frame(move || {
            if let Some(body) = body_ref.get_untracked() {
                body.set_scroll_top(body.scroll_height());
            }
        });
    });

    let send = move || {
        if sending.get_untracked() {
            return;
        }
        let text = draft.get_untracked();
        if text.trim().is_empty() {
            return;
        }
        let key = active.get_untracked().key;
        sending.set(true);
        send_error.set(None);
        draft.set(String::new());
        spawn_local(async move {
            match send_agent_message(&key, &text).await {
                Ok(()) => {
                    let gen_id = poll_gen.get_value().wrapping_add(1);
                    poll_gen.set_value(gen_id);
                    load_now(key, gen_id);
                }
                Err(err) => {
                    if draft.get_untracked().is_empty() {
                        draft.set(text);
                    }
                    send_error.set(Some(err));
                }
            }
            sending.set(false);
        });
    };

    view! {
        <div class="chatd-agentbar" data-agent-bar="true">
            <span class="chatd-agentbar__meta">
                {move || {
                    let view_data = data.get();
                    let can_send = view_data.as_ref().map_or(active.get().is_coordinator, |d| d.can_send);
                    let unmarked = view_data.as_ref().is_some_and(|d| d.unmarked_senders);
                    let program = view_data
                        .as_ref()
                        .and_then(|d| d.program.as_deref())
                        .map(program_label)
                        .filter(|s| !s.is_empty());
                    view! {
                        {(!can_send).then(|| view! {
                            <span class="jds-badge jds-badge--neutral" data-agent-look-only="true">"Look only"</span>
                        })}
                        {program.map(|p| view! { <span>{p}</span> })}
                        {unmarked.then(|| view! {
                            <span class="jds-badge jds-badge--amber" data-agent-unmarked="true">"Unmarked senders"</span>
                        })}
                    }
                }}
            </span>
        </div>

        <div class="chatd__body-wrap">
            <div class="chatd__body" node_ref=body_ref>
                {move || load_error.get().map(|e| view! {
                    <p class="form-error">{format!("Agent chat couldn't load. {e}")}</p>
                })}
                {move || {
                    let Some(view_data) = data.get() else {
                        return ().into_any();
                    };
                    let is_coord = view_data.is_coordinator;
                    let reachable = view_data.reachable;
                    let visible_messages: Vec<(String, String, String)> = view_data
                        .messages
                        .into_iter()
                        .enumerate()
                        .filter_map(|(idx, m)| {
                            let display_text = if is_coord && idx == 0 {
                                strip_coordinator_setup_prefix(&m.text)?
                            } else {
                                m.text
                            };
                            if display_text.trim().is_empty() {
                                return None;
                            }
                            Some((m.id, m.sender, display_text))
                        })
                        .collect();
                    view! {
                        <div class="chatd-thread" data-agent-thread="true">
                            {(!reachable).then(|| view! {
                                <p class="chatd-agent-notice" role="status">
                                    "herdr is not reachable. Showing saved messages."
                                </p>
                            })}
                            {visible_messages.is_empty().then(|| view! {
                                <p class="chatd-conversations__empty" role="status">"No messages yet."</p>
                            })}
                            {visible_messages.into_iter().map(|(_id, sender, text)| {
                                let is_me = sender == "person";
                                let origin = sender_label(&sender);
                                if is_me {
                                    view! {
                                        <div class="chatd-msg chatd-msg--me">
                                            <div class="chatd-agent-col chatd-agent-col--me">
                                                <span class="chatd-agent-origin">{origin}</span>
                                                <div class="chatd-bubble">{text}</div>
                                            </div>
                                        </div>
                                    }.into_any()
                                } else {
                                    view! {
                                        <div class="chatd-msg">
                                            <span class="chatd-msg__av">
                                                <Icon svg=icons::CPU name="cpu" size=14 />
                                            </span>
                                            <div class="chatd-agent-col">
                                                <span class="chatd-agent-origin">{origin}</span>
                                                <div class="chatd-bubble">
                                                    <div class="chatd-md">
                                                        <crate::chat_md::Markdown text=text streaming=false />
                                                    </div>
                                                </div>
                                            </div>
                                        </div>
                                    }.into_any()
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }}
            </div>
        </div>

        <Show when=move || data.get().is_some_and(|d| d.can_send)>
            <div class="chatd-overlay-background">
                <div class="chatd__composer" data-agent-composer="true">
                    {move || send_error.get().map(|e| view! { <p class="form-error" role="alert">{e}</p> })}
                    <div class="chatd-input">
                        <textarea
                            aria-label="Message the coordinator"
                            placeholder="Message the coordinator…"
                            rows="1"
                            prop:value=move || draft.get()
                            disabled=move || sending.get()
                            on:input=move |event| draft.set(event_target_value(&event))
                            on:keydown=move |event: ev::KeyboardEvent| {
                                if event.key() == "Enter" && !event.shift_key() && !event.is_composing() {
                                    event.prevent_default();
                                    send();
                                }
                            }
                        ></textarea>
                        <button
                            class="chatd-send"
                            aria-label="Send"
                            title="Send"
                            type="button"
                            disabled=move || sending.get() || draft.with(|d| d.trim().is_empty())
                            on:click=move |_| send()
                        >
                            <Icon svg=icons::ARROW_UP name="arrow-up" size=17 />
                        </button>
                    </div>
                </div>
            </div>
        </Show>
    }
}

fn schedule_chat_poll(
    key: String,
    data: RwSignal<Option<AgentChatViewData>>,
    load_error: RwSignal<Option<String>>,
    poll_gen: StoredValue<u64>,
    generation: u64,
    working: bool,
) {
    let delay = if working { POLL_WORKING } else { POLL_IDLE };
    set_timeout(
        move || {
            if poll_gen.try_get_value() != Some(generation) {
                return;
            }
            spawn_local(async move {
                if poll_gen.try_get_value() != Some(generation) {
                    return;
                }
                let url = format!("/api/agents/chats/{}", encode_key(&key));
                let next_working = match api::get_json::<AgentChatViewData>(&url).await {
                    Ok(view_data) => {
                        if poll_gen.try_get_value() != Some(generation) {
                            return;
                        }
                        load_error.set(None);
                        let w = view_data.working;
                        if data.with_untracked(|cur| cur.as_ref() != Some(&view_data)) {
                            data.set(Some(view_data));
                        }
                        w
                    }
                    Err(_) => false,
                };
                if poll_gen.try_get_value() == Some(generation) {
                    schedule_chat_poll(key, data, load_error, poll_gen, generation, next_working);
                }
            });
        },
        delay,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_herdr_setup_only_first_message() {
        let setup = "You are the coordinator of one space in Herdr, a desktop app for terminals.\n\nRules:\n- Never write code.\n\nIf the person's first message follows these instructions, it is your first ask: start on it. Otherwise say in one short line that you are ready, then wait for the person.\n";
        assert_eq!(strip_coordinator_setup_prefix(setup), None);
    }

    #[test]
    fn keeps_trailing_user_prompt_after_setup_block() {
        let setup = "---\nname: assistant\n---\nYou are the coordinator of one space in Herdr.\n\nOtherwise say in one short line that you are ready, then wait for the person.\n\nPlease check JS-756 status.";
        assert_eq!(
            strip_coordinator_setup_prefix(setup),
            Some("Please check JS-756 status.".to_string())
        );
    }

    #[test]
    fn leaves_normal_messages_untouched() {
        let normal = "Pick up GP-15 next.";
        assert_eq!(
            strip_coordinator_setup_prefix(normal),
            Some(normal.to_string())
        );
    }
}
