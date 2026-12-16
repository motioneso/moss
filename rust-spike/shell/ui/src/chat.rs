//! Chat drawer: header, thread, waiting indicator and composer.
//! Markup and class names follow `apps/web/src/chat/chat-drawer.tsx`, `message-row.tsx`,
//! `chat-waiting-indicator.tsx` and `composer.tsx`.

use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_shell_contract::{ApprovalState, ChatMessage, ChatRole, ChatStep, ChatThread, StepStatus};

use crate::frame::{BrandMark, Icon};
use crate::{api, chat_attachments as files, icons};

#[component]
pub fn ChatDrawer(
    assistant_name: String,
    #[prop(into)] owner_id: String,
    open: RwSignal<bool>,
    #[prop(into)] docked: Signal<bool>,
    #[prop(into)] expanded: Signal<bool>,
    #[prop(into)] phone: Signal<bool>,
    on_toggle_expanded: Callback<()>,
    on_close: Callback<()>,
) -> impl IntoView {
    let thread = RwSignal::new(None::<ChatThread>);
    let messages = RwSignal::new(Vec::<ChatMessage>::new());
    let load_error = RwSignal::new(None::<String>);
    let send_error = RwSignal::new(None::<String>);
    let waiting = RwSignal::new(false);
    let stopping = RwSignal::new(false);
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
    let has_live_steps = Memo::new(move |_| !live_steps.with(Vec::is_empty));
    let has_live_text = Memo::new(move |_| !live_text.with(String::is_empty));
    let show_loading =
        Memo::new(move |_| waiting.get() && !has_live_steps.get() && !has_live_text.get());

    let start_poll = move || {
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        poll_soon(thread, messages, waiting, poll_gen, next);
    };

    // Load the thread the first time the drawer opens, and focus the composer on every open.
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        spawn_local(async move {
            if let Ok(value) = api::get_json::<serde_json::Value>("/api/ai/providers").await {
                connected.set(value["chatReady"].as_bool().unwrap_or(false));
            }
        });
        if thread.get_untracked().is_none() {
            spawn_local(async move {
                match api::chat_thread().await {
                    Ok(t) => {
                        load_error.set(None);
                        messages.set(t.messages.clone());
                        waiting.set(t.running);
                        let running = t.running;
                        thread.set(Some(t));
                        if running {
                            start_poll();
                        }
                    }
                    Err(e) => load_error.set(Some(e)),
                }
            });
        }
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
        send_error.set(None);
        messages.set(t.messages.clone());
        let running = t.running;
        waiting.set(running);
        thread.set(Some(t));
        conv_open.set(false);
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        if running {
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
        if !files::can_send(&text, waiting.get_untracked(), &pending.get_untracked()) {
            return;
        }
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
                    let running = t.running;
                    thread.set(Some(t));
                    if running {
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
                        "Your message didn't send. Try again.".to_string()
                    }));
                    waiting.set(false);
                }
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
        let server_status = thread
            .get()
            .map(|t| t.status)
            .unwrap_or_else(|| "Here when you need me".into());
        if waiting.get() && server_status == "Connected" {
            "Working".into()
        } else {
            server_status
        }
    };
    let model_label = move || thread.get().map(|t| t.model_label).unwrap_or_default();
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
                    <span class="chatd__mark"><BrandMark size=16 /></span>
                    <div class="chatd__id">
                        <div class="chatd__name">{name.get_value()}</div>
                        <div class="chatd__status">{status}</div>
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
                                <p class="jds-eyebrow">"Your conversations"</p>
                                <button type="button" class="jds-iconbtn" aria-label="Close conversations" title="Close"
                                    on:click=move |_| conv_open.set(false)>
                                    <Icon svg=icons::X name="x" />
                                </button>
                            </div>
                            {move || conv_error.get().then(|| view! {
                                <div class="chatd-conversations__empty" role="alert">
                                    <p>"Could not load conversations."</p>
                                    <button type="button" class="jds-btn jds-btn--quiet" on:click=move |_| load_conversations()>"Retry"</button>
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
                                                    aria-pressed=if m.current { "true" } else { "false" }
                                                    on:click={let id = m.id.clone(); move |_| choose(id.clone())}>
                                                    <span class="jds-navindex__name">
                                                        <span class="chatd-conversations__label">
                                                            <Icon svg=icons::HOUSE name="house" />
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
                                    <Icon svg=icons::PLUS name="plus" />
                                    "New side chat"
                                </button>
                            </div>
                            {move || {
                                let sides: Vec<_> = conversations.get().into_iter().filter(|c| !c.is_main).collect();
                                if sides.is_empty() {
                                    view! { <p class="chatd-conversations__empty" role="status">"Start a side chat to keep a topic together."</p> }.into_any()
                                } else {
                                    view! {
                                        <nav class="jds-navindex" aria-label="Side conversations">
                                            <ul class="jds-navindex__list">
                                                {sides.into_iter().map(|c| {
                                                    let id = c.id.clone();
                                                    view! {
                                                        <li class="jds-navindex__row">
                                                            <button type="button" class="jds-navindex__item" aria-label=c.title.clone()
                                                                aria-pressed=if c.current { "true" } else { "false" }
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
                        </div>
                    </Show>
                </div>
                <div class="chatd-overlay-background">
                    <div class="jds-menu">
                        <button type="button" class="jds-menu__trigger" aria-label="More chat options" aria-expanded="false" disabled>
                            <Icon svg=icons::ELLIPSIS name="ellipsis" size=15 />
                        </button>
                    </div>
                    <button type="button" class="jds-iconbtn" aria-label="Close chat" title="Close chat" on:click=move |_| on_close.run(())>
                        <Icon svg=icons::X name="x" />
                    </button>
                </div>
            </div>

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
                    {move || load_error.get().map(|e| view! { <p class="form-error">{format!("Chat couldn't load. {e}")}</p> })}
                    <div class="chatd-thread">
                        <Show when=move ||!connected.get() && messages.get().is_empty()><div class="jds-empty"><p class="jds-empty__title">"Connect an AI to start chatting"</p><div class="jds-empty__actions"><a class="jds-btn jds-btn--primary" href="/settings/ai">"Connect"</a></div></div></Show>
                        <For each=move || messages.get() key=|m| format!("{}:{}", m.id, m.steps.len()) let:message>
                            <MessageRow message=message />
                        </For>
                        <Show when=move || has_live_steps.get()>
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
                <div class="chatd__composer">
                    <div class="chatd__modelrow">
                        <div class="chatd-model chatd-model--locked">
                            <Icon svg=icons::LOCK name="lock" size=13 />
                            {model_label}
                        </div>
                    </div>
                    {move || send_error.get().map(|e| view! { <p class="form-error">{e}</p> })}
                    {move || attach_error.get().map(|e| view! { <p class="form-error" role="alert">{e}</p> })}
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
                            placeholder=format!("Message {}…", assistant_name.get_value())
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
                        <button type="button" class="jds-iconbtn" aria-label="Record voice message" title="Voice arrives with the chat port" disabled>
                            <Icon svg=icons::MIC name="mic" />
                        </button>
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
                        let running = t.running;
                        if thread.with_untracked(|cur| cur.as_ref() != Some(&t)) {
                            thread.set(Some(t));
                        }
                        if running {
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
fn FoldedSteps(steps: Vec<ChatStep>) -> impl IntoView {
    let count = steps.len();
    let label = if count == 1 {
        "1 step".to_owned()
    } else {
        format!("{count} steps")
    };
    view! {
        <details class="chatd-peek chatd-peek--quiet">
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
        ChatRole::Assistant => view! {
            {(!message.steps.is_empty()).then(|| view! { <FoldedSteps steps=message.steps.clone() /> })}
            <div class="chatd-msg">
                <span class="chatd-msg__av"><BrandMark size=14 /></span>
                <div class="chatd-bubble">
                    <div class="chatd-md"><crate::chat_md::Markdown text=message.text /></div>
                </div>
            </div>
        }
        .into_any(),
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
