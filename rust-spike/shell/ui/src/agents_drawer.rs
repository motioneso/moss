//! Agent spaces, coordinators and open task rows inside the chat conversations drawer (Stage 1 P5).

use std::collections::HashSet;
use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

use crate::frame::{Icon, Navigate};
use crate::{api, icons};

const OVERVIEW_REFRESH: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveAgentChat {
    pub key: String,
    pub title: String,
    pub space_name: String,
    pub is_coordinator: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentLinkView {
    pub linked: bool,
    #[serde(default)]
    pub linked_account_name: Option<String>,
    #[serde(default)]
    pub is_linked_account: bool,
    #[serde(default)]
    pub can_link: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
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

#[derive(Deserialize, Clone, PartialEq)]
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

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentOverviewView {
    pub reachable: bool,
    #[serde(default)]
    pub spaces: Vec<AgentSpaceItem>,
    #[serde(default)]
    pub tasks: Vec<AgentTaskItem>,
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
        .filter(|s| !s.is_empty());
    match (line, task.progress) {
        (Some(l), Some(p)) => Some(format!("{l} · {p}%")),
        (Some(l), None) => Some(l.to_string()),
        (None, Some(p)) => Some(format!("{p}%")),
        (None, None) => None,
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
    let poll_gen = StoredValue::new(0u64);
    let nav = use_context::<Navigate>();

    on_cleanup(move || {
        let _ = poll_gen.try_update_value(|g| *g = g.wrapping_add(1));
    });

    let fetch_once = move || {
        spawn_local(async move {
            let Ok(link_view) = api::get_json::<AgentLinkView>("/api/agents/link").await else {
                return;
            };
            let is_owner = link_view.linked && link_view.is_linked_account;
            link.set(Some(link_view));
            if is_owner {
                if let Ok(ov) = api::get_json::<AgentOverviewView>("/api/agents/overview").await {
                    overview.set(Some(ov));
                }
            } else {
                overview.set(None);
            }
        });
    };

    Effect::new(move |_| {
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        if !open.get() {
            return;
        }
        fetch_once();
        schedule_overview_poll(link, overview, open, poll_gen, next);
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
                                        <p class="chatd-agents-unreachable" role="status">"herdr is not reachable"</p>
                                    }.into_any()
                                } else {
                                    let sname_for_tasks = space_name.clone();
                                    let board_href = format!(
                                        "/agents/space/{}",
                                        js_sys::encode_uri_component(&space_id)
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
    poll_gen: StoredValue<u64>,
    generation: u64,
) {
    set_timeout(
        move || {
            if poll_gen.try_get_value() != Some(generation) || !open.get_untracked() {
                return;
            }
            spawn_local(async move {
                if poll_gen.try_get_value() != Some(generation) || !open.get_untracked() {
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
                if poll_gen.try_get_value() == Some(generation) && open.get_untracked() {
                    schedule_overview_poll(link, overview, open, poll_gen, generation);
                }
            });
        },
        OVERVIEW_REFRESH,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
