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
use moss_shell_contract::strip_coordinator_setup_prefix;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agents_drawer::ActiveAgentChat;
use crate::frame::Icon;
use crate::{api, icons};

const POLL_WORKING: Duration = Duration::from_secs(2);
const POLL_IDLE: Duration = Duration::from_secs(5);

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
        "" => String::new(),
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
        .map_err(crate::api::unreachable)?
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

/// How close to the end still counts as reading the end.
const AT_END_PX: i32 = 24;

#[derive(Debug, PartialEq)]
enum Scroll {
    End,
    /// The named request card from its first line, or the end if the rest fits.
    Card(String),
    /// The named card's first line, only if it now starts above the view.
    Reveal(String),
    Stay,
}

/// Where the chat goes after its messages or cards change. `before` and `now` hold the ids
/// of the cards on screen. A reader away from the end of a chat with cards is left there.
fn scroll_after(before: &[String], now: &[String], at_end: bool) -> Scroll {
    let new = now.iter().find(|id| !before.contains(id));
    if let Some(new) = new.filter(|_| before.is_empty() || at_end) {
        return Scroll::Card(new.clone());
    }
    if let Some(left) = before.iter().position(|id| !now.contains(id)) {
        // The card that moves into the gap may arrive there with its start out of view.
        let next = before[left + 1..]
            .iter()
            .find(|id| now.contains(id))
            .or(new);
        return next.map_or(Scroll::Stay, |id| Scroll::Reveal(id.clone()));
    }
    if before == now && (now.is_empty() || at_end) {
        Scroll::End
    } else {
        Scroll::Stay
    }
}

/// Whether the view reads the end of the chat.
fn reads_end(body: &web_sys::HtmlDivElement) -> bool {
    body.scroll_height() - body.scroll_top() - body.client_height() <= AT_END_PX
}

/// Returns whether it placed the view.
fn apply_scroll(body: &web_sys::HtmlDivElement, scroll: Scroll) -> bool {
    // How far the card's first line sits below the top of the view.
    let below_top = |id: String| {
        let id = id.replace('\\', "\\\\").replace('"', "\\\"");
        let card = body.query_selector(&format!("[data-ask-id=\"{id}\"]"));
        let top = card.ok().flatten()?.get_bounding_client_rect().top();
        Some((top - body.get_bounding_client_rect().top()) as i32)
    };
    let by = match scroll {
        Scroll::End => {
            body.set_scroll_top(body.scroll_height());
            return true;
        }
        Scroll::Card(id) => below_top(id),
        Scroll::Reveal(id) => below_top(id).filter(|gap| *gap < 0),
        Scroll::Stay => None,
    };
    if let Some(by) = by {
        body.set_scroll_top(body.scroll_top() + by);
    }
    by.is_some()
}

#[component]
pub fn AgentChatView(
    #[prop(into)] active: Signal<ActiveAgentChat>,
    /// True while the Conversations list lies over this chat.
    #[prop(into)]
    covered: Signal<bool>,
) -> impl IntoView {
    let data = RwSignal::new(None::<AgentChatViewData>);
    let load_error = RwSignal::new(None::<String>);
    let send_error = RwSignal::new(None::<String>);
    let draft = RwSignal::new(String::new());
    let sending = RwSignal::new(false);
    let body_ref = NodeRef::<html::Div>::new();
    let poll_gen = StoredValue::new(0u64);
    // Set by scroll events and our own scrolls, so it describes the view before new content.
    let at_end = StoredValue::new(true);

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
        at_end.set_value(true);
        load_error.set(None);
        send_error.set(None);
        load_now(current.key, next);
    });

    let cards = RwSignal::new(Vec::<String>::new());
    let scrolled = RwSignal::new(());
    Effect::new(move |before: Option<Vec<String>>| {
        let loaded = data.with(Option::is_some);
        let now = cards.get();
        let before = before.unwrap_or_default();
        let after = now.clone();
        // A hidden window holds frames back, so several can run together on its return. Each
        // decides from where the one before it left the view.
        request_animation_frame(move || {
            let (Some(body), Some(at_end_now)) = (body_ref.get_untracked(), at_end.try_get_value())
            else {
                return;
            };
            if apply_scroll(&body, scroll_after(&before, &after, at_end_now)) {
                at_end.set_value(reads_end(&body));
            }
        });
        if loaded {
            now
        } else {
            Vec::new()
        }
    });
    let note_position = move |_| {
        if let Some(body) = body_ref.get_untracked() {
            at_end.set_value(reads_end(&body));
        }
        scrolled.set(());
    };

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
            <div class="chatd__body" node_ref=body_ref on:scroll=note_position>
                {move || load_error.get().map(|_| view! {
                    <div class="jds-empty chatd-blank" role="alert">
                        <p class="jds-empty__title">"This chat could not be loaded"</p>
                    </div>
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
                                <p class="chatd-conversations__empty" role="status">"No messages yet"</p>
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
                                                <Icon svg=icons::BOT name="bot" size=14 />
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
                // Outside the thread's own redraw, so typed answers survive each poll.
                <Show when=move || data.get().is_some_and(|d| d.is_coordinator && d.can_send)>
                    <crate::agent_asks::AskList
                        coordinator=Signal::derive(move || active.get().key)
                        thread=Signal::derive(move || data.track())
                        cards=cards
                        scrolled=scrolled
                        covered=covered
                    />
                </Show>
            </div>
        </div>

        <Show when=move || data.get().is_some_and(|d| d.can_send)>
            <div class="chatd-overlay-background">
                <div class="chatd__composer" data-agent-composer="true">
                    {move || send_error.get().map(|e| view! { <p class="form-error" role="alert">{e}</p> })}
                    <div class="chatd-input">
                        <textarea
                            aria-label="Message the coordinator"
                            placeholder="Message the coordinator"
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
                        <span class="chatd-input__gap"></span>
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

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn a_chat_without_cards_follows_new_messages() {
        for at_end in [true, false] {
            assert_eq!(scroll_after(&[], &[], at_end), Scroll::End);
        }
    }

    #[test]
    fn a_first_card_shows_from_its_first_line() {
        for at_end in [true, false] {
            assert_eq!(
                scroll_after(&[], &ids(&["a"]), at_end),
                Scroll::Card("a".into())
            );
        }
    }

    #[test]
    fn a_reader_away_from_the_end_is_not_moved_while_a_card_shows() {
        let one = ids(&["a"]);
        assert_eq!(scroll_after(&one, &one, false), Scroll::Stay);
        assert_eq!(scroll_after(&one, &ids(&["a", "b"]), false), Scroll::Stay);
        assert_eq!(scroll_after(&one, &one, true), Scroll::End);
    }

    #[test]
    fn a_later_card_shows_from_its_first_line() {
        let two = ids(&["a", "b"]);
        assert_eq!(
            scroll_after(&ids(&["a"]), &two, true),
            Scroll::Card("b".into())
        );
    }

    #[test]
    fn the_card_moving_into_a_gap_shows_its_first_line() {
        let two = ids(&["a", "b"]);
        for at_end in [true, false] {
            assert_eq!(
                scroll_after(&two, &ids(&["b"]), at_end),
                Scroll::Reveal("b".into())
            );
            assert_eq!(scroll_after(&two, &ids(&["a"]), at_end), Scroll::Stay);
            assert_eq!(scroll_after(&ids(&["a"]), &[], at_end), Scroll::Stay);
        }
        assert_eq!(
            scroll_after(&ids(&["a"]), &ids(&["b"]), false),
            Scroll::Reveal("b".into())
        );
        assert_eq!(
            scroll_after(&ids(&["a"]), &ids(&["b"]), true),
            Scroll::Card("b".into())
        );
    }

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
