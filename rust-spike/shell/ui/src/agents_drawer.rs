//! Agent spaces, coordinators and open task rows inside the chat conversations drawer
//! (Stage 1 P5 + Daily work Phase 2 live SSE updates).

use std::collections::HashSet;
use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

use crate::frame::{Icon, Navigate};
use crate::{api, icons};

const OVERVIEW_REFRESH: Duration = Duration::from_secs(5);
pub const UNREACHABLE_LINE: &str = "Herdr isn't reachable";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveAgentChat {
    pub key: String,
    pub title: String,
    pub space_name: String,
    pub is_coordinator: bool,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct AgentLinkView {
    pub linked: bool,
    #[serde(default)]
    pub linked_account_name: Option<String>,
    #[serde(default)]
    pub is_linked_account: bool,
    #[serde(default)]
    pub can_link: bool,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct AgentSpaceItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub machine: Option<String>,
    #[serde(default)]
    pub coordinator: Option<String>,
    #[serde(default)]
    pub coordinator_running: bool,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct AgentTaskItem {
    #[serde(rename = "ref")]
    pub reference: String,
    pub title: String,
    pub space: String,
    pub status: String,
    #[serde(default)]
    pub status_line: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
    #[serde(default)]
    pub needs: Option<String>,
    #[serde(default)]
    pub chat: Option<String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct AgentOverviewView {
    pub reachable: bool,
    #[serde(default)]
    pub spaces: Vec<AgentSpaceItem>,
    #[serde(default)]
    pub tasks: Vec<AgentTaskItem>,
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SseHealthEvent {
    pub state: String,
}

#[cfg(any(target_arch = "wasm32", test))]
/// Applies one SSE frame (`overview` or `health`) to the drawer's current overview state.
pub fn apply_drawer_sse_event(
    current: Option<AgentOverviewView>,
    event_name: &str,
    data: &str,
) -> Option<AgentOverviewView> {
    match event_name {
        "overview" => serde_json::from_str::<AgentOverviewView>(data)
            .ok()
            .or(current),
        "health" => {
            let Ok(health) = serde_json::from_str::<SseHealthEvent>(data) else {
                return current;
            };
            if health.state != "up" {
                current.map(|mut ov| {
                    ov.reachable = false;
                    for space in &mut ov.spaces {
                        space.coordinator_running = false;
                    }
                    ov.tasks.clear();
                    ov
                })
            } else {
                current
            }
        }
        _ => current,
    }
}

/// Maps a backend task status word to its steady indicator class (using `--jds-task-*` tokens)
/// and human label. Done tasks are filtered out before display.
pub fn task_status_meta(status: &str) -> (&'static str, &'static str) {
    match status {
        "working" => ("jds-indicator--task-working", "Working"),
        "needs" => ("jds-indicator--task-needs-you", "Needs you"),
        "ready" => ("jds-indicator--task-ready", "Ready"),
        "merging" => ("jds-indicator--task-ready", "Merging"),
        "todo" => ("jds-indicator--task-waiting", "To do"),
        "queued" => ("jds-indicator--task-waiting", "Queued"),
        "hold" => ("jds-indicator--task-waiting", "On hold"),
        "done" => ("jds-indicator--task-waiting", "Done"),
        _ => ("jds-indicator--task-waiting", "Waiting"),
    }
}

fn task_subtitle(task: &AgentTaskItem) -> Option<String> {
    if task.status == "needs" {
        if let Some(needs) = task.needs.as_deref().filter(|s| !s.trim().is_empty()) {
            return Some(needs.to_string());
        }
    }
    let line = task
        .status_line
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.trim().is_empty());
    match (line, task.progress) {
        (Some(l), Some(p)) => Some(format!("{l} · {p}%")),
        (Some(l), None) => Some(l.to_string()),
        (None, Some(p)) => Some(format!("{p}%")),
        (None, None) => None,
    }
}

pub(crate) fn encode_uri_part(raw: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::encode_uri_component(raw).into()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        raw.bytes()
            .map(|b| match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod sse_wasm {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use leptos::prelude::set_timeout;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::EventSource;

    const RECONNECT_INITIAL_MS: u64 = 1_000;
    const RECONNECT_MAX_MS: u64 = 5_000;

    struct LiveConnection {
        source: EventSource,
        _on_open: Closure<dyn Fn(web_sys::Event)>,
        _on_error: Closure<dyn Fn(web_sys::Event)>,
        _listeners: Vec<(&'static str, Closure<dyn Fn(web_sys::MessageEvent)>)>,
    }

    impl Drop for LiveConnection {
        fn drop(&mut self) {
            self.source.set_onopen(None);
            self.source.set_onerror(None);
            for (name, cb) in &self._listeners {
                let _ = self
                    .source
                    .remove_event_listener_with_callback(name, cb.as_ref().unchecked_ref());
            }
            self.source.close();
        }
    }

    struct StreamInner {
        url: String,
        events: &'static [&'static str],
        stopped: bool,
        had_disconnect: bool,
        down: bool,
        backoff_ms: u64,
        attempt_id: u64,
        conn: Option<LiveConnection>,
        on_connected: Rc<dyn Fn(bool)>,
        on_disconnected: Rc<dyn Fn()>,
        on_event: Rc<dyn Fn(&'static str, String)>,
        visibility: Option<Closure<dyn Fn(web_sys::Event)>>,
    }

    fn page_hidden() -> bool {
        web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.hidden())
    }

    /// A hidden tab gives up its connection. The server speaks HTTP/1.1, where a browser allows
    /// six per host, so a few idle tabs would otherwise stall every other request.
    fn watch_visibility(inner: &Rc<RefCell<StreamInner>>) {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let watched = inner.clone();
        let on_change = Closure::<dyn Fn(web_sys::Event)>::new(move |_| {
            if page_hidden() {
                let mut st = watched.borrow_mut();
                st.had_disconnect = true;
                st.attempt_id = st.attempt_id.wrapping_add(1);
                st.conn = None;
            } else {
                let idle = {
                    let mut st = watched.borrow_mut();
                    st.backoff_ms = RECONNECT_INITIAL_MS;
                    st.conn.is_none()
                };
                if idle {
                    connect_attempt(watched.clone());
                }
            }
        });
        let _ = document.add_event_listener_with_callback(
            "visibilitychange",
            on_change.as_ref().unchecked_ref(),
        );
        inner.borrow_mut().visibility = Some(on_change);
    }

    #[derive(Clone)]
    pub(crate) struct StreamHandle(Rc<RefCell<StreamInner>>);

    impl StreamHandle {
        pub(crate) fn stop(&self) {
            if let Ok(mut st) = self.0.try_borrow_mut() {
                st.stopped = true;
                st.attempt_id = st.attempt_id.wrapping_add(1);
                st.conn = None;
                let document = web_sys::window().and_then(|w| w.document());
                if let (Some(document), Some(on_change)) = (document, st.visibility.take()) {
                    let _ = document.remove_event_listener_with_callback(
                        "visibilitychange",
                        on_change.as_ref().unchecked_ref(),
                    );
                }
            }
        }
    }

    impl Drop for StreamHandle {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub(crate) fn start_stream(
        url: String,
        events: &'static [&'static str],
        on_connected: impl Fn(bool) + 'static,
        on_disconnected: impl Fn() + 'static,
        on_event: impl Fn(&'static str, String) + 'static,
    ) -> StreamHandle {
        let inner = Rc::new(RefCell::new(StreamInner {
            url,
            events,
            stopped: false,
            had_disconnect: false,
            down: false,
            backoff_ms: RECONNECT_INITIAL_MS,
            attempt_id: 0,
            conn: None,
            on_connected: Rc::new(on_connected),
            on_disconnected: Rc::new(on_disconnected),
            on_event: Rc::new(on_event),
            visibility: None,
        }));
        watch_visibility(&inner);
        connect_attempt(inner.clone());
        StreamHandle(inner)
    }

    fn schedule_retry(inner: Rc<RefCell<StreamInner>>) {
        let (delay_ms, expected_attempt, on_disc) = {
            let mut st = inner.borrow_mut();
            if st.stopped {
                return;
            }
            st.conn = None;
            st.had_disconnect = true;
            let first_failure = !std::mem::replace(&mut st.down, true);
            let delay = st.backoff_ms;
            st.backoff_ms = (st.backoff_ms * 2).min(RECONNECT_MAX_MS);
            st.attempt_id = st.attempt_id.wrapping_add(1);
            (
                delay,
                st.attempt_id,
                first_failure.then(|| st.on_disconnected.clone()),
            )
        };
        if let Some(on_disc) = on_disc {
            on_disc();
        }
        set_timeout(
            move || {
                let should_connect = {
                    let st = inner.borrow();
                    !st.stopped && st.attempt_id == expected_attempt
                };
                if should_connect {
                    connect_attempt(inner);
                }
            },
            Duration::from_millis(delay_ms),
        );
    }

    fn connect_attempt(inner: Rc<RefCell<StreamInner>>) {
        let (url, events, attempt) = {
            let mut st = inner.borrow_mut();
            if st.stopped {
                return;
            }
            st.conn = None;
            st.attempt_id = st.attempt_id.wrapping_add(1);
            if page_hidden() {
                st.had_disconnect = true;
                return;
            }
            (st.url.clone(), st.events, st.attempt_id)
        };

        let Ok(source) = EventSource::new(&url) else {
            schedule_retry(inner);
            return;
        };

        let open_inner = inner.clone();
        let on_open = Closure::<dyn Fn(web_sys::Event)>::new(move |_| {
            let cb_and_flag = {
                let mut st = open_inner.borrow_mut();
                if st.stopped || st.attempt_id != attempt {
                    None
                } else {
                    let was_disc = st.had_disconnect;
                    st.down = false;
                    st.backoff_ms = RECONNECT_INITIAL_MS;
                    Some((st.on_connected.clone(), was_disc))
                }
            };
            if let Some((cb, was_disc)) = cb_and_flag {
                cb(was_disc);
            }
        });
        source.set_onopen(Some(on_open.as_ref().unchecked_ref()));

        let err_inner = inner.clone();
        let on_error = Closure::<dyn Fn(web_sys::Event)>::new(move |_| {
            let active = {
                let st = err_inner.borrow();
                !st.stopped && st.attempt_id == attempt
            };
            if active {
                schedule_retry(err_inner.clone());
            }
        });
        source.set_onerror(Some(on_error.as_ref().unchecked_ref()));

        let mut listeners = Vec::with_capacity(events.len());
        for &event_name in events {
            let ev_inner = inner.clone();
            let cb =
                Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
                    let handler = {
                        let st = ev_inner.borrow();
                        if st.stopped || st.attempt_id != attempt {
                            None
                        } else {
                            Some(st.on_event.clone())
                        }
                    };
                    if let (Some(h), Some(text)) = (handler, ev.data().as_string()) {
                        h(event_name, text);
                    }
                });
            let _ =
                source.add_event_listener_with_callback(event_name, cb.as_ref().unchecked_ref());
            listeners.push((event_name, cb));
        }

        let mut st = inner.borrow_mut();
        if st.stopped || st.attempt_id != attempt {
            return;
        }
        st.conn = Some(LiveConnection {
            source,
            _on_open: on_open,
            _on_error: on_error,
            _listeners: listeners,
        });
    }
}

#[component]
pub fn AgentsDrawerSection(
    open: RwSignal<bool>,
    #[prop(into)] active_key: Signal<Option<String>>,
    on_select: Callback<ActiveAgentChat>,
) -> impl IntoView {
    let link = RwSignal::new(None::<AgentLinkView>);
    let overview = RwSignal::new(None::<AgentOverviewView>);
    let expanded_spaces = RwSignal::new(HashSet::<String>::new());
    let stream_live = RwSignal::new(false);
    let poll_gen = StoredValue::new(0u64);
    let poll_pending = StoredValue::new(None::<u64>);
    #[cfg(target_arch = "wasm32")]
    let stream_slot = StoredValue::new_local(None::<sse_wasm::StreamHandle>);
    let nav = use_context::<Navigate>();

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

    let refresh_link_and_overview = move |gen_id: u64| {
        spawn_local(async move {
            if poll_gen.try_get_value() != Some(gen_id) || !open.get_untracked() {
                return;
            }
            let Ok(link_view) = api::get_json::<AgentLinkView>("/api/agents/link").await else {
                return;
            };
            if poll_gen.try_get_value() != Some(gen_id) || !open.get_untracked() {
                return;
            }
            let is_owner = link_view.linked && link_view.is_linked_account;
            link.set(Some(link_view));
            if is_owner {
                if let Ok(ov) = api::get_json::<AgentOverviewView>("/api/agents/overview").await {
                    if poll_gen.try_get_value() == Some(gen_id) && open.get_untracked() {
                        overview.set(Some(ov));
                    }
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let already_started = stream_slot
                        .try_with_value(|slot| slot.is_some())
                        .unwrap_or(true);
                    if !already_started
                        && poll_gen.try_get_value() == Some(gen_id)
                        && open.get_untracked()
                    {
                        let handle = sse_wasm::start_stream(
                            "/api/agents/events".to_string(),
                            &["overview", "health"],
                            move |was_disconnected| {
                                if poll_gen.try_get_value() != Some(gen_id) || !open.get_untracked()
                                {
                                    return;
                                }
                                stream_live.set(true);
                                if was_disconnected {
                                    spawn_local(async move {
                                        if let Ok(ov) = api::get_json::<AgentOverviewView>(
                                            "/api/agents/overview",
                                        )
                                        .await
                                        {
                                            if poll_gen.try_get_value() == Some(gen_id)
                                                && open.get_untracked()
                                            {
                                                overview.set(Some(ov));
                                            }
                                        }
                                    });
                                }
                            },
                            move || {
                                if poll_gen.try_get_value() != Some(gen_id) || !open.get_untracked()
                                {
                                    return;
                                }
                                stream_live.set(false);
                                spawn_local(async move {
                                    if let Ok(lv) =
                                        api::get_json::<AgentLinkView>("/api/agents/link").await
                                    {
                                        if poll_gen.try_get_value() != Some(gen_id)
                                            || !open.get_untracked()
                                        {
                                            return;
                                        }
                                        let still_owner = lv.linked && lv.is_linked_account;
                                        link.set(Some(lv));
                                        if still_owner {
                                            if let Ok(ov) = api::get_json::<AgentOverviewView>(
                                                "/api/agents/overview",
                                            )
                                            .await
                                            {
                                                if poll_gen.try_get_value() == Some(gen_id) {
                                                    overview.set(Some(ov));
                                                }
                                            }
                                        } else {
                                            overview.set(None);
                                            let _ = stream_slot.try_update_value(|slot| {
                                                if let Some(h) = slot.take() {
                                                    h.stop();
                                                }
                                            });
                                        }
                                    }
                                });
                                schedule_overview_poll(
                                    link,
                                    overview,
                                    open,
                                    stream_live,
                                    poll_gen,
                                    poll_pending,
                                    gen_id,
                                );
                            },
                            move |event_name, payload| {
                                if poll_gen.try_get_value() != Some(gen_id) || !open.get_untracked()
                                {
                                    return;
                                }
                                let next = apply_drawer_sse_event(
                                    overview.get_untracked(),
                                    event_name,
                                    &payload,
                                );
                                if overview.with_untracked(|cur| *cur != next) {
                                    overview.set(next);
                                }
                            },
                        );
                        stream_slot.set_value(Some(handle));
                    }
                }
            } else {
                overview.set(None);
                stop_active_stream();
            }
        });
    };

    Effect::new(move |_| {
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        stop_active_stream();
        if !open.get() {
            return;
        }
        refresh_link_and_overview(next);
        schedule_overview_poll(
            link,
            overview,
            open,
            stream_live,
            poll_gen,
            poll_pending,
            next,
        );
    });

    let toggle_space = move |space_id: String| {
        expanded_spaces.update(|set| {
            if !set.remove(&space_id) {
                set.insert(space_id);
            }
        });
    };

    view! {
        {move || {
            let Some(link_view) = link.get() else {
                return ().into_any();
            };
            if !link_view.linked {
                if !link_view.can_link {
                    return ().into_any();
                }
                return view! {
                    <nav class="jds-navindex chatd-agents-link-row" aria-label="Agents">
                        <p class="jds-navindex__label">"Agents"</p>
                        <ul class="jds-navindex__list">
                            <li class="jds-navindex__row">
                                <a
                                    href="/agents"
                                    class="jds-navindex__item"
                                    on:click=move |ev: leptos::ev::MouseEvent| {
                                        if ev.ctrl_key() || ev.meta_key() || ev.shift_key() {
                                            return;
                                        }
                                        ev.prevent_default();
                                        if let Some(n) = nav {
                                            n.0.run("/agents".to_string());
                                        }
                                    }
                                >
                                    "Move from herdr"
                                </a>
                            </li>
                        </ul>
                    </nav>
                }.into_any();
            }
            if !link_view.is_linked_account {
                return ().into_any();
            }
            let Some(ov) = overview.get() else {
                return ().into_any();
            };
            let reachable = ov.reachable;
            let tasks = ov.tasks;
            view! {
                <div data-agents-drawer="true">
                    {ov.spaces.into_iter().map(|space| {
                        let space_id = space.id.clone();
                        let space_name = space.name.clone();
                        let coord_key = space.coordinator.clone();
                        let coord_running = space.coordinator_running;
                        let is_expanded = Signal::derive({
                            let sid = space_id.clone();
                            move || expanded_spaces.with(|set| set.contains(&sid))
                        });
                        let space_tasks: Vec<AgentTaskItem> = tasks
                            .iter()
                            .filter(|t| t.space == space_id && t.status != "done")
                            .cloned()
                            .collect();
                        let toggle_id = space_id.clone();
                        let expand_label = format!("Expand {}", space_name);
                        let space_aria = space_name.clone();
                        let tasks_aria = format!("{} tasks", space_name);
                        view! {
                            <nav class="jds-navindex chatd-agents-space" aria-label=space_aria>
                                <div class="chatd-agents-space__head">
                                    <p class="chatd-agents-space__name">{space_name.clone()}</p>
                                    <button
                                        type="button"
                                        class="jds-btn jds-btn--quiet jds-btn--sm"
                                        aria-expanded=move || if is_expanded.get() { "true" } else { "false" }
                                        aria-label=expand_label
                                        on:click=move |_| toggle_space(toggle_id.clone())
                                    >
                                        {move || if is_expanded.get() {
                                            view! { <Icon svg=icons::CHEVRON_UP name="chevron-up" size=14 /> "Collapse" }
                                        } else {
                                            view! { <Icon svg=icons::CHEVRON_DOWN name="chevron-down" size=14 /> "Expand" }
                                        }}
                                    </button>
                                </div>
                                {coord_key.map(|ckey| {
                                    let pressed = {
                                        let ck = ckey.clone();
                                        move || active_key.get().as_deref() == Some(ck.as_str())
                                    };
                                    let select_key = ckey.clone();
                                    let select_space = space_name.clone();
                                    let sub = if !reachable {
                                        "Saved messages".to_string()
                                    } else if coord_running {
                                        "Coordinator · running".to_string()
                                    } else {
                                        "Coordinator".to_string()
                                    };
                                    view! {
                                        <ul class="jds-navindex__list">
                                            <li class="jds-navindex__row">
                                                <button
                                                    type="button"
                                                    class="jds-navindex__item"
                                                    data-agent-coordinator=space_id.clone()
                                                    aria-pressed=move || if pressed() { "true" } else { "false" }
                                                    on:click=move |_| on_select.run(ActiveAgentChat {
                                                        key: select_key.clone(),
                                                        title: "Coordinator".to_string(),
                                                        space_name: select_space.clone(),
                                                        is_coordinator: true,
                                                    })
                                                >
                                                    <span class="chatd-agents-convo">
                                                        <Icon svg=icons::BOT name="bot" size=15 />
                                                        <span class="chatd-agents-convo__main">
                                                            <span class="chatd-agents-convo__title">"Coordinator"</span>
                                                            <span class="chatd-agents-convo__sub">{sub}</span>
                                                        </span>
                                                    </span>
                                                </button>
                                            </li>
                                        </ul>
                                    }
                                })}
                                {if !reachable {
                                    view! {
                                        <p class="chatd-agents-unreachable" role="status">{UNREACHABLE_LINE}</p>
                                    }.into_any()
                                } else {
                                    let sname_for_tasks = space_name.clone();
                                    let board_href = format!(
                                        "/agents/space/{}",
                                        encode_uri_part(&space_id)
                                    );
                                    let board_target = board_href.clone();
                                    view! {
                                        <div>
                                            {(!space_tasks.is_empty()).then(|| view! {
                                                <ul class="chatd-agents-tasks" aria-label=tasks_aria>
                                                    {space_tasks.into_iter().map(|task| {
                                                        let (dot_cls, status_label) = task_status_meta(&task.status);
                                                        let sub = task_subtitle(&task);
                                                        let tref = task.reference.clone();
                                                        let ttitle = task.title.clone();
                                                        let tstatus = task.status.clone();
                                                        let tchat = task.chat.clone();
                                                        let sname = sname_for_tasks.clone();
                                                        view! {
                                                            <li>
                                                                {move || {
                                                                    if is_expanded.get() {
                                                                        if let Some(chat_key) = tchat.clone() {
                                                                            let ck = chat_key.clone();
                                                                            let pressed = move || active_key.get().as_deref() == Some(ck.as_str());
                                                                            let open_key = chat_key.clone();
                                                                            let open_title = tref.clone();
                                                                            let open_space = sname.clone();
                                                                            return view! {
                                                                                <button
                                                                                    type="button"
                                                                                    class="chatd-agents-task chatd-agents-task--clickable"
                                                                                    data-agent-task=tref.clone()
                                                                                    aria-pressed=move || if pressed() { "true" } else { "false" }
                                                                                    on:click=move |_| on_select.run(ActiveAgentChat {
                                                                                        key: open_key.clone(),
                                                                                        title: open_title.clone(),
                                                                                        space_name: open_space.clone(),
                                                                                        is_coordinator: false,
                                                                                    })
                                                                                >
                                                                                    <span class="chatd-agents-task__top">
                                                                                        <span class="chatd-agents-task__ref">{tref.clone()}</span>
                                                                                        <span class=format!("jds-indicator {dot_cls}") data-task-status=tstatus.clone()>
                                                                                            <span class="jds-indicator__dot" aria-hidden="true"></span>
                                                                                            {status_label}
                                                                                        </span>
                                                                                    </span>
                                                                                    <span class="chatd-agents-task__title">{ttitle.clone()}</span>
                                                                                    {sub.clone().map(|line| view! {
                                                                                        <span class="chatd-agents-task__line">{line}</span>
                                                                                    })}
                                                                                </button>
                                                                            }.into_any();
                                                                        }
                                                                    }
                                                                    view! {
                                                                        <div class="chatd-agents-task" data-agent-task=tref.clone()>
                                                                            <span class="chatd-agents-task__top">
                                                                                <span class="chatd-agents-task__ref">{tref.clone()}</span>
                                                                                <span class=format!("jds-indicator {dot_cls}") data-task-status=tstatus.clone()>
                                                                                    <span class="jds-indicator__dot" aria-hidden="true"></span>
                                                                                    {status_label}
                                                                                </span>
                                                                            </span>
                                                                            <span class="chatd-agents-task__title">{ttitle.clone()}</span>
                                                                            {sub.clone().map(|line| view! {
                                                                                <span class="chatd-agents-task__line">{line}</span>
                                                                            })}
                                                                        </div>
                                                                    }.into_any()
                                                                }}
                                                            </li>
                                                        }
                                                    }).collect_view()}
                                                </ul>
                                            })}
                                            <Show when=move || is_expanded.get()>
                                                <a
                                                    href=board_href.clone()
                                                    class="chatd-agents-board-link"
                                                    on:click={
                                                        let target = board_target.clone();
                                                        move |ev: leptos::ev::MouseEvent| {
                                                            if ev.ctrl_key() || ev.meta_key() || ev.shift_key() {
                                                                return;
                                                            }
                                                            ev.prevent_default();
                                                            if let Some(n) = nav {
                                                                n.0.run(target.clone());
                                                            }
                                                        }
                                                    }
                                                >
                                                    "Task board"
                                                </a>
                                            </Show>
                                        </div>
                                    }.into_any()
                                }}
                            </nav>
                        }
                    }).collect_view()}
                </div>
            }.into_any()
        }}
    }
}

fn schedule_overview_poll(
    link: RwSignal<Option<AgentLinkView>>,
    overview: RwSignal<Option<AgentOverviewView>>,
    open: RwSignal<bool>,
    stream_live: RwSignal<bool>,
    poll_gen: StoredValue<u64>,
    poll_pending: StoredValue<Option<u64>>,
    generation: u64,
) {
    // One poll chain per open drawer, however often the stream drops.
    if poll_pending.try_get_value() == Some(Some(generation)) {
        return;
    }
    let _ = poll_pending.try_update_value(|p| *p = Some(generation));
    set_timeout(
        move || {
            if poll_pending.try_get_value() == Some(Some(generation)) {
                let _ = poll_pending.try_update_value(|p| *p = None);
            }
            if poll_gen.try_get_value() != Some(generation)
                || !open.get_untracked()
                || stream_live.get_untracked()
            {
                return;
            }
            spawn_local(async move {
                if poll_gen.try_get_value() != Some(generation)
                    || !open.get_untracked()
                    || stream_live.get_untracked()
                {
                    return;
                }
                if let Ok(link_view) = api::get_json::<AgentLinkView>("/api/agents/link").await {
                    let is_owner = link_view.linked && link_view.is_linked_account;
                    link.set(Some(link_view));
                    if is_owner {
                        if let Ok(ov) =
                            api::get_json::<AgentOverviewView>("/api/agents/overview").await
                        {
                            overview.set(Some(ov));
                        }
                    } else {
                        overview.set(None);
                    }
                }
                if poll_gen.try_get_value() == Some(generation)
                    && open.get_untracked()
                    && !stream_live.get_untracked()
                {
                    schedule_overview_poll(
                        link,
                        overview,
                        open,
                        stream_live,
                        poll_gen,
                        poll_pending,
                        generation,
                    );
                }
            });
        },
        OVERVIEW_REFRESH,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_every_open_status_to_expected_dot_token_class() {
        assert_eq!(
            task_status_meta("working"),
            ("jds-indicator--task-working", "Working")
        );
        assert_eq!(
            task_status_meta("needs"),
            ("jds-indicator--task-needs-you", "Needs you")
        );
        assert_eq!(
            task_status_meta("ready"),
            ("jds-indicator--task-ready", "Ready")
        );
        assert_eq!(
            task_status_meta("merging"),
            ("jds-indicator--task-ready", "Merging")
        );
        assert_eq!(
            task_status_meta("todo"),
            ("jds-indicator--task-waiting", "To do")
        );
        assert_eq!(
            task_status_meta("queued"),
            ("jds-indicator--task-waiting", "Queued")
        );
        assert_eq!(
            task_status_meta("hold"),
            ("jds-indicator--task-waiting", "On hold")
        );
        assert_eq!(
            task_status_meta("done"),
            ("jds-indicator--task-waiting", "Done")
        );
    }

    #[test]
    fn sse_overview_and_health_events_update_drawer_and_mark_offline() {
        let live_json = json!({
            "reachable": true,
            "spaces": [{
                "id": "alpha",
                "name": "Alpha Space",
                "machine": "m:local",
                "coordinator": "p:alpha",
                "coordinator_running": true
            }],
            "tasks": [{
                "ref": "AL-1",
                "title": "Build SSE",
                "space": "alpha",
                "status": "working",
                "progress": 50
            }]
        })
        .to_string();

        let state = apply_drawer_sse_event(None, "overview", &live_json).expect("parsed overview");
        assert!(state.reachable);
        assert!(state.spaces[0].coordinator_running);
        assert_eq!(state.tasks.len(), 1);

        // Health down marks reachable=false, clears live tasks, and preserves space rows.
        let down = apply_drawer_sse_event(
            Some(state),
            "health",
            &json!({ "state": "down", "since": 100 }).to_string(),
        )
        .expect("offline overview");
        assert!(!down.reachable);
        assert!(!down.spaces[0].coordinator_running);
        assert!(down.tasks.is_empty());
        assert_eq!(UNREACHABLE_LINE, "Herdr isn't reachable");
    }

    #[test]
    fn burst_of_1000_overview_events_ends_equal_to_fresh_load() {
        let mut streamed = None;
        let mut last_payload = String::new();
        for i in 1..=1_000 {
            last_payload = json!({
                "reachable": true,
                "spaces": [{
                    "id": "alpha",
                    "name": "Alpha Space",
                    "machine": "m:local",
                    "coordinator": "p:alpha",
                    "coordinator_running": true
                }],
                "tasks": [{
                    "ref": "AL-1",
                    "title": format!("Burst step {i}"),
                    "space": "alpha",
                    "status": if i == 1_000 { "ready" } else { "working" },
                    "status_line": format!("Step {i}"),
                    "progress": (i % 100) as u8
                }]
            })
            .to_string();
            streamed = apply_drawer_sse_event(streamed, "overview", &last_payload);
        }
        let fresh: AgentOverviewView = serde_json::from_str(&last_payload).unwrap();
        assert_eq!(streamed, Some(fresh));
    }
}
