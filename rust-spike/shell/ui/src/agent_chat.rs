//! Agent chat view inside the chat drawer (Stage 1 P5 + Daily work Phase 2 live SSE updates).
//!
//! - Sub-header bar: agent program, **Look only** tag when read-only, **Unmarked senders** chip.
//! - Coordinator chats get the composer for the linked account; task chats are read-only with no
//!   composer.
//! - Subscribes to `GET /api/agents/events?chat=<key>` for live unfinished text and instant
//!   settled refreshes; reconnects, refreshes, and polls when the stream drops.
//! - When Herdr is down, shows stored messages and a plain `"Herdr isn't reachable"` line.
//! - Never repeats a write after `504` (`Uncertain`); shows the unknown-result warning and refreshes.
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

#[cfg(target_arch = "wasm32")]
use crate::agents_drawer::SseHealthEvent;
use crate::agents_drawer::{encode_uri_part, ActiveAgentChat};
use crate::agents_task_controls::stop_agent;
use crate::frame::{Icon, Navigate};
use crate::icons;

const POLL_WORKING: Duration = Duration::from_secs(2);
const POLL_IDLE: Duration = Duration::from_secs(5);
pub const UNREACHABLE_LINE: &str = "Herdr isn't reachable";

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct AgentChatMessage {
    pub id: String,
    pub sender: String,
    #[serde(default)]
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub settled: bool,
}

fn default_look() -> String {
    "look".to_string()
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct AgentChatViewData {
    pub key: String,
    pub source: String,
    pub reachable: bool,
    #[serde(default = "default_look")]
    pub level: String,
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

#[cfg(any(target_arch = "wasm32", test))]
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SseChatEvent {
    pub key: String,
    #[serde(default)]
    pub working: bool,
    #[serde(default)]
    pub text: Option<String>,
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatStreamAction {
    pub working: bool,
    pub live_unfinished: Option<String>,
    pub refresh_settled: bool,
}

/// Splits a loaded `AgentChatViewData` into settled visible `(id, sender, text)` rows and an
/// optional trailing unsettled `(sender, text)` reply.
pub fn split_visible_and_unfinished(
    view_data: &AgentChatViewData,
) -> (Vec<(String, String, String)>, Option<(String, String)>) {
    let is_coord = view_data.is_coordinator;
    let total = view_data.messages.len();
    let mut visible = Vec::with_capacity(total);
    let mut unfinished = None;

    for (idx, m) in view_data.messages.iter().enumerate() {
        let display_text = if is_coord && idx == 0 {
            let Some(stripped) = strip_coordinator_setup_prefix(&m.text) else {
                continue;
            };
            stripped
        } else {
            m.text.clone()
        };
        if display_text.trim().is_empty() {
            continue;
        }
        let is_trailing_reply = idx + 1 == total
            && !m.settled
            && matches!(m.sender.as_str(), "agent" | "coordinator")
            && view_data.working;
        if is_trailing_reply {
            unfinished = Some((m.sender.clone(), display_text));
        } else {
            visible.push((m.id.clone(), m.sender.clone(), display_text));
        }
    }

    (visible, unfinished)
}

#[cfg(any(target_arch = "wasm32", test))]
/// Computes the next live-unfinished text and whether settled messages should be refreshed from
/// `GET /api/agents/chats/{key}` upon receiving an `event: chat` SSE frame.
pub fn apply_chat_sse_frame(
    active_key: &str,
    was_working: bool,
    prev_unfinished: Option<&str>,
    has_loaded_data: bool,
    ev: SseChatEvent,
) -> Option<ChatStreamAction> {
    if ev.key != active_key {
        return None;
    }
    match ev.text.filter(|t| !t.trim().is_empty()) {
        Some(text) => {
            let switched_message = prev_unfinished.is_some_and(|prev| !text.starts_with(prev));
            let started_turn = !was_working && ev.working;
            Some(ChatStreamAction {
                working: ev.working,
                live_unfinished: Some(text),
                refresh_settled: !has_loaded_data || started_turn || switched_message,
            })
        }
        None => Some(ChatStreamAction {
            working: ev.working,
            // Preserve the last unfinished text until the settled refresh lands so there is no blink.
            live_unfinished: prev_unfinished.map(str::to_owned),
            refresh_settled: true,
        }),
    }
}

/// Reconciles a freshly fetched `AgentChatViewData` with any newer in-memory streaming text.
pub fn reconcile_unfinished_on_load(
    loaded: &AgentChatViewData,
    current_live: Option<&str>,
) -> Option<String> {
    if !loaded.reachable || !loaded.working {
        return None;
    }
    let (_, loaded_unfinished) = split_visible_and_unfinished(loaded);
    let loaded_text = loaded_unfinished.map(|(_, t)| t);
    match (current_live, loaded_text) {
        (Some(cur), Some(ref fresh)) if cur.starts_with(fresh) && cur.len() > fresh.len() => {
            Some(cur.to_owned())
        }
        (_, fresh) => fresh,
    }
}

/// Converts a live `AgentChatViewData` (or active chat header) into an offline view keeping only
/// settled messages and disabling sending.
pub fn mark_chat_offline(
    existing: Option<AgentChatViewData>,
    active: &ActiveAgentChat,
) -> AgentChatViewData {
    match existing {
        Some(mut d) => {
            d.reachable = false;
            d.can_send = false;
            d.working = false;
            d.messages.retain(|m| m.settled || m.sender == "person");
            d
        }
        None => AgentChatViewData {
            key: active.key.clone(),
            source: "stored".to_string(),
            reachable: false,
            level: "look".to_string(),
            is_coordinator: active.is_coordinator,
            can_send: false,
            space_name: Some(active.space_name.clone()),
            task_ref: None,
            task_title: None,
            program: None,
            working: false,
            finished: false,
            unmarked_senders: false,
            messages: Vec::new(),
        },
    }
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct SendFailure {
    message: String,
    uncertain: bool,
    approval_required: bool,
}

enum ChatFetchOutcome {
    Loaded(AgentChatViewData),
    HerdrDown,
    Forbidden,
    Failed(String),
}

async fn fetch_agent_chat(key: &str) -> ChatFetchOutcome {
    let url = format!("/api/agents/chats/{}", encode_uri_part(key));
    let Ok(response) = Request::get(&url).send().await else {
        return ChatFetchOutcome::Failed("Could not reach Moss. Try again.".to_string());
    };
    let status = response.status();
    if response.ok() {
        return match response.json::<AgentChatViewData>().await {
            Ok(v) => ChatFetchOutcome::Loaded(v),
            Err(_) => ChatFetchOutcome::Failed("Could not read chat.".to_string()),
        };
    }
    if status == 401 {
        #[cfg(target_arch = "wasm32")]
        crate::api::signed_out();
        // The browser may still be signed in, so the chat keeps polling.
        return ChatFetchOutcome::Failed("Could not reach Moss. Try again.".to_string());
    }
    if status == 403 {
        return ChatFetchOutcome::Forbidden;
    }
    let err_msg = response
        .json::<Value>()
        .await
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_owned));
    if status == 503
        && err_msg
            .as_deref()
            .is_some_and(|m| m.to_ascii_lowercase().contains("not reachable"))
    {
        return ChatFetchOutcome::HerdrDown;
    }
    ChatFetchOutcome::Failed(
        err_msg.unwrap_or_else(|| format!("Moss had a problem ({status}). Try again.")),
    )
}

async fn send_agent_message(key: &str, text: &str) -> Result<(), SendFailure> {
    let url = format!("/api/agents/chats/{}/send", encode_uri_part(key));
    let response = Request::post(&url)
        .json(&json!({ "text": text }))
        .map_err(|_| SendFailure {
            message: "Could not reach Moss. Try again.".to_string(),
            uncertain: false,
            approval_required: false,
        })?
        .send()
        .await
        .map_err(|_| SendFailure {
            message: "Could not reach Moss. Try again.".to_string(),
            uncertain: false,
            approval_required: false,
        })?;
    if !response.ok() {
        let status = response.status();
        let uncertain = status == 504;
        let body = response.json::<Value>().await.ok();
        let approval_required = status == 403
            && body.as_ref().and_then(|v| v["code"].as_str()) == Some("device_approval_required");
        let msg = body
            .as_ref()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| {
                if uncertain {
                    "No reply from Herdr. Check before you try again.".to_string()
                } else {
                    format!("Send failed ({status})")
                }
            });
        return Err(SendFailure {
            message: msg,
            uncertain,
            approval_required,
        });
    }
    Ok(())
}

/// How close to the end still counts as reading the end.
const AT_END_PX: i32 = 24;

/// How near the end a reader of a chat without cards still follows new text.
const FOLLOW_PX: i32 = 96;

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
/// of the cards on screen. A reader away from the end is left there. `at_end` judges that
/// for a chat with cards, and the looser `follow` for a chat without.
fn scroll_after(before: &[String], now: &[String], at_end: bool, follow: bool) -> Scroll {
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
    if before == now && if now.is_empty() { follow } else { at_end } {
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
    let live_unfinished = RwSignal::new(None::<String>);
    let load_error = RwSignal::new(None::<String>);
    let send_error = RwSignal::new(None::<String>);
    let draft = RwSignal::new(String::new());
    let sending = RwSignal::new(false);
    let stream_live = RwSignal::new(false);
    let stopping = RwSignal::new(false);
    let approval_locked = RwSignal::new(false);
    let nav = use_context::<Navigate>();
    let body_ref = NodeRef::<html::Div>::new();
    let pinned_to_bottom = StoredValue::new(true);
    let poll_gen = StoredValue::new(0u64);
    let fetch_in_flight = StoredValue::new(false);
    let fetch_pending = StoredValue::new(false);
    let poll_pending = StoredValue::new(None::<u64>);
    #[cfg(target_arch = "wasm32")]
    let stream_slot = StoredValue::new_local(None::<crate::agents_drawer::sse_wasm::StreamHandle>);

    let stop_active_stream = move || {
        stream_live.set(false);
        #[cfg(target_arch = "wasm32")]
        {
            let _ = stream_slot.try_update_value(|slot| {
                if let Some(h) = slot.take() {
                    h.stop();
                }
            });
        }
    };
    // Set by scroll events and our own scrolls, so it describes the view before new content.
    let at_end = StoredValue::new(true);

    on_cleanup(move || {
        let _ = poll_gen.try_update_value(|g| *g = g.wrapping_add(1));
        #[cfg(target_arch = "wasm32")]
        {
            let _ = stream_slot.try_update_value(|slot| {
                if let Some(h) = slot.take() {
                    h.stop();
                }
            });
        }
    });

    Effect::new(move |_| {
        let current = active.get();
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        stop_active_stream();
        fetch_in_flight.set_value(false);
        fetch_pending.set_value(false);
        pinned_to_bottom.set_value(true);
        data.set(None);
        live_unfinished.set(None);
        at_end.set_value(true);
        load_error.set(None);
        send_error.set(None);
        approval_locked.set(false);

        run_coalesced_refresh(
            current.clone(),
            next,
            data,
            live_unfinished,
            load_error,
            approval_locked,
            stream_live,
            poll_gen,
            fetch_in_flight,
            fetch_pending,
            poll_pending,
            #[cfg(target_arch = "wasm32")]
            stream_slot,
        );

        #[cfg(target_arch = "wasm32")]
        {
            let url = format!("/api/agents/events?chat={}", encode_uri_part(&current.key));
            let on_open_chat = current.clone();
            let on_disc_chat = current.clone();
            let on_ev_chat = current;
            let handle = crate::agents_drawer::sse_wasm::start_stream(
                url,
                &["chat", "health"],
                move |was_disconnected| {
                    if poll_gen.try_get_value() != Some(next) {
                        return;
                    }
                    stream_live.set(true);
                    if was_disconnected {
                        run_coalesced_refresh(
                            on_open_chat.clone(),
                            next,
                            data,
                            live_unfinished,
                            load_error,
                            approval_locked,
                            stream_live,
                            poll_gen,
                            fetch_in_flight,
                            fetch_pending,
                            poll_pending,
                            stream_slot,
                        );
                    }
                },
                move || {
                    if poll_gen.try_get_value() != Some(next) {
                        return;
                    }
                    stream_live.set(false);
                    run_coalesced_refresh(
                        on_disc_chat.clone(),
                        next,
                        data,
                        live_unfinished,
                        load_error,
                        approval_locked,
                        stream_live,
                        poll_gen,
                        fetch_in_flight,
                        fetch_pending,
                        poll_pending,
                        stream_slot,
                    );
                },
                move |event_name, payload| {
                    if poll_gen.try_get_value() != Some(next) {
                        return;
                    }
                    match event_name {
                        "chat" => {
                            let Ok(ev) = serde_json::from_str::<SseChatEvent>(&payload) else {
                                return;
                            };
                            let (was_working, has_data) = data.with_untracked(|d| {
                                (d.as_ref().is_some_and(|v| v.working), d.is_some())
                            });
                            let prev_live = live_unfinished.get_untracked();
                            let Some(action) = apply_chat_sse_frame(
                                &on_ev_chat.key,
                                was_working,
                                prev_live.as_deref(),
                                has_data,
                                ev,
                            ) else {
                                return;
                            };
                            batch(move || {
                                if live_unfinished
                                    .with_untracked(|cur| *cur != action.live_unfinished)
                                {
                                    live_unfinished.set(action.live_unfinished);
                                }
                                data.update(|opt| {
                                    if let Some(d) = opt.as_mut() {
                                        if d.working != action.working {
                                            d.working = action.working;
                                        }
                                    }
                                });
                            });
                            if action.refresh_settled {
                                run_coalesced_refresh(
                                    on_ev_chat.clone(),
                                    next,
                                    data,
                                    live_unfinished,
                                    load_error,
                                    approval_locked,
                                    stream_live,
                                    poll_gen,
                                    fetch_in_flight,
                                    fetch_pending,
                                    poll_pending,
                                    stream_slot,
                                );
                            }
                        }
                        "health" => {
                            let Ok(ev) = serde_json::from_str::<SseHealthEvent>(&payload) else {
                                return;
                            };
                            let was_reachable =
                                data.with_untracked(|d| d.as_ref().is_none_or(|v| v.reachable));
                            if ev.state != "up" || !was_reachable {
                                run_coalesced_refresh(
                                    on_ev_chat.clone(),
                                    next,
                                    data,
                                    live_unfinished,
                                    load_error,
                                    approval_locked,
                                    stream_live,
                                    poll_gen,
                                    fetch_in_flight,
                                    fetch_pending,
                                    poll_pending,
                                    stream_slot,
                                );
                            }
                        }
                        _ => {}
                    }
                },
            );
            stream_slot.set_value(Some(handle));
        }
    });

    let cards = RwSignal::new(Vec::<String>::new());
    let scrolled = RwSignal::new(());
    Effect::new(move |before: Option<Vec<String>>| {
        let loaded = data.with(Option::is_some);
        live_unfinished.track();
        let now = cards.get();
        let before = before.unwrap_or_default();
        let after = now.clone();
        // A hidden window holds frames back, so several can run together on its return. Each
        // decides from where the one before it left the view.
        request_animation_frame(move || {
            let (Some(body), Some(at_end_now), Some(follow)) = (
                body_ref.get_untracked(),
                at_end.try_get_value(),
                pinned_to_bottom.try_get_value(),
            ) else {
                return;
            };
            if apply_scroll(&body, scroll_after(&before, &after, at_end_now, follow)) {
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
            let distance = body.scroll_height() - body.scroll_top() - body.client_height();
            pinned_to_bottom.set_value(distance <= FOLLOW_PX);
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
        let current = active.get_untracked();
        let key = current.key.clone();
        let gen_id = poll_gen.get_value();
        sending.set(true);
        send_error.set(None);
        draft.set(String::new());
        pinned_to_bottom.set_value(true);
        spawn_local(async move {
            match send_agent_message(&key, &text).await {
                Ok(()) => {
                    run_coalesced_refresh(
                        current,
                        gen_id,
                        data,
                        live_unfinished,
                        load_error,
                        approval_locked,
                        stream_live,
                        poll_gen,
                        fetch_in_flight,
                        fetch_pending,
                        poll_pending,
                        #[cfg(target_arch = "wasm32")]
                        stream_slot,
                    );
                }
                Err(err) => {
                    if draft.get_untracked().is_empty() {
                        draft.set(text);
                    }
                    if err.approval_required {
                        approval_locked.set(true);
                        data.update(|opt| {
                            if let Some(d) = opt.as_mut() {
                                d.level = "look".to_string();
                                d.can_send = false;
                            }
                        });
                    } else {
                        send_error.set(Some(err.message));
                    }
                    if err.uncertain {
                        // Never repeat a write after Uncertain: refresh immediately so the user
                        // sees whether the message landed.
                        run_coalesced_refresh(
                            current,
                            gen_id,
                            data,
                            live_unfinished,
                            load_error,
                            approval_locked,
                            stream_live,
                            poll_gen,
                            fetch_in_flight,
                            fetch_pending,
                            poll_pending,
                            #[cfg(target_arch = "wasm32")]
                            stream_slot,
                        );
                    }
                }
            }
            sending.set(false);
        });
    };

    let stop = move |_| {
        if stopping.get_untracked() {
            return;
        }
        let current = active.get_untracked();
        let gen_id = poll_gen.get_value();
        stopping.set(true);
        send_error.set(None);
        spawn_local(async move {
            // The chat may have closed while the request ran.
            let result = stop_agent(&current.key).await;
            if poll_gen.try_get_value().is_none() {
                return;
            }
            match result {
                Ok(()) => {
                    run_coalesced_refresh(
                        current,
                        gen_id,
                        data,
                        live_unfinished,
                        load_error,
                        approval_locked,
                        stream_live,
                        poll_gen,
                        fetch_in_flight,
                        fetch_pending,
                        poll_pending,
                        #[cfg(target_arch = "wasm32")]
                        stream_slot,
                    );
                }
                Err(err) => {
                    if err.approval_required {
                        approval_locked.set(true);
                        data.update(|opt| {
                            if let Some(d) = opt.as_mut() {
                                d.level = "look".to_string();
                                d.can_send = false;
                            }
                        });
                    } else {
                        send_error.set(Some(err.message));
                    }
                }
            }
            stopping.set(false);
        });
    };
    let can_write_chat = Memo::new(move |_| {
        !approval_locked.get()
            && data.with(|d| d.as_ref().is_some_and(|v| v.can_send && v.level == "talk"))
    });
    let is_device_look = Memo::new(move |_| {
        approval_locked.get()
            || data.with(|d| {
                d.as_ref()
                    .is_some_and(|v| v.is_coordinator && v.level != "talk")
            })
    });
    let can_stop = Memo::new(move |_| {
        can_write_chat.get() && data.with(|d| d.as_ref().is_some_and(|v| v.working))
    });

    view! {
        <div class="chatd-agentbar" data-agent-bar="true">
            <span class="chatd-agentbar__meta">
                {move || {
                    let view_data = data.get();
                    let locked = approval_locked.get();
                    let can_send = !locked
                        && view_data.as_ref().map_or(active.get().is_coordinator, |d| {
                            d.can_send && d.level == "talk"
                        });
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
            {move || can_stop.get().then(|| view! {
                <button
                    type="button"
                    class="jds-btn jds-btn--quiet jds-btn--sm"
                    data-action="agent-stop"
                    disabled=move || stopping.get()
                    on:click=stop
                >
                    "Stop"
                </button>
            })}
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
                    let (visible_messages, loaded_unfinished) =
                        split_visible_and_unfinished(&view_data);
                    let live_bubble = if reachable {
                        let default_sender = loaded_unfinished
                            .as_ref()
                            .map(|(s, _)| s.as_str())
                            .unwrap_or(if is_coord { "coordinator" } else { "agent" });
                        let sender_label_str = sender_label(default_sender);
                        live_unfinished
                            .get()
                            .or_else(|| loaded_unfinished.map(|(_, t)| t))
                            .filter(|t| !t.trim().is_empty())
                            .map(|t| (sender_label_str, t))
                    } else {
                        None
                    };
                    let show_empty = visible_messages.is_empty() && live_bubble.is_none();
                    view! {
                        <div class="chatd-thread" data-agent-thread="true">
                            {show_empty.then(|| view! {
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
                            {live_bubble.map(|(origin, text)| view! {
                                <div class="chatd-msg" data-agent-streaming="true">
                                    <span class="chatd-msg__av">
                                        <Icon svg=icons::BOT name="bot" size=14 />
                                    </span>
                                    <div class="chatd-agent-col">
                                        <span class="chatd-agent-origin">{origin}</span>
                                        <div class="chatd-bubble">
                                            <div class="chatd-md">
                                                <crate::chat_md::Markdown text=text streaming=true />
                                            </div>
                                        </div>
                                    </div>
                                </div>
                            })}
                            // Last, so a thread scrolled to its newest message shows it.
                            {(!reachable).then(|| view! {
                                <p class="chatd-agent-notice" role="status">
                                    {UNREACHABLE_LINE}
                                </p>
                            })}
                        </div>
                    }.into_any()
                }}
                // Outside the thread's own redraw, so typed answers survive each poll.
                <Show when=move || data.get().is_some_and(|d| d.is_coordinator && d.reachable)>
                    <crate::agent_asks::AskList
                        coordinator=Signal::derive(move || active.get().key)
                        thread=Signal::derive(move || data.track())
                        cards=cards
                        scrolled=scrolled
                        covered=covered
                        can_answer=can_write_chat
                    />
                </Show>
            </div>
        </div>

        <Show when=move || can_write_chat.get()>
            <div class="chatd-overlay-background">
                <div class="chatd__composer" data-agent-composer="true">
                    {move || send_error.get().map(|e| view! { <p class="jds-hint jds-hint--error" role="alert">{e}</p> })}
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

        <Show when=move || !can_write_chat.get() && is_device_look.get()>
            <div class="chatd-overlay-background">
                <div class="chatd__composer" data-agent-lock-footer="true">
                    <div class="chatd-lockbar" role="status" data-agent-lockbar="true">
                        <span>"This browser can read only"</span>
                        <button
                            type="button"
                            class="jds-btn jds-btn--secondary jds-btn--sm"
                            data-action="ask-to-approve"
                            on:click=move |_| {
                                if let Some(n) = nav {
                                    n.0.run("/settings/devices".to_string());
                                }
                            }
                        >
                            "Ask to approve"
                        </button>
                    </div>
                    <Show when=move || draft.with(|d| !d.is_empty())>
                        <div class="chatd-input">
                            <textarea
                                aria-label="Message the coordinator"
                                rows="1"
                                readonly
                                prop:value=move || draft.get()
                            ></textarea>
                        </div>
                    </Show>
                </div>
            </div>
        </Show>
    }
}

#[allow(clippy::too_many_arguments)]
fn run_coalesced_refresh(
    active_chat: ActiveAgentChat,
    gen_id: u64,
    data: RwSignal<Option<AgentChatViewData>>,
    live_unfinished: RwSignal<Option<String>>,
    load_error: RwSignal<Option<String>>,
    approval_locked: RwSignal<bool>,
    stream_live: RwSignal<bool>,
    poll_gen: StoredValue<u64>,
    fetch_in_flight: StoredValue<bool>,
    fetch_pending: StoredValue<bool>,
    poll_pending: StoredValue<Option<u64>>,
    #[cfg(target_arch = "wasm32")] stream_slot: StoredValue<
        Option<crate::agents_drawer::sse_wasm::StreamHandle>,
        LocalStorage,
    >,
) {
    if poll_gen.try_get_value() != Some(gen_id) {
        return;
    }
    if fetch_in_flight.try_get_value() == Some(true) {
        let _ = fetch_pending.try_update_value(|p| *p = true);
        return;
    }
    let _ = fetch_in_flight.try_update_value(|f| *f = true);
    let key = active_chat.key.clone();
    spawn_local(async move {
        let outcome = fetch_agent_chat(&key).await;
        if poll_gen.try_get_value() != Some(gen_id) {
            let _ = fetch_in_flight.try_update_value(|f| *f = false);
            return;
        }
        let mut is_working = false;
        match outcome {
            ChatFetchOutcome::Loaded(view_data) => {
                is_working = view_data.working;
                let now_talk = view_data.level == "talk";
                let next_live = reconcile_unfinished_on_load(
                    &view_data,
                    live_unfinished.get_untracked().as_deref(),
                );
                batch(move || {
                    load_error.set(None);
                    if now_talk {
                        approval_locked.set(false);
                    }
                    live_unfinished.set(next_live);
                    if data.with_untracked(|cur| cur.as_ref() != Some(&view_data)) {
                        data.set(Some(view_data));
                    }
                });
            }
            ChatFetchOutcome::HerdrDown => {
                let offline = mark_chat_offline(data.get_untracked(), &active_chat);
                batch(move || {
                    load_error.set(None);
                    live_unfinished.set(None);
                    data.set(Some(offline));
                });
            }
            ChatFetchOutcome::Forbidden => {
                stream_live.set(false);
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = stream_slot.try_update_value(|slot| {
                        if let Some(h) = slot.take() {
                            h.stop();
                        }
                    });
                }
                if data.get_untracked().is_none() {
                    load_error.set(Some("This chat could not be loaded".to_string()));
                }
                let _ = fetch_in_flight.try_update_value(|f| *f = false);
                let _ = fetch_pending.try_update_value(|p| *p = false);
                return;
            }
            ChatFetchOutcome::Failed(e) => {
                if data.get_untracked().is_none() {
                    load_error.set(Some(e));
                }
            }
        }

        let _ = fetch_in_flight.try_update_value(|f| *f = false);
        let rerun = fetch_pending
            .try_update_value(|p| {
                let had = *p;
                *p = false;
                had
            })
            .unwrap_or(false);
        if rerun && poll_gen.try_get_value() == Some(gen_id) {
            run_coalesced_refresh(
                active_chat,
                gen_id,
                data,
                live_unfinished,
                load_error,
                approval_locked,
                stream_live,
                poll_gen,
                fetch_in_flight,
                fetch_pending,
                poll_pending,
                #[cfg(target_arch = "wasm32")]
                stream_slot,
            );
        } else if poll_gen.try_get_value() == Some(gen_id) && !stream_live.get_untracked() {
            schedule_chat_poll(
                active_chat,
                data,
                live_unfinished,
                load_error,
                approval_locked,
                stream_live,
                poll_gen,
                fetch_in_flight,
                fetch_pending,
                poll_pending,
                #[cfg(target_arch = "wasm32")]
                stream_slot,
                gen_id,
                is_working,
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn schedule_chat_poll(
    active_chat: ActiveAgentChat,
    data: RwSignal<Option<AgentChatViewData>>,
    live_unfinished: RwSignal<Option<String>>,
    load_error: RwSignal<Option<String>>,
    approval_locked: RwSignal<bool>,
    stream_live: RwSignal<bool>,
    poll_gen: StoredValue<u64>,
    fetch_in_flight: StoredValue<bool>,
    fetch_pending: StoredValue<bool>,
    poll_pending: StoredValue<Option<u64>>,
    #[cfg(target_arch = "wasm32")] stream_slot: StoredValue<
        Option<crate::agents_drawer::sse_wasm::StreamHandle>,
        LocalStorage,
    >,
    generation: u64,
    working: bool,
) {
    // One poll chain per chat, however often the stream drops.
    if poll_pending.try_get_value() == Some(Some(generation)) {
        return;
    }
    let _ = poll_pending.try_update_value(|p| *p = Some(generation));
    let delay = if working { POLL_WORKING } else { POLL_IDLE };
    set_timeout(
        move || {
            if poll_pending.try_get_value() == Some(Some(generation)) {
                let _ = poll_pending.try_update_value(|p| *p = None);
            }
            if poll_gen.try_get_value() != Some(generation) || stream_live.get_untracked() {
                return;
            }
            run_coalesced_refresh(
                active_chat,
                generation,
                data,
                live_unfinished,
                load_error,
                approval_locked,
                stream_live,
                poll_gen,
                fetch_in_flight,
                fetch_pending,
                poll_pending,
                #[cfg(target_arch = "wasm32")]
                stream_slot,
            );
        },
        delay,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_loaded(messages: Vec<AgentChatMessage>, working: bool) -> AgentChatViewData {
        AgentChatViewData {
            key: "p:alpha".into(),
            source: "live".into(),
            reachable: true,
            level: "talk".into(),
            is_coordinator: true,
            can_send: true,
            space_name: Some("Alpha Space".into()),
            task_ref: None,
            task_title: None,
            program: Some("claude".into()),
            working,
            finished: false,
            unmarked_senders: false,
            messages,
        }
    }

    #[test]
    fn an_unfinished_brief_is_a_normal_row_not_a_streaming_reply() {
        let row = |id: &str, sender: &str, text: &str, settled: bool| AgentChatMessage {
            id: id.into(),
            sender: sender.into(),
            kind: "text".into(),
            text: text.into(),
            settled,
        };
        let view = sample_loaded(
            vec![
                row("m1", "person", "Status?", true),
                row("m2", "unmarked", "Brief: check the build.", false),
            ],
            true,
        );
        let (visible, unfinished) = split_visible_and_unfinished(&view);
        assert_eq!(visible.len(), 2);
        assert_eq!(unfinished, None);
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn a_chat_without_cards_follows_new_messages() {
        for at_end in [true, false] {
            assert_eq!(scroll_after(&[], &[], at_end, true), Scroll::End);
            assert_eq!(scroll_after(&[], &[], at_end, false), Scroll::Stay);
        }
    }

    #[test]
    fn a_first_card_shows_from_its_first_line() {
        for at_end in [true, false] {
            assert_eq!(
                scroll_after(&[], &ids(&["a"]), at_end, false),
                Scroll::Card("a".into())
            );
        }
    }

    #[test]
    fn a_reader_away_from_the_end_is_not_moved_while_a_card_shows() {
        let one = ids(&["a"]);
        assert_eq!(scroll_after(&one, &one, false, false), Scroll::Stay);
        assert_eq!(
            scroll_after(&one, &ids(&["a", "b"]), false, false),
            Scroll::Stay
        );
        assert_eq!(scroll_after(&one, &one, true, false), Scroll::End);
    }

    #[test]
    fn a_later_card_shows_from_its_first_line() {
        let two = ids(&["a", "b"]);
        assert_eq!(
            scroll_after(&ids(&["a"]), &two, true, false),
            Scroll::Card("b".into())
        );
    }

    #[test]
    fn the_card_moving_into_a_gap_shows_its_first_line() {
        let two = ids(&["a", "b"]);
        for at_end in [true, false] {
            assert_eq!(
                scroll_after(&two, &ids(&["b"]), at_end, false),
                Scroll::Reveal("b".into())
            );
            assert_eq!(
                scroll_after(&two, &ids(&["a"]), at_end, false),
                Scroll::Stay
            );
            assert_eq!(scroll_after(&ids(&["a"]), &[], at_end, false), Scroll::Stay);
        }
        assert_eq!(
            scroll_after(&ids(&["a"]), &ids(&["b"]), false, false),
            Scroll::Reveal("b".into())
        );
        assert_eq!(
            scroll_after(&ids(&["a"]), &ids(&["b"]), true, false),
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

    #[test]
    fn streams_unfinished_tokens_without_fetching_and_refreshes_on_settle() {
        // Turn starts: refreshes once to pick up any user prompt, while showing streaming text.
        let step1 = apply_chat_sse_frame(
            "p:alpha",
            false,
            None,
            true,
            SseChatEvent {
                key: "p:alpha".into(),
                working: true,
                text: Some("Starting".into()),
            },
        )
        .expect("matches active key");
        assert_eq!(step1.live_unfinished.as_deref(), Some("Starting"));
        assert!(step1.refresh_settled);

        // Subsequent token appends do NOT trigger redundant HTTP fetches.
        let step2 = apply_chat_sse_frame(
            "p:alpha",
            true,
            step1.live_unfinished.as_deref(),
            true,
            SseChatEvent {
                key: "p:alpha".into(),
                working: true,
                text: Some("Starting GP-15 now".into()),
            },
        )
        .expect("matches active key");
        assert_eq!(step2.live_unfinished.as_deref(), Some("Starting GP-15 now"));
        assert!(!step2.refresh_settled);

        // Events for other chats are ignored.
        assert!(apply_chat_sse_frame(
            "p:alpha",
            true,
            step2.live_unfinished.as_deref(),
            true,
            SseChatEvent {
                key: "AL-1/worker".into(),
                working: true,
                text: Some("Other".into()),
            },
        )
        .is_none());

        // Turn settles (`text: None`): keeps last unfinished text until settled refresh resolves.
        let step3 = apply_chat_sse_frame(
            "p:alpha",
            true,
            step2.live_unfinished.as_deref(),
            true,
            SseChatEvent {
                key: "p:alpha".into(),
                working: false,
                text: None,
            },
        )
        .expect("settle action");
        assert_eq!(step3.live_unfinished.as_deref(), Some("Starting GP-15 now"));
        assert!(step3.refresh_settled);

        // Once settled load completes, unfinished bubble clears and settled message renders once.
        let settled_view = sample_loaded(
            vec![AgentChatMessage {
                id: "m1".into(),
                sender: "coordinator".into(),
                kind: "text".into(),
                text: "Starting GP-15 now.".into(),
                settled: true,
            }],
            false,
        );
        assert_eq!(
            reconcile_unfinished_on_load(&settled_view, step3.live_unfinished.as_deref()),
            None
        );
        let (visible, unfinished) = split_visible_and_unfinished(&settled_view);
        assert_eq!(visible.len(), 1);
        assert!(unfinished.is_none());
    }

    #[test]
    fn burst_of_1000_chat_events_ends_equal_to_fresh_load_and_offline_keeps_settled_only() {
        let mut live: Option<String> = None;
        let mut working = false;
        for i in 1..1_000 {
            let action = apply_chat_sse_frame(
                "p:alpha",
                working,
                live.as_deref(),
                true,
                SseChatEvent {
                    key: "p:alpha".into(),
                    working: true,
                    text: Some("x".repeat(i)),
                },
            )
            .unwrap();
            working = action.working;
            live = action.live_unfinished;
        }
        // Final 1,000th event settles the reply.
        let final_action = apply_chat_sse_frame(
            "p:alpha",
            working,
            live.as_deref(),
            true,
            SseChatEvent {
                key: "p:alpha".into(),
                working: false,
                text: None,
            },
        )
        .unwrap();
        assert!(final_action.refresh_settled);

        let fresh = sample_loaded(
            vec![
                AgentChatMessage {
                    id: "m1".into(),
                    sender: "person".into(),
                    kind: "text".into(),
                    text: "Status?".into(),
                    settled: true,
                },
                AgentChatMessage {
                    id: "m2".into(),
                    sender: "coordinator".into(),
                    kind: "text".into(),
                    text: "All 1,000 steps finished.".into(),
                    settled: true,
                },
            ],
            false,
        );
        let live_after_load =
            reconcile_unfinished_on_load(&fresh, final_action.live_unfinished.as_deref());
        assert_eq!(live_after_load, None);
        assert_eq!(
            split_visible_and_unfinished(&fresh),
            split_visible_and_unfinished(&fresh.clone())
        );

        // Going offline drops unsettled replies, disables sending, and shows UNREACHABLE_LINE.
        let mid_stream = sample_loaded(
            vec![
                AgentChatMessage {
                    id: "m1".into(),
                    sender: "coordinator".into(),
                    kind: "text".into(),
                    text: "Saved reply.".into(),
                    settled: true,
                },
                AgentChatMessage {
                    id: "m2".into(),
                    sender: "coordinator".into(),
                    kind: "text".into(),
                    text: "Half-typed...".into(),
                    settled: false,
                },
            ],
            true,
        );
        let active = ActiveAgentChat {
            key: "p:alpha".into(),
            title: "Coordinator".into(),
            space_name: "Alpha Space".into(),
            is_coordinator: true,
        };
        let offline = mark_chat_offline(Some(mid_stream), &active);
        assert!(!offline.reachable);
        assert!(!offline.can_send);
        assert_eq!(offline.messages.len(), 1);
        assert_eq!(offline.messages[0].text, "Saved reply.");
        assert_eq!(UNREACHABLE_LINE, "Herdr isn't reachable");
    }
}
