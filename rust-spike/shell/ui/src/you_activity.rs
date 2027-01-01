//! Settings / You: Activity and What's new. Settings / This server: Server log.

use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{Button, ButtonSize, ButtonVariant, EmptyState, Segmented};
use serde::Deserialize;

use crate::dates::moment;
use crate::pane_head::{LoadFailed, PaneHead, SectionWait};

/// Release-note dates shown before "Show older".
const RECENT_GROUPS: usize = 4;

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Call {
    id: String,
    at: String,
    label: String,
    model: String,
    duration_ms: Option<i32>,
    failed: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct AgentActionItem {
    id: String,
    at: String,
    label: String,
    #[serde(default)]
    target: Option<String>,
    device: String,
    outcome: String,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Calls {
    items: Vec<Call>,
    #[serde(default)]
    agent_actions: Vec<AgentActionItem>,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Event {
    id: String,
    at: String,
    text: String,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Events {
    items: Vec<Event>,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Note {
    category: String,
    title: String,
}

#[derive(Deserialize, Clone, PartialEq)]
struct NoteGroup {
    date: String,
    label: String,
    items: Vec<Note>,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Notes {
    groups: Vec<NoteGroup>,
}

fn seconds(ms: i32) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.1} s", f64::from(ms) / 1000.0)
    }
}

fn call_meta(call: &Call) -> String {
    let mut parts = vec![moment(&call.at), call.model.clone()];
    if let Some(ms) = call.duration_ms {
        parts.push(seconds(ms));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

fn action_meta(action: &AgentActionItem) -> String {
    let mut parts = Vec::new();
    if let Some(target) = action.target.as_deref().filter(|t| !t.is_empty()) {
        parts.push(target.to_string());
    }
    if !action.device.is_empty() {
        parts.push(action.device.clone());
    }
    let when = moment(&action.at);
    if !when.is_empty() {
        parts.push(when);
    }
    parts.join(" · ")
}

#[component]
pub fn ActivityPane() -> impl IntoView {
    let show = RwSignal::new("all".to_string());
    let data = RwSignal::new(None::<Result<Calls, String>>);
    Effect::new(move |_| {
        let filter = show.get();
        spawn_local(async move {
            let path = format!("/api/me/activity?show={filter}");
            let read = crate::api::get_json::<Calls>(&path)
                .await
                .map_err(|_| "Activity could not be loaded.".to_string());
            if show.get_untracked() == filter {
                data.set(Some(read));
            }
        });
    });

    view! {
        <div class="catalog-page you-pane">
        <PaneHead title="Activity" />
        <section class="jds-setting-section" aria-labelledby="you-agent-actions">
            <div class="jds-setting-section__head">
                <h2 id="you-agent-actions" class="jds-setting-section__title">"Agent actions"</h2>
            </div>
            {move || match data.get() {
                None => view! { <p class="jds-load" role="status">"Loading activity"</p> }.into_any(),
                Some(Err(_)) => view! { <SectionWait what="activity" failed=true /> }.into_any(),
                Some(Ok(loaded)) if loaded.agent_actions.is_empty() => view! {
                    <p class="jds-hint">"No agent actions yet"</p>
                }.into_any(),
                Some(Ok(loaded)) => view! {
                    <ul class="jds-rows" data-agent-actions="true">
                        {loaded.agent_actions.into_iter().map(|action| {
                            let meta = action_meta(&action);
                            let outcome = action.outcome.clone();
                            view! {
                                <li data-id=action.id>
                                    <div class="jds-rows__main">
                                        <span class="jds-rows__title">{action.label}</span>
                                        <span class="jds-rows__detail">
                                            {meta}
                                            {match outcome.as_str() {
                                                "started" => view! { " · " <span>"Result not recorded"</span> }.into_any(),
                                                "unknown" => view! { " · " <span>"Result unknown"</span> }.into_any(),
                                                "failed" => view! { " · " <span class="you-failed">"Failed"</span> }.into_any(),
                                                _ => ().into_any(),
                                            }}
                                        </span>
                                    </div>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                }.into_any(),
            }}
        </section>
        <section class="jds-setting-section" aria-labelledby="you-activity">
            <div class="jds-setting-section__head">
                <h2 id="you-activity" class="jds-setting-section__title">"Model calls"</h2>
                <Segmented aria_label="Show" value=Signal::from(show)
                    options=vec![
                        ("all".into(), "All".into()),
                        ("chat".into(), "Chat".into()),
                        ("jobs".into(), "Jobs".into()),
                    ]
                    on_change=Callback::new(move |next| show.set(next)) />
            </div>
            {move || match data.get() {
                None => view! { <p class="jds-load" role="status">"Loading activity"</p> }.into_any(),
                Some(Err(_)) => view! { <SectionWait what="activity" failed=true /> }.into_any(),
                Some(Ok(loaded)) if loaded.items.is_empty() => view! {
                    <p class="jds-hint">"No model calls yet"</p>
                }.into_any(),
                Some(Ok(loaded)) => view! {
                    <ul class="jds-rows">
                        {loaded.items.into_iter().map(|call| {
                            let meta = call_meta(&call);
                            view! {
                                <li data-id=call.id>
                                    <div class="jds-rows__main">
                                        <span class="jds-rows__title">{call.label}</span>
                                        <span class="jds-rows__detail">
                                            {meta}
                                            {call.failed.then(|| view! { " · " <span class="you-failed">"Failed"</span> })}
                                        </span>
                                    </div>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                }.into_any(),
            }}
        </section>
        </div>
    }
}

#[component]
pub fn WhatsNewPane() -> impl IntoView {
    let notes = RwSignal::new(None::<Result<Notes, String>>);
    let older = RwSignal::new(false);
    spawn_local(async move {
        let read = crate::api::get_json::<Notes>("/api/whats-new")
            .await
            .map_err(|_| "Release notes could not be loaded.".to_string());
        notes.set(Some(read));
    });

    view! {
        <div class="catalog-page you-pane">
        <PaneHead title="What's new" />
        {move || match notes.get() {
            None => view! { <p class="jds-load" role="status">"Loading release notes"</p> }.into_any(),
            Some(Err(_)) => view! { <LoadFailed message="Release notes could not be loaded" /> }.into_any(),
            Some(Ok(notes)) if notes.groups.is_empty() => view! {
                <EmptyState title="No release notes yet" />
            }.into_any(),
            Some(Ok(notes)) => {
                let total = notes.groups.len();
                let has_older = total > RECENT_GROUPS;
                let shown = if older.get() { total } else { total.min(RECENT_GROUPS) };
                let groups = notes.groups.into_iter().take(shown).map(|group| {
                    let id = format!("whatsnew-{}", group.date);
                    let labelled_by = id.clone();
                    view! {
                        <section class="jds-setting-section" aria-labelledby=labelled_by>
                            <div class="jds-setting-section__head">
                                <h2 id=id class="jds-setting-section__title">{crate::dates::day(&format!("{}T00:00:00", group.date))}</h2>
                            </div>
                            <ul class="jds-rows">
                                {group.items.into_iter().map(|note| view! {
                                    <li>
                                        <div class="jds-rows__main">
                                            <span class="jds-rows__title">{note.title}</span>
                                            <span class="jds-rows__detail">{note.category}</span>
                                        </div>
                                    </li>
                                }).collect_view()}
                            </ul>
                        </section>
                    }
                }).collect_view();
                view! {
                    {groups}
                    <Show when=move || has_older && !older.get()>
                        <div class="jds-more">
                            <Button variant=ButtonVariant::Secondary size=ButtonSize::Small
                                on_click=Callback::new(move |_| older.set(true))>
                                "Show older"
                            </Button>
                        </div>
                    </Show>
                }.into_any()
            }
        }}
        </div>
    }
}

#[component]
pub fn ServerLogPane() -> impl IntoView {
    let events = RwSignal::new(None::<Result<Vec<Event>, String>>);
    spawn_local(async move {
        let read = crate::api::get_json::<Events>("/api/admin/server-log")
            .await
            .map(|e| e.items)
            .map_err(|error| {
                if error.contains("(403)") {
                    "Only administrators can see the server log.".to_string()
                } else {
                    "The server log could not be loaded.".to_string()
                }
            });
        events.set(Some(read));
    });

    view! {
        <div class="catalog-page you-pane">
        <PaneHead title="Server log" />
        <section class="jds-setting-section" aria-labelledby="server-log">
            <div class="jds-setting-section__head">
                <h2 id="server-log" class="jds-setting-section__title">"Recent"</h2>
            </div>
            {move || match events.get() {
                None => view! { <p class="jds-load" role="status">"Loading the server log"</p> }.into_any(),
                Some(Err(_)) => view! { <SectionWait what="the server log" failed=true /> }.into_any(),
                Some(Ok(list)) if list.is_empty() => view! {
                    <p class="jds-hint">"Nothing logged yet"</p>
                }.into_any(),
                Some(Ok(list)) => view! {
                    <ul class="jds-rows">
                        {list.into_iter().map(|event| view! {
                            <li data-id=event.id>
                                <div class="jds-rows__main">
                                    <span class="jds-rows__title">{event.text}</span>
                                    <span class="jds-rows__detail">{moment(&event.at)}</span>
                                </div>
                            </li>
                        }).collect_view()}
                    </ul>
                }.into_any(),
            }}
        </section>
        </div>
    }
}
