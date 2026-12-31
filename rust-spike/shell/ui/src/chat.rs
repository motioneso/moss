//! Chat drawer: header, thread, waiting indicator and composer.
//! Markup and class names follow `apps/web/src/chat/chat-drawer.tsx`, `message-row.tsx`,
//! `chat-waiting-indicator.tsx` and `composer.tsx`.

use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_shell_contract::{
    ApprovalState, ChatJob, ChatMessage, ChatRole, ChatStep, ChatThread, JobState, QueuedMessage,
    StepStatus,
};

use crate::frame::{BrandMark, Icon};
use crate::{api, chat_attachments as files, icons};

#[component]
pub fn ChatDrawer(
    assistant_name: String,
    #[prop(into)] owner_id: String,
    open: RwSignal<bool>,
    active_agent: RwSignal<Option<crate::agents_drawer::ActiveAgentChat>>,
    #[prop(into)] docked: Signal<bool>,
    #[prop(into)] expanded: Signal<bool>,
    #[prop(into)] phone: Signal<bool>,
    on_toggle_expanded: Callback<()>,
    on_close: Callback<()>,
) -> impl IntoView {
    let thread = RwSignal::new(None::<ChatThread>);
    let messages = RwSignal::new(Vec::<ChatMessage>::new());
    let load_error = RwSignal::new(false);
    let send_error = RwSignal::new(None::<String>);
    let waiting = RwSignal::new(false);
    let stopping = RwSignal::new(false);
    let busy_prompt = RwSignal::new(None::<String>);
    let busy_acting = RwSignal::new(false);
    let connected = RwSignal::new(true);
    let draft = RwSignal::new(drafts::load(&owner_id));
    let owner = StoredValue::new(owner_id);
    let pending = RwSignal::new(Vec::<files::Pending>::new());
    let attach_error = RwSignal::new(None::<String>);
    let file_input = NodeRef::<html::Input>::new();
    let input_ref = NodeRef::<html::Textarea>::new();
    let body_ref = NodeRef::<html::Div>::new();
    let last_pending_approval = StoredValue::new(None::<String>);
    let last_scroll_sig = StoredValue::new((0usize, 0usize, 0usize, false));
    let pinned_to_bottom = StoredValue::new(true);
    let poll_gen = StoredValue::new(0u64);
    let unticked_approvals = RwSignal::new(std::collections::HashSet::<String>::new());

    on_cleanup(move || {
        let _ = poll_gen.try_update_value(|g| *g = g.wrapping_add(1));
    });

    let live_steps = Memo::new(move |_| {
        if !waiting.get() {
            return Vec::new();
        }
        thread.with(|t| {
            t.as_ref()
                .and_then(|t| t.live.as_ref())
                .map(|l| l.steps.clone())
                .unwrap_or_default()
        })
    });
    let live_text = Memo::new(move |_| {
        if !waiting.get() {
            return String::new();
        }
        let text = thread.with(|t| {
            t.as_ref()
                .and_then(|t| t.live.as_ref())
                .map(|l| l.text.clone())
                .unwrap_or_default()
        });
        if text.trim().is_empty() {
            String::new()
        } else {
            text
        }
    });
    let active_job = Memo::new(move |_| {
        if !waiting.get() {
            return None;
        }
        thread.with(|t| t.as_ref().and_then(|t| t.active_job.clone()))
    });
    let queued_messages = Memo::new(move |_| {
        thread.with(|t| t.as_ref().map(|t| t.queued.clone()).unwrap_or_default())
    });
    let has_active_job = Memo::new(move |_| active_job.with(Option::is_some));
    let has_live_steps = Memo::new(move |_| !live_steps.with(Vec::is_empty));
    let has_live_text = Memo::new(move |_| !live_text.with(String::is_empty));
    let show_loading = Memo::new(move |_| {
        waiting.get() && !has_active_job.get() && !has_live_steps.get() && !has_live_text.get()
    });

    let start_poll = move || {
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        poll_soon(thread, messages, waiting, poll_gen, next);
    };

    let reload = move || {
        spawn_local(async move {
            match api::chat_thread().await {
                Ok(t) => {
                    load_error.set(false);
                    messages.set(t.messages.clone());
                    waiting.set(t.running);
                    let keep_polling = t.running || !t.queued.is_empty();
                    thread.set(Some(t));
                    if keep_polling {
                        start_poll();
                    }
                }
                Err(_) => {
                    if thread.get_untracked().is_none() {
                        load_error.set(true);
                    }
                }
            }
        });
    };

    let blank = Memo::new(move |_| {
        messages.with(Vec::is_empty)
            && !load_error.get()
            && !waiting.get()
            && (!connected.get()
                || thread.with(|t| {
                    t.as_ref()
                        .is_some_and(|t| t.approvals.is_empty() && t.completed.is_empty())
                }))
    });

    // Refresh the thread every time the drawer opens so background jobs that kept running while
    // closed immediately show their current progress or settled result.
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        spawn_local(async move {
            if let Ok(value) = api::get_json::<serde_json::Value>("/api/ai/providers").await {
                connected.set(value["chatReady"].as_bool().unwrap_or(false));
            }
        });
        reload();
        request_animation_frame(move || {
            if let Some(input) = input_ref.get_untracked() {
                let _ = input.focus();
            }
        });
    });

    // Show a new request once; polling the same request must not interrupt its review or hijack
    // manual scroll-up while reading earlier turns.
    Effect::new(move |_| {
        let msg_len = messages.with(Vec::len);
        let step_len = live_steps.with(Vec::len);
        let text_len = live_text.with(String::len);
        let is_waiting = waiting.get();
        let pending = thread.with(|t| {
            t.as_ref().and_then(|t| {
                t.approvals
                    .iter()
                    .find(|a| a.state == ApprovalState::Pending)
                    .map(|a| a.id.clone())
            })
        });
        let reviewing = pending.is_some() && pending == last_pending_approval.get_value();
        let new_approval = pending.is_some() && !reviewing;
        last_pending_approval.set_value(pending);
        let prev = last_scroll_sig.get_value();
        let sig = (msg_len, step_len, text_len, is_waiting);
        last_scroll_sig.set_value(sig);
        if reviewing || (sig == prev && !new_approval) {
            return;
        }
        let force = msg_len != prev.0 || (is_waiting && !prev.3) || new_approval;
        if force {
            pinned_to_bottom.set_value(true);
        }
        let follow = force || pinned_to_bottom.get_value();
        if !follow {
            return;
        }
        request_animation_frame(move || {
            if let Some(body) = body_ref.get_untracked() {
                body.set_scroll_top(body.scroll_height());
            }
        });
    });

    let aside_ref = NodeRef::<html::Aside>::new();

    // Keys handled on the drawer itself, so Escape closes only the layer that has focus.
    let on_keydown = move |event: ev::KeyboardEvent| match event.key().as_str() {
        "Escape" if !event.default_prevented() && !docked.get_untracked() => {
            event.prevent_default();
            event.stop_propagation();
            on_close.run(());
        }
        "Tab" if phone.get_untracked() => {
            if let Some(aside) = aside_ref.get_untracked() {
                crate::focus::trap_tab(&event, &aside);
            }
        }
        _ => {}
    };

    let conv_open = RwSignal::new(false);
    let conv_error = RwSignal::new(false);
    let conversations = RwSignal::new(Vec::<moss_shell_contract::ChatThreadSummary>::new());
    let active_agent_key = Signal::derive(move || active_agent.get().map(|a| a.key));
    let load_conversations = move || {
        spawn_local(async move {
            match api::chat_threads().await {
                Ok(list) => {
                    conv_error.set(false);
                    conversations.set(list);
                }
                Err(_) => conv_error.set(true),
            }
        });
    };
    let toggle_conversations = move || {
        let next = !conv_open.get_untracked();
        conv_open.set(next);
        if next {
            load_conversations();
        }
    };
    // Shows the conversation the server returned and closes the list.
    let show = move |t: ChatThread| {
        active_agent.set(None);
        send_error.set(None);
        messages.set(t.messages.clone());
        let running = t.running;
        let keep_polling = running || !t.queued.is_empty();
        waiting.set(running);
        thread.set(Some(t));
        conv_open.set(false);
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        if keep_polling {
            poll_soon(thread, messages, waiting, poll_gen, next);
        }
    };
    let choose = move |id: String| {
        spawn_local(async move {
            match api::select_thread(&id).await {
                Ok(t) => show(t),
                Err(e) => send_error.set(Some(if e == "busy" {
                    "Wait for the reply before switching conversations.".into()
                } else {
                    "Could not open that conversation. Try again.".into()
                })),
            }
        });
    };
    let new_side = move || {
        spawn_local(async move {
            match api::new_side_chat().await {
                Ok(t) => show(t),
                Err(e) => send_error.set(Some(if e == "busy" {
                    "Wait for the reply before starting a side chat.".into()
                } else {
                    "Could not start a side chat. Try again.".into()
                })),
            }
        });
    };

    let send = move || {
        let text = draft.get_untracked().trim().to_string();
        if waiting.get_untracked() {
            if !text.is_empty() {
                send_error.set(None);
                busy_prompt.set(Some(text));
            }
            return;
        }
        if !files::can_send(&text, false, &pending.get_untracked()) {
            return;
        }
        busy_prompt.set(None);
        let attachments = files::ready(&pending.get_untracked());
        let attachment_ids = attachments.iter().map(|a| a.id.clone()).collect();
        draft.set(String::new());
        drafts::save(&owner.get_value(), "");
        send_error.set(None);
        waiting.set(true);
        let local_id = format!("local-{}", messages.with_untracked(|m| m.len()));
        messages.update(|m| {
            m.push(ChatMessage {
                id: local_id.clone(),
                role: ChatRole::User,
                attachments: attachments.clone(),
                text: text.clone(),
                failed: false,
                mute: None,
                steps: Vec::new(),
                job: None,
            })
        });
        spawn_local(async move {
            match api::send_message(text.clone(), attachment_ids).await {
                Ok(t) => {
                    pending.update(|list| {
                        list.retain(|p| {
                            !attachments
                                .iter()
                                .any(|a| p.attachment.as_ref().is_some_and(|v| v.id == a.id))
                        })
                    });
                    messages.set(t.messages.clone());
                    waiting.set(t.running);
                    let keep_polling = t.running || !t.queued.is_empty();
                    thread.set(Some(t));
                    if keep_polling {
                        start_poll();
                    }
                }
                Err(e) => {
                    // Keep the same files and restore the draft after a refused/failed send.
                    messages.update(|m| m.retain(|x| x.id != local_id));
                    if draft.get_untracked().is_empty() {
                        drafts::save(&owner.get_value(), &text);
                        draft.set(text);
                    }
                    send_error.set(Some(if e == "busy" {
                        "Moss is still working on your last message.".into()
                    } else if let Some(why) = e.strip_prefix("refused:") {
                        why.to_string()
                    } else {
                        "Your message could not be sent. Try again.".to_string()
                    }));
                    waiting.set(false);
                }
            }
        });
    };

    let keep_going = move || {
        send_error.set(None);
        spawn_local(async move {
            match api::keep_going_job().await {
                Ok(t) => {
                    messages.set(t.messages.clone());
                    let running = t.running;
                    let keep_polling = running || !t.queued.is_empty();
                    waiting.set(running);
                    thread.set(Some(t));
                    if keep_polling {
                        start_poll();
                    }
                }
                Err(e) => send_error.set(Some(e)),
            }
        });
    };

    let queue_busy_message = move || {
        let Some(text) = busy_prompt.get_untracked() else {
            return;
        };
        if busy_acting.get_untracked() {
            return;
        }
        busy_acting.set(true);
        send_error.set(None);
        spawn_local(async move {
            match api::queue_message(text).await {
                Ok(t) => {
                    busy_prompt.set(None);
                    draft.set(String::new());
                    drafts::save(&owner.get_value(), "");
                    messages.set(t.messages.clone());
                    let running = t.running;
                    let keep_polling = running || !t.queued.is_empty();
                    waiting.set(running);
                    thread.set(Some(t));
                    if keep_polling {
                        start_poll();
                    }
                }
                Err(e) => send_error.set(Some(e)),
            }
            busy_acting.set(false);
        });
    };

    let steer_busy_message = move || {
        let Some(text) = busy_prompt.get_untracked() else {
            return;
        };
        if busy_acting.get_untracked() {
            return;
        }
        busy_acting.set(true);
        send_error.set(None);
        spawn_local(async move {
            match api::steer_message(text).await {
                Ok(t) => {
                    busy_prompt.set(None);
                    draft.set(String::new());
                    drafts::save(&owner.get_value(), "");
                    unticked_approvals.update(|set| set.clear());
                    messages.set(t.messages.clone());
                    let running = t.running;
                    let keep_polling = running || !t.queued.is_empty();
                    waiting.set(running);
                    thread.set(Some(t));
                    if keep_polling {
                        start_poll();
                    }
                }
                Err(e) => send_error.set(Some(e)),
            }
            busy_acting.set(false);
        });
    };

    let discard_queued = move |id: String| {
        send_error.set(None);
        spawn_local(async move {
            match api::discard_queued_message(&id).await {
                Ok(t) => {
                    messages.set(t.messages.clone());
                    waiting.set(t.running);
                    thread.set(Some(t));
                }
                Err(e) => send_error.set(Some(e)),
            }
        });
    };

    let stop = move || {
        if stopping.get_untracked() || !waiting.get_untracked() {
            return;
        }
        stopping.set(true);
        send_error.set(None);
        spawn_local(async move {
            match api::stop_turn().await {
                Ok(t) => {
                    unticked_approvals.update(|set| set.clear());
                    messages.set(t.messages.clone());
                    let running = t.running;
                    waiting.set(running);
                    thread.set(Some(t));
                    let next = poll_gen.get_value().wrapping_add(1);
                    poll_gen.set_value(next);
                    if running {
                        poll_soon(thread, messages, waiting, poll_gen, next);
                    }
                }
                Err(e) => send_error.set(Some(e)),
            }
            stopping.set(false);
        });
    };

    let status = move || {
        if !connected.get() {
            return "No AI connected".into();
        }
        let Some(server_status) = thread.with(|t| t.as_ref().map(|t| t.status.clone())) else {
            return if load_error.get() {
                "Offline"
            } else {
                "Loading chat"
            }
            .into();
        };
        if waiting.get() && server_status == "Connected" {
            "Working".into()
        } else {
            server_status
        }
    };
    let model_label = Memo::new(move |_| {
        let label = thread.with(|t| t.as_ref().map(|t| t.model_label.clone()));
        label.filter(|_| connected.get()).unwrap_or_default()
    });
    let name = assistant_name.clone();
    let thinking_label = format!("{assistant_name} is thinking");

    let thinking_label = StoredValue::new(thinking_label);
    let assistant_name = StoredValue::new(assistant_name);
    let name = StoredValue::new(name);
    view! {
        <Show when=move || open.get()>
        <aside
            class=move || {
                let mut class = String::from("chatd");
                if docked.get() { class.push_str(" chatd--docked"); }
                if expanded.get() { class.push_str(" chatd--expanded"); }
                class
            }
            role="dialog"
            aria-modal=move || phone.get().then_some("true")
            aria-label=format!("Chat with {}", assistant_name.get_value())
            node_ref=aside_ref
            on:keydown=on_keydown
        >
            <div class="chatd__head">
                <div class="chatd-overlay-background">
                    <span class="chatd__mark">
                        {move || if active_agent.get().is_some() {
                            view! { <Icon svg=icons::BOT name="bot" size=16 /> }.into_any()
                        } else {
                            view! { <BrandMark size=16 /> }.into_any()
                        }}
                    </span>
                    <div class="chatd__id">
                        <div class="chatd__name">
                            {move || active_agent.get().map(|a| a.title).unwrap_or_else(|| name.get_value())}
                        </div>
                        <div class=move || if active_agent.get().is_none()
                            && (!connected.get() || thread.with(Option::is_none)) {
                            "chatd__status chatd__status--offline"
                        } else {
                            "chatd__status"
                        }>
                            {move || active_agent.get().map(|a| a.space_name).unwrap_or_else(status)}
                        </div>
                    </div>
                    <Show when=move || docked.get() && !phone.get()>
                        <button
                            type="button"
                            class="jds-iconbtn"
                            aria-label=move || if expanded.get() { "Shrink chat" } else { "Expand chat" }
                            title=move || if expanded.get() { "Shrink chat" } else { "Expand chat" }
                            on:click=move |_| on_toggle_expanded.run(())
                        >
                            {move || if expanded.get() {
                                view! { <Icon svg=icons::MINIMIZE2 name="minimize2" /> }
                            } else {
                                view! { <Icon svg=icons::MAXIMIZE2 name="maximize2" /> }
                            }}
                        </button>
                    </Show>
                </div>
                <div class="chatd-conversations">
                    <button
                        type="button"
                        class="jds-iconbtn"
                        aria-controls="chat-conversations"
                        aria-expanded=move || if conv_open.get() { "true" } else { "false" }
                        aria-label="Open conversations"
                        title="Conversations"
                        disabled=move || waiting.get()
                        on:click=move |_| toggle_conversations()
                    >
                        <Icon svg=icons::MENU name="menu" />
                    </button>
                    <Show when=move || conv_open.get()>
                        <div class="chatd-conversations__overlay" id="chat-conversations" aria-label="Conversations">
                            <div class="chatd-conversations__head">
                                <h2 class="chatd-conversations__title">"Conversations"</h2>
                                <button type="button" class="jds-iconbtn" aria-label="Close conversations" title="Close"
                                    on:click=move |_| conv_open.set(false)>
                                    <Icon svg=icons::X name="x" />
                                </button>
                            </div>
                            {move || conv_error.get().then(|| view! {
                                <div class="jds-empty" role="alert">
                                    <p class="jds-empty__title">"Conversations could not be loaded"</p>
                                    <div class="jds-empty__actions">
                                        <button type="button" class="jds-btn jds-btn--secondary" on:click=move |_| load_conversations()>"Try again"</button>
                                    </div>
                                </div>
                            })}
                            {move || {
                                let list = conversations.get();
                                let main = list.iter().find(|c| c.is_main).cloned();
                                main.map(|m| view! {
                                    <nav class="jds-navindex" aria-label="Main conversation">
                                        <p class="jds-navindex__label">"Main chat"</p>
                                        <ul class="jds-navindex__list">
                                            <li class="jds-navindex__row">
                                                <button type="button" class="jds-navindex__item" aria-label="Main chat"
                                                    aria-pressed=if m.current && active_agent.get().is_none() { "true" } else { "false" }
                                                    on:click={let id = m.id.clone(); move |_| choose(id.clone())}>
                                                    <span class="jds-navindex__name">
                                                        <span class="chatd-conversations__label">
                                                            <Icon svg=icons::HOUSE name="house" size=15 />
                                                            {m.title.clone()}
                                                        </span>
                                                    </span>
                                                </button>
                                            </li>
                                        </ul>
                                    </nav>
                                })
                            }}
                            <div class="chatd-conversations__side-head">
                                <p class="jds-eyebrow">"Side chats"</p>
                                <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" aria-label="New side chat"
                                    disabled=move || waiting.get() on:click=move |_| new_side()>
                                    <Icon svg=icons::PLUS name="plus" size=14 />
                                    "New side chat"
                                </button>
                            </div>
                            {move || {
                                let sides: Vec<_> = conversations.get().into_iter().filter(|c| !c.is_main).collect();
                                if sides.is_empty() {
                                    view! { <p class="chatd-conversations__empty" role="status">"No side chats yet"</p> }.into_any()
                                } else {
                                    view! {
                                        <nav class="jds-navindex" aria-label="Side conversations">
                                            <ul class="jds-navindex__list">
                                                {sides.into_iter().map(|c| {
                                                    let id = c.id.clone();
                                                    view! {
                                                        <li class="jds-navindex__row">
                                                            <button type="button" class="jds-navindex__item" aria-label=c.title.clone()
                                                                aria-pressed=if c.current && active_agent.get().is_none() { "true" } else { "false" }
                                                                on:click=move |_| choose(id.clone())>
                                                                <span class="jds-navindex__name">{c.title.clone()}</span>
                                                            </button>
                                                        </li>
                                                    }
                                                }).collect_view()}
                                            </ul>
                                        </nav>
                                    }.into_any()
                                }
                            }}
                            <crate::agents_drawer::AgentsDrawerSection
                                open=conv_open
                                active_key=active_agent_key
                                on_select=Callback::new(move |chat| {
                                    if active_agent.get_untracked().as_ref() != Some(&chat) {
                                        active_agent.set(Some(chat));
                                    }
                                    conv_open.set(false);
                                })
                            />
                        </div>
                    </Show>
                </div>
                <div class="chatd-overlay-background">
                    <button type="button" class="jds-iconbtn" aria-label="Close chat" title="Close chat" on:click=move |_| on_close.run(())>
                        <Icon svg=icons::X name="x" />
                    </button>
                </div>
            </div>

            {move || match active_agent.get() {
                Some(agent_chat) => {
                    let sig = Signal::derive(move || agent_chat.clone());
                    view! { <crate::agent_chat::AgentChatView active=sig covered=conv_open /> }.into_any()
                }
                None => view! {
            <div class="chatd__body-wrap">
                <div
                    class="chatd__body"
                    node_ref=body_ref
                    on:scroll=move |_| {
                        if let Some(body) = body_ref.get_untracked() {
                            let distance =
                                body.scroll_height() - body.scroll_top() - body.client_height();
                            pinned_to_bottom.set_value(distance <= 96);
                        }
                    }
                >
                    {move || load_error.get().then(|| view! {
                        <div class="jds-empty chatd-blank" role="alert">
                            <p class="jds-empty__title">"Chat could not be loaded"</p>
                            <div class="jds-empty__actions">
                                <button type="button" class="jds-btn jds-btn--secondary" on:click=move |_| reload()>"Try again"</button>
                            </div>
                        </div>
                    })}
                    <div class="chatd-thread">
                        <Show when=move || blank.get()>
                            <div class="chatd-open" class:chatd-open--off=move || !connected.get()>
                                <Show
                                    when=move || connected.get()
                                    fallback=move || view! {
                                        <p class="chatd-open__title">
                                            {format!("{} needs an AI", assistant_name.get_value())}
                                            " "
                                            <span>"to think with."</span>
                                        </p>
                                        <a class="jds-btn jds-btn--primary" href="/settings/ai">"Connect an AI"</a>
                                    }
                                >
                                    <p class="chatd-open__title">"What can I take" " " <span>"off your plate?"</span></p>
                                    <ul
                                        class="chatd-open__starters"
                                        aria-label="Ways to start"
                                        hidden=move || draft.with(|text| {
                                            !text.trim().is_empty() && !STARTERS.contains(&text.as_str())
                                        })
                                    >
                                        {STARTERS.map(|text| view! {
                                            <li>
                                                <button type="button" on:click=move |_| {
                                                    drafts::save(&owner.get_value(), text);
                                                    draft.set(text.to_string());
                                                    if let Some(input) = input_ref.get_untracked() { let _ = input.focus(); }
                                                }>
                                                    <span>{text}</span>
                                                    <Icon svg=icons::ARROW_RIGHT name="arrow-right" />
                                                </button>
                                            </li>
                                        }).collect_view()}
                                    </ul>
                                </Show>
                            </div>
                        </Show>
                        <For each=move || messages.get() key=|m| format!("{}:{}:{}", m.id, m.steps.len(), m.job.as_ref().map_or(0, |j| j.steps.len() + 1)) let:message>
                            <MessageRow message=message />
                        </For>
                        {move || active_job.get().map(|job| view! {
                            <JobCard
                                job=job
                                stopping=stopping
                                on_stop=Callback::new(move |_| stop())
                                on_keep_going=Callback::new(move |_| keep_going())
                            />
                        })}
                        <Show when=move || has_live_steps.get() && !has_active_job.get()>
                            <ol class="chatd-steps" aria-label="Steps">
                                <For
                                    each=move || live_steps.get()
                                    key=|s| (s.id.clone(), s.status, s.text.clone(), s.meta.clone())
                                    let:step
                                >
                                    <StepItem step=step />
                                </For>
                            </ol>
                        </Show>
                        <For each=move || thread.get().map(|t| t.approvals).unwrap_or_default()
                            key=|a| format!("{}:{:?}:{}", a.id, a.state, a.items.len()) let:card>
                            <crate::chat_cards::ApprovalCard
                                card=card
                                unticked=unticked_approvals
                                on_thread=Callback::new(move |t: ChatThread| {
                                    messages.set(t.messages.clone()); waiting.set(t.running); thread.set(Some(t));
                                })
                            />
                        </For>
                        <For each=move || thread.get().map(|t| t.completed).unwrap_or_default() key=|d| d.id.clone() let:done>
                            <crate::chat_cards::DoneRow done=done />
                        </For>
                        <Show when=move || has_live_text.get()>
                            <div class="chatd-msg">
                                <span class="chatd-msg__av"><BrandMark size=14 /></span>
                                <div class="chatd-bubble">
                                    <div class="chatd-md">
                                        {move || view! { <crate::chat_md::Markdown text=live_text.get() streaming=true /> }}
                                    </div>
                                </div>
                            </div>
                        </Show>
                        <Show when=move || show_loading.get()>
                            <div class="chatd-loading" aria-live="polite" aria-label=thinking_label.get_value()>
                                <span class="chatd-msg__av"><BrandMark size=14 /></span>
                                <svg class="chatd-loading__bar" xmlns="http://www.w3.org/2000/svg" viewBox="0 14 32 4"
                                    fill="currentColor" preserveAspectRatio="none" aria-hidden="true"
                                    inner_html=LOADING_BAR></svg>
                            </div>
                        </Show>
                    </div>
                </div>
            </div>

            <div class="chatd-overlay-background">
                <div class="chatd__composer" hidden=move || {
                    blank.get() && !connected.get() && draft.with(String::is_empty) && pending.with(Vec::is_empty)
                }>
                    {move || send_error.get().map(|e| view! { <p class="form-error">{e}</p> })}
                    {move || attach_error.get().map(|e| view! { <p class="form-error" role="alert">{e}</p> })}
                    <Show when=move || !queued_messages.with(Vec::is_empty)>
                        <div class="chatd-queued-list" aria-label="Queued messages">
                            <For each=move || queued_messages.get() key=|q: &QueuedMessage| q.id.clone() let:item>
                                {
                                    let id = item.id.clone();
                                    view! {
                                        <div class="chatd-queued" role="status">
                                            <span class="chatd-queued__text">{format!("Queued next: {}", item.text)}</span>
                                            <button
                                                type="button"
                                                class="jds-iconbtn"
                                                aria-label="Discard queued message"
                                                title="Discard"
                                                on:click=move |_| discard_queued(id.clone())
                                            >
                                                <Icon svg=icons::X name="x" size=13 />
                                            </button>
                                        </div>
                                    }
                                }
                            </For>
                        </div>
                    </Show>
                    {move || busy_prompt.get().map(|_| view! {
                        <div class="chatd-busy-choice" role="region" aria-label="Job already running">
                            <p class="chatd-busy-choice__text">"Moss is already working. Queue this for next or steer the running job?"</p>
                            <div class="chatd-busy-choice__actions">
                                <button
                                    type="button"
                                    class="jds-btn jds-btn--primary jds-btn--sm"
                                    disabled=move || busy_acting.get()
                                    on:click=move |_| steer_busy_message()
                                >"Steer job"</button>
                                <button
                                    type="button"
                                    class="jds-btn jds-btn--secondary jds-btn--sm"
                                    disabled=move || busy_acting.get()
                                    on:click=move |_| queue_busy_message()
                                >"Queue for next"</button>
                                <button
                                    type="button"
                                    class="jds-btn jds-btn--quiet jds-btn--sm"
                                    disabled=move || busy_acting.get()
                                    on:click=move |_| busy_prompt.set(None)
                                >"Cancel"</button>
                            </div>
                        </div>
                    })}
                    <files::PendingChips pending=pending />
                    <input type="file" multiple accept=files::ACCEPT class="chatd-attach__input" aria-label="Choose attachment files" node_ref=file_input
                        on:change=move |event| {
                            let input = event_target::<web_sys::HtmlInputElement>(&event);
                            let selected = input.files().map(|list| (0..list.length()).filter_map(|i| list.get(i)).collect()).unwrap_or_default();
                            if !waiting.get_untracked() { files::attach(selected, pending, attach_error); }
                            input.set_value("");
                        } />
                    <div class="chatd-input">
                        <textarea
                            aria-label=format!("Message {}", assistant_name.get_value())
                            placeholder=format!("Message {}", assistant_name.get_value())
                            rows="1"
                            node_ref=input_ref
                            prop:value=move || draft.get()
                            on:input=move |event| {
                                let text = event_target_value(&event);
                                drafts::save(&owner.get_value(), &text);
                                draft.set(text);
                            }
                            on:paste=move |event: ev::ClipboardEvent| {
                                if waiting.get_untracked() { return; }
                                if let Some(data) = event.clipboard_data() {
                                    let items = data.items();
                                    let images: Vec<_> = (0..items.length()).filter_map(|i| items.get(i)).filter(|i| matches!(i.type_().as_str(), "image/png" | "image/jpeg" | "image/webp" | "image/gif")).filter_map(|i| i.get_as_file().ok().flatten()).collect();
                                    if !images.is_empty() { event.prevent_default(); files::attach(images, pending, attach_error); }
                                }
                            }
                            on:keydown=move |event: ev::KeyboardEvent| {
                                if event.key() == "Enter" && !event.shift_key() && !event.is_composing() {
                                    event.prevent_default();
                                    send();
                                }
                            }
                        ></textarea>
                        <button type="button" class="jds-iconbtn" aria-label="Attach files" title="Attach files" disabled=move || waiting.get() || pending.with(|p| p.len() >= 5) on:click=move |_| { if let Some(input) = file_input.get_untracked() { input.click(); } }>
                            <Icon svg=icons::PAPERCLIP name="paperclip" />
                        </button>
                        <Show when=move || model_label.with(|l| !l.is_empty())>
                            <span class="chatd-model chatd-model--locked">{model_label}</span>
                        </Show>
                        <span class="chatd-input__gap"></span>
                        <Show when=move || waiting.get() && !draft.with(|d| d.trim().is_empty())>
                            <button
                                class="chatd-send"
                                aria-label="Queue or steer"
                                title="Queue or steer"
                                type="button"
                                on:click=move |_| send()
                            >
                                <Icon svg=icons::ARROW_UP name="arrow-up" size=17 />
                            </button>
                        </Show>
                        <button
                            class="chatd-send"
                            aria-label=move || if waiting.get() { "Stop generating" } else { "Send" }
                            title=move || if waiting.get() { "Stop" } else { "Send" }
                            type="button"
                            disabled=move || {
                                if waiting.get() {
                                    stopping.get()
                                } else {
                                    !files::can_send(&draft.get(), false, &pending.get())
                                }
                            }
                            on:click=move |_| {
                                if waiting.get_untracked() {
                                    stop();
                                } else {
                                    send();
                                }
                            }
                        >
                            {move || if waiting.get() {
                                view! { <Icon svg=icons::SQUARE name="square" size=15 /> }
                            } else {
                                view! { <Icon svg=icons::ARROW_UP name="arrow-up" size=17 /> }
                            }}
                        </button>
                    </div>
                </div>
            </div>
                }.into_any()
            }}
        </aside>
        </Show>
    }
}

/// How often the drawer asks for the thread while a turn runs so steps and streamed text stay live.
const POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// Reloads the thread after a short wait, and again until the turn stops running.
fn poll_soon(
    thread: RwSignal<Option<ChatThread>>,
    messages: RwSignal<Vec<ChatMessage>>,
    waiting: RwSignal<bool>,
    poll_gen: StoredValue<u64>,
    generation: u64,
) {
    set_timeout(
        move || {
            if poll_gen.try_get_value() != Some(generation) {
                return;
            }
            spawn_local(async move {
                if poll_gen.try_get_value() != Some(generation) {
                    return;
                }
                match api::chat_thread().await {
                    Ok(t) => {
                        if poll_gen.try_get_value() != Some(generation) {
                            return;
                        }
                        if messages.with_untracked(|cur| *cur != t.messages) {
                            messages.set(t.messages.clone());
                        }
                        if waiting.get_untracked() != t.running {
                            waiting.set(t.running);
                        }
                        let keep_polling = t.running || !t.queued.is_empty();
                        if thread.with_untracked(|cur| cur.as_ref() != Some(&t)) {
                            thread.set(Some(t));
                        }
                        if keep_polling {
                            poll_soon(thread, messages, waiting, poll_gen, generation);
                        }
                    }
                    // A failed poll is retried while this generation is still active, so a
                    // dropped connection does not strand the drawer.
                    Err(_) => {
                        if poll_gen.try_get_value() == Some(generation) {
                            poll_soon(thread, messages, waiting, poll_gen, generation);
                        }
                    }
                }
            });
        },
        POLL,
    );
}

/// Openers offered in an empty chat. Picking one fills the message box and sends nothing.
const STARTERS: [&str; 3] = [
    "What should I start with today?",
    "What slipped this week?",
    "Plan tomorrow with me",
];

const LOADING_BAR: &str = r##"<path opacity="0.8" d="M2 14 V18 H6 V14z"><animateTransform attributeName="transform" type="translate" values="0 0; 24 0; 0 0" dur="2s" begin="0" repeatCount="indefinite" keySplines="0.2 0.2 0.4 0.8;0.2 0.2 0.4 0.8" calcMode="spline"></animateTransform></path><path opacity="0.5" d="M0 14 V18 H8 V14z"><animateTransform attributeName="transform" type="translate" values="0 0; 24 0; 0 0" dur="2s" begin="0.1s" repeatCount="indefinite" keySplines="0.2 0.2 0.4 0.8;0.2 0.2 0.4 0.8" calcMode="spline"></animateTransform></path>"##;

#[component]
fn StepItem(step: ChatStep) -> impl IntoView {
    let class = match step.status {
        StepStatus::Now => "chatd-step chatd-step--now",
        StepStatus::Done => "chatd-step chatd-step--done",
        StepStatus::Failed => "chatd-step chatd-step--failed",
    };
    view! {
        <li class=class>
            <span class="chatd-step__icon">
                {match step.status {
                    StepStatus::Now => view! { <span class="chatd-spin"></span> }.into_any(),
                    StepStatus::Done => view! { <Icon svg=icons::CHECK name="check" size=14 /> }.into_any(),
                    StepStatus::Failed => view! { <Icon svg=icons::X name="x" size=14 /> }.into_any(),
                }}
            </span>
            <span class="chatd-step__text">{step.text}</span>
            {step.meta.map(|meta| view! { <span class="chatd-step__meta">{meta}</span> })}
        </li>
    }
}

#[component]
fn StepList(steps: Vec<ChatStep>) -> impl IntoView {
    view! {
        <ol class="chatd-steps" aria-label="Steps">
            {steps.into_iter().map(|step| view! { <StepItem step=step /> }).collect_view()}
        </ol>
    }
}

#[component]
fn FoldedSteps(steps: Vec<ChatStep>, #[prop(optional, into)] extra_class: String) -> impl IntoView {
    let count = steps.len();
    let label = if count == 1 {
        "1 step".to_owned()
    } else {
        format!("{count} steps")
    };
    let cls = if extra_class.is_empty() {
        "chatd-peek chatd-peek--quiet".to_owned()
    } else {
        format!("chatd-peek chatd-peek--quiet {extra_class}")
    };
    view! {
        <details class=cls>
            <summary class="chatd-peek__summary chatd-peek__summary--quiet">
                <span class="chatd-peek__label">{label}</span>
                <Icon svg=icons::CHEVRON_DOWN name="chevron-down" size=12 class="chatd-peek__chev" />
            </summary>
            <div class="chatd-peek__body">
                <StepList steps=steps />
            </div>
        </details>
    }
}

fn format_elapsed(secs: u64) -> String {
    if secs >= 3600 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if m == 0 {
            format!("{h} h")
        } else {
            format!("{h} h {m} min")
        }
    } else if secs >= 60 {
        format!("{} min", secs / 60)
    } else {
        format!("{secs} s")
    }
}

#[component]
fn JobCard(
    job: ChatJob,
    #[prop(optional)] stopping: Option<RwSignal<bool>>,
    #[prop(optional)] on_stop: Option<Callback<()>>,
    #[prop(optional)] on_keep_going: Option<Callback<()>>,
) -> impl IntoView {
    let is_running = job.state == JobState::Running;
    let (ind_class, head_text) = match job.state {
        JobState::Running => {
            let status = if job.warning.is_some() {
                "drift"
            } else {
                "ready"
            };
            (
                format!("jds-indicator jds-indicator--{status} jds-indicator--live"),
                format!("Running · {}", format_elapsed(job.elapsed_secs)),
            )
        }
        JobState::Stopped => (
            "jds-indicator jds-indicator--idle".to_owned(),
            job.status_text
                .clone()
                .unwrap_or_else(|| "Stopped".to_owned()),
        ),
        JobState::Done => (
            "jds-indicator jds-indicator--ready".to_owned(),
            format!("Done · {}", format_elapsed(job.elapsed_secs)),
        ),
        JobState::Failed => (
            "jds-indicator jds-indicator--error".to_owned(),
            job.status_text
                .clone()
                .unwrap_or_else(|| "Failed".to_owned()),
        ),
    };
    let done_steps: Vec<ChatStep> = if is_running {
        job.steps
            .iter()
            .filter(|s| s.status != StepStatus::Now)
            .cloned()
            .collect()
    } else {
        job.steps.clone()
    };
    let aria_label = format!("Job: {}", job.title);
    view! {
        <section class="chatd-job jds-card jds-card--pad-sm" aria-label=aria_label>
            <div class="chatd-job__stack">
                <div class="chatd-job__head">
                    <span class=ind_class>
                        <span class="jds-indicator__dot"></span>
                        {head_text}
                    </span>
                    {is_running.then(|| {
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--secondary jds-btn--sm"
                                disabled=move || stopping.is_some_and(|s| s.get())
                                on:click=move |_| {
                                    if let Some(cb) = on_stop {
                                        cb.run(());
                                    }
                                }
                            >
                                <Icon svg=icons::STOP name="stop" size=13 />
                                "Stop"
                            </button>
                        }
                    })}
                </div>
                <h2 class="chatd-job__title">{job.title}</h2>
                {job.warning.map(|warn| {
                    view! {
                        <div class="chatd-job__warn" role="status">
                            <Icon svg=icons::ALERT name="alert" size=16 />
                            <p>{warn.message}</p>
                            <button
                                type="button"
                                class="jds-btn jds-btn--secondary jds-btn--sm"
                                on:click=move |_| {
                                    if let Some(cb) = on_keep_going {
                                        cb.run(());
                                    }
                                }
                            >"Keep going"</button>
                        </div>
                    }
                })}
                {job.current_step.map(|step| view! {
                    <p class="chatd-job__now">
                        <span class="chatd-spin"></span>
                        {step}
                    </p>
                })}
                {job.summary.map(|summary| view! {
                    <p class="chatd-job__summary">{summary}</p>
                })}
                {(!done_steps.is_empty()).then(|| view! {
                    <FoldedSteps steps=done_steps extra_class="chatd-job__steps" />
                })}
            </div>
        </section>
    }
}

#[component]
fn MessageRow(message: ChatMessage) -> impl IntoView {
    match message.role {
        ChatRole::User => view! {
            <div class="chatd-msg chatd-msg--me">
                <div>
                    <files::SentChips attachments=message.attachments />
                    {(!message.text.is_empty()).then(|| view! { <div class="chatd-bubble">{message.text}</div> })}
                </div>
            </div>
        }
        .into_any(),
        ChatRole::Assistant if message.mute.is_some() => view! {
            {(!message.steps.is_empty()).then(|| view! { <FoldedSteps steps=message.steps.clone() /> })}
            <div class="chatd-msg">
                <span class="chatd-msg__av"><BrandMark size=14 /></span>
                <div>
                    <crate::chat_mute::MuteRecord result=message.mute.clone().unwrap() />
                    {(!message.text.is_empty() && message.text != message.mute.as_ref().unwrap().text()).then(|| view! {
                        <div class="chatd-bubble"><div class="chatd-md"><crate::chat_md::Markdown text=message.text.clone() /></div></div>
                    })}
                </div>
            </div>
        }
        .into_any(),
        ChatRole::Assistant => {
            let has_job = message.job.is_some();
            let suppress_bubble = message.failed
                && message
                    .job
                    .as_ref()
                    .and_then(|j| j.summary.as_deref())
                    .is_some_and(|s| s == message.text.trim());
            view! {
                {message.job.map(|job| view! { <JobCard job=job /> })}
                {(!has_job && !message.steps.is_empty()).then(|| view! { <FoldedSteps steps=message.steps.clone() /> })}
                {(!suppress_bubble && !message.text.trim().is_empty()).then(|| view! {
                    <div class="chatd-msg">
                        <span class="chatd-msg__av"><BrandMark size=14 /></span>
                        <div class="chatd-bubble">
                            <div class="chatd-md"><crate::chat_md::Markdown text=message.text /></div>
                        </div>
                    </div>
                })}
            }
            .into_any()
        }
    }
}

/// The unsent drawer message, kept in the browser under the key the old web app used so a
/// draft typed before the server moved is still there afterwards. The old app files the
/// main conversation's draft under that conversation's id, so the one such entry is the
/// draft this drawer shows. With none or several it falls back to the unselected slot.
mod drafts {
    use serde_json::{json, Map, Value};

    const KEY: &str = "moss.chatDrafts";
    const MAIN: &str = "__main__";

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    fn read(owner: &str) -> Map<String, Value> {
        let stored = storage().and_then(|s| s.get_item(KEY).ok().flatten());
        let Some(Value::Object(mut record)) = stored.and_then(|t| serde_json::from_str(&t).ok())
        else {
            return Map::new();
        };
        if record.get("ownerId").and_then(Value::as_str) != Some(owner) {
            return Map::new();
        }
        match record.remove("drafts") {
            Some(Value::Object(drafts)) => drafts,
            _ => Map::new(),
        }
    }

    pub(super) fn slot(drafts: &Map<String, Value>) -> String {
        if drafts.contains_key(MAIN) {
            return MAIN.to_owned();
        }
        let mut threads = drafts.keys().filter(|k| !k.starts_with("__"));
        match (threads.next(), threads.next()) {
            (Some(only), None) => only.clone(),
            _ => MAIN.to_owned(),
        }
    }

    pub fn load(owner: &str) -> String {
        if owner.is_empty() {
            return String::new();
        }
        let drafts = read(owner);
        drafts
            .get(&slot(&drafts))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    pub fn save(owner: &str, text: &str) {
        let Some(storage) = storage() else { return };
        if owner.is_empty() {
            return;
        }
        let mut drafts = read(owner);
        let slot = slot(&drafts);
        if text.is_empty() {
            drafts.remove(&slot);
        } else {
            drafts.insert(slot, Value::String(text.to_owned()));
        }
        drafts.retain(|_, v| v.as_str().is_some_and(|t| !t.is_empty()));
        if drafts.is_empty() {
            let _ = storage.remove_item(KEY);
        } else {
            let _ = storage.set_item(
                KEY,
                &json!({ "ownerId": owner, "drafts": drafts }).to_string(),
            );
        }
    }
}
