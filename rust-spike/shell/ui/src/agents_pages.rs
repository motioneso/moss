//! Agents pages: Spaces list (`/agents`) and Space detail page (`/agents/space/<id>`)
//! with Tasks board, New task, Task detail, Send back, Accept on Ready tasks,
//! Chats tab, and Artifacts list (Stage 1 P6 & Daily work Phase 3).

use std::collections::HashSet;
use std::time::Duration;

use gloo_net::http::Request;
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agents_artifact::{
    artifact_page_path, fetch_evidence, parse_artifact_path, proof_destination, ArtifactViewer,
    DeleteArtifactDialog,
};
use crate::agents_board_card::AgentBoardCard;
use crate::agents_drawer::{task_status_meta, ActiveAgentChat};
use crate::agents_new_task::NewTaskDialog;
use crate::agents_send_back::SendBackDialog;
use crate::agents_task_controls::{delete_artifact, AutopilotSwitch, DeleteOutcome};
use crate::agents_task_detail::TaskDetailDialog;
use crate::frame::{Icon, Navigate, OpenAgentChat};
use crate::move_from_herdr::MoveFromHerdrCard;
use crate::{api, icons};

const PAGE_REFRESH: Duration = Duration::from_secs(5);

pub const MAX_TASK_TITLE_CHARS: usize = 300;
pub const MAX_TASK_TEXT_CHARS: usize = 4_000;

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentLinkInfo {
    pub linked: bool,
    #[serde(default)]
    pub linked_account_name: Option<String>,
    #[serde(default)]
    pub is_linked_account: bool,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default)]
    pub can_link: bool,
    #[serde(default)]
    pub level: String,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentMachineInfo {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub online: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentSpaceInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub machine: Option<String>,
    #[serde(default)]
    pub coordinator: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub coordinator_running: bool,
    #[serde(default)]
    pub learn_facts: bool,
    #[serde(default)]
    pub autopilot: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentTaskInfo {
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
    #[serde(default)]
    pub agent_running: bool,
    #[serde(default)]
    pub updated_at: Option<u64>,
    #[serde(default)]
    pub done_at: Option<u64>,
    #[serde(default)]
    pub summary: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentArtifactInfo {
    pub id: String,
    pub title: String,
    pub space: String,
    #[serde(default)]
    pub at: Option<u64>,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub version: u32,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentOverviewInfo {
    pub reachable: bool,
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub machines: Vec<AgentMachineInfo>,
    #[serde(default)]
    pub spaces: Vec<AgentSpaceInfo>,
    #[serde(default)]
    pub tasks: Vec<AgentTaskInfo>,
    #[serde(default)]
    pub artifacts: Vec<AgentArtifactInfo>,
}

pub fn is_talk(level: &str) -> bool {
    level == "talk"
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentTaskNoteInfo {
    #[serde(default)]
    pub at: Option<u64>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub text: String,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentTaskDetailInfo {
    pub task: AgentTaskInfo,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub held: bool,
    #[serde(default)]
    pub notes: Vec<AgentTaskNoteInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentWriteError {
    pub message: String,
    pub uncertain: bool,
    pub approval_required: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpaceTab {
    Tasks,
    Chats,
    Artifacts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenNewTaskState {
    space_id: String,
    space_name: String,
    coordinator_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenTaskDetailState {
    task_ref: String,
    space_name: String,
    coordinator_key: Option<String>,
}

/// Parses `/agents/space/<id>` to extract the space id, or `None` for `/agents`.
pub fn parse_space_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/agents/space/")?;
    let raw = rest.split(['/', '?']).next().unwrap_or("").trim();
    if raw.is_empty() {
        return None;
    }
    Some(decode_segment(raw))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extracts and percent-decodes the `chat` query parameter from a URL search string or path
/// (e.g. `?chat=p%3Aalpha` or `/agents/space/alpha?chat=p%3Aalpha`).
pub fn parse_chat_query_param(input: &str) -> Option<String> {
    let query = match input.split_once('?') {
        Some((_, q)) => q,
        None => return None,
    };
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "chat" {
                let decoded = percent_decode(v);
                let trimmed = decoded.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    None
}

/// Resolves a chat key from a deep link into an `ActiveAgentChat` using the live overview,
/// falling back to a read-only chat entry when the key is archived or herdr is unreachable.
pub fn resolve_active_agent_chat(ov: &AgentOverviewInfo, chat_key: &str) -> ActiveAgentChat {
    for space in &ov.spaces {
        if space.coordinator.as_deref() == Some(chat_key) {
            return ActiveAgentChat {
                key: chat_key.to_owned(),
                title: format!("{} coordinator", space.name),
                space_name: space.name.clone(),
                is_coordinator: true,
            };
        }
    }
    for task in &ov.tasks {
        if task.chat.as_deref() == Some(chat_key) {
            let space_name = ov
                .spaces
                .iter()
                .find(|s| s.id == task.space)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| task.space.clone());
            return ActiveAgentChat {
                key: chat_key.to_owned(),
                title: format!("{} {}", task.reference, task.title),
                space_name,
                is_coordinator: false,
            };
        }
    }
    ActiveAgentChat {
        key: chat_key.to_owned(),
        title: chat_key.to_owned(),
        space_name: String::new(),
        is_coordinator: false,
    }
}

fn current_chat_query(path: &str) -> Option<String> {
    if let Some(found) = parse_chat_query_param(path) {
        return Some(found);
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Ok(search) = web_sys::window()
            .map(|w| w.location().search())
            .transpose()
            .map(|o| o.unwrap_or_default())
        {
            return parse_chat_query_param(&search);
        }
    }
    None
}

pub(crate) fn decode_segment(raw: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::decode_uri_component(raw)
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| raw.to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        raw.to_string()
    }
}

pub(crate) fn encode_segment(raw: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::encode_uri_component(raw).into()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        raw.to_string()
    }
}

pub fn can_accept_task(status: &str, is_linked_account: bool) -> bool {
    is_linked_account && status == "ready"
}

pub fn can_send_back_task(status: &str, is_linked_account: bool) -> bool {
    is_linked_account && status == "ready"
}

pub fn can_ask_to_start_task(status: &str, is_linked_account: bool, has_coordinator: bool) -> bool {
    is_linked_account && has_coordinator && status == "todo"
}

/// Deterministic coordinator sentence from Spec §5.6 & §6: built strictly from the backend's
/// task key, with no model involvement.
pub fn ask_to_start_sentence(task_ref: &str) -> String {
    format!("Start task {}.", task_ref.trim())
}

pub async fn accept_task(task_ref: &str, comment: Option<&str>) -> Result<(), String> {
    let url = format!("/api/agents/tasks/{}/accept", encode_segment(task_ref));
    let payload = match comment.map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => json!({ "comment": text }),
        None => json!({}),
    };
    let response = Request::post(&url)
        .json(&payload)
        .map_err(crate::api::unreachable)?
        .send()
        .await
        .map_err(|_| "Could not reach Moss. Try again.".to_string())?;
    if !response.ok() {
        let msg = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("Accept failed ({})", response.status()));
        return Err(msg);
    }
    Ok(())
}

pub async fn fetch_task_detail(task_ref: &str) -> Result<AgentTaskDetailInfo, String> {
    let url = format!("/api/agents/tasks/{}", encode_segment(task_ref));
    api::get_json::<AgentTaskDetailInfo>(&url).await
}

pub async fn create_space_task(
    space_id: &str,
    title: &str,
    brief: &str,
) -> Result<String, AgentWriteError> {
    let url = format!("/api/agents/spaces/{}/tasks", encode_segment(space_id));
    let response = Request::post(&url)
        .json(&json!({ "title": title, "brief": brief }))
        .map_err(|e| AgentWriteError {
            message: crate::api::unreachable(e),
            uncertain: false,
            approval_required: false,
        })?
        .send()
        .await
        .map_err(|_| AgentWriteError {
            message: "Could not reach Moss. Check the board before trying again.".to_string(),
            uncertain: true,
            approval_required: false,
        })?;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    if !(200..=299).contains(&status) {
        let approval_required =
            status == 403 && body["code"].as_str() == Some("device_approval_required");
        let message = body["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("Could not add task ({status})"));
        return Err(AgentWriteError {
            message,
            uncertain: status == 504,
            approval_required,
        });
    }
    let created_ref = body["ref"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AgentWriteError {
            message: "No reply from Herdr. Check before you try again.".to_string(),
            uncertain: true,
            approval_required: false,
        })?;
    Ok(created_ref.to_owned())
}

pub async fn send_back_task(task_ref: &str, comment: Option<&str>) -> Result<(), AgentWriteError> {
    let url = format!("/api/agents/tasks/{}/send-back", encode_segment(task_ref));
    let payload = match comment.map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => json!({ "comment": text }),
        None => json!({}),
    };
    let response = Request::post(&url)
        .json(&payload)
        .map_err(|e| AgentWriteError {
            message: crate::api::unreachable(e),
            uncertain: false,
            approval_required: false,
        })?
        .send()
        .await
        .map_err(|_| AgentWriteError {
            message: "Could not reach Moss. Check the board before trying again.".to_string(),
            uncertain: true,
            approval_required: false,
        })?;
    let status = response.status();
    if !(200..=299).contains(&status) {
        let body = response.json::<Value>().await.unwrap_or(Value::Null);
        let approval_required =
            status == 403 && body["code"].as_str() == Some("device_approval_required");
        let message = body["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("Send back failed ({status})"));
        return Err(AgentWriteError {
            message,
            uncertain: status == 504,
            approval_required,
        });
    }
    Ok(())
}

pub async fn send_coordinator_message(
    coordinator_key: &str,
    text: &str,
) -> Result<(), AgentWriteError> {
    let url = format!("/api/agents/chats/{}/send", encode_segment(coordinator_key));
    let response = Request::post(&url)
        .json(&json!({ "text": text }))
        .map_err(|e| AgentWriteError {
            message: crate::api::unreachable(e),
            uncertain: false,
            approval_required: false,
        })?
        .send()
        .await
        .map_err(|_| AgentWriteError {
            message: "Could not reach Moss. Check coordinator chat before trying again."
                .to_string(),
            uncertain: true,
            approval_required: false,
        })?;
    let status = response.status();
    if !(200..=299).contains(&status) {
        let body = response.json::<Value>().await.unwrap_or(Value::Null);
        let approval_required =
            status == 403 && body["code"].as_str() == Some("device_approval_required");
        let message = body["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("Message failed ({status})"));
        return Err(AgentWriteError {
            message,
            uncertain: status == 504,
            approval_required,
        });
    }
    Ok(())
}

async fn update_learn_facts(space_id: &str, learn_facts: bool) -> Result<bool, String> {
    let url = format!("/api/agents/spaces/{}", encode_segment(space_id));
    let response = Request::put(&url)
        .json(&json!({ "learn_facts": learn_facts }))
        .map_err(crate::api::unreachable)?
        .send()
        .await
        .map_err(|_| "Could not reach Moss. Try again.".to_string())?;
    if !response.ok() {
        let msg = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("Save failed ({})", response.status()));
        return Err(msg);
    }
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    Ok(body["space"]["learn_facts"]
        .as_bool()
        .unwrap_or(learn_facts))
}

pub(crate) fn format_timestamp(secs: Option<u64>) -> Option<String> {
    let ts = secs?;
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64((ts as f64) * 1000.0));
        if date.get_time().is_nan() {
            return None;
        }
        let iso: String = date.to_iso_string().into();
        let formatted = crate::dates::moment(&iso);
        (!formatted.is_empty()).then_some(formatted)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(ts.to_string())
    }
}

fn board_column_for_status(status: &str) -> &'static str {
    match status {
        "needs" => "needs",
        "ready" | "merging" => "ready",
        "working" => "working",
        "done" => "done",
        _ => "up_next",
    }
}

#[component]
pub fn AgentsPage(#[prop(into)] path: Signal<String>, is_admin: bool) -> impl IntoView {
    let link = RwSignal::new(None::<AgentLinkInfo>);
    let overview = RwSignal::new(None::<AgentOverviewInfo>);
    let load_failed = RwSignal::new(false);
    let action_error = RwSignal::new(None::<String>);
    let busy_accept = RwSignal::new(HashSet::<String>::new());
    let busy_toggle = RwSignal::new(HashSet::<String>::new());
    let poll_gen = StoredValue::new(0u64);
    let open_chat = use_context::<OpenAgentChat>();
    let opened_query_chat = RwSignal::new(None::<String>);
    provide_context(crate::agent_asks::AsksFeed::watch());

    on_cleanup(move || {
        let _ = poll_gen.try_update_value(|g| *g = g.wrapping_add(1));
    });

    Effect::new(move |_| {
        let current_path = path.get();
        let Some(chat_key) = current_chat_query(&current_path) else {
            return;
        };
        if opened_query_chat.get_untracked().as_deref() == Some(chat_key.as_str()) {
            return;
        }
        let Some(ov) = overview.get() else {
            return;
        };
        if let Some(open) = open_chat {
            open.0.run(resolve_active_agent_chat(&ov, &chat_key));
            opened_query_chat.set(Some(chat_key));
        }
    });

    let fetch_now = move || {
        spawn_local(async move {
            let Ok(link_view) = api::get_json::<AgentLinkInfo>("/api/agents/link").await else {
                load_failed.set(true);
                return;
            };
            let is_owner = link_view.linked && link_view.is_linked_account;
            link.set(Some(link_view));
            if is_owner {
                match api::get_json::<AgentOverviewInfo>("/api/agents/overview").await {
                    Ok(ov) => overview.set(Some(ov)),
                    Err(_) => load_failed.set(true),
                }
            } else {
                overview.set(None);
            }
        });
    };

    Effect::new(move |_| {
        let next = poll_gen.get_value().wrapping_add(1);
        poll_gen.set_value(next);
        fetch_now();
        schedule_page_poll(link, overview, poll_gen, next);
    });

    let on_refresh = Callback::new(move |()| fetch_now());

    let on_toggle_facts = Callback::new(move |(space_id, next_val): (String, bool)| {
        if busy_toggle.with_untracked(|s| s.contains(&space_id)) {
            return;
        }
        action_error.set(None);
        busy_toggle.update(|s| {
            s.insert(space_id.clone());
        });
        spawn_local(async move {
            match update_learn_facts(&space_id, next_val).await {
                Ok(saved) => {
                    overview.update(|maybe_ov| {
                        if let Some(ov) = maybe_ov {
                            if let Some(sp) = ov.spaces.iter_mut().find(|s| s.id == space_id) {
                                sp.learn_facts = saved;
                            }
                        }
                    });
                }
                Err(msg) => action_error.set(Some(msg)),
            }
            busy_toggle.update(|s| {
                s.remove(&space_id);
            });
        });
    });

    let on_accept = Callback::new(move |task_ref: String| {
        if busy_accept.with_untracked(|s| s.contains(&task_ref)) {
            return;
        }
        action_error.set(None);
        busy_accept.update(|s| {
            s.insert(task_ref.clone());
        });
        spawn_local(async move {
            match accept_task(&task_ref, None).await {
                Ok(()) => fetch_now(),
                Err(msg) => action_error.set(Some(msg)),
            }
            busy_accept.update(|s| {
                s.remove(&task_ref);
            });
        });
    });

    let nav = use_context::<Navigate>();
    // The proof is looked up only when asked for, then opened on its own page.
    let on_open_proof = Callback::new(move |task_ref: String| {
        action_error.set(None);
        spawn_local(async move {
            let found = fetch_evidence(&task_ref).await;
            match found.and_then(|evidence| proof_destination(&task_ref, evidence)) {
                Ok(to) => {
                    if let Some(n) = nav {
                        n.0.run(to);
                    }
                }
                Err(msg) => {
                    let _ = action_error.try_set(Some(msg));
                }
            }
        });
    });

    let nothing_loaded =
        Memo::new(move |_| load_failed.get() && (link.get().is_none() || overview.get().is_none()));

    view! {
        <div class="jds-page agents-page" data-agents-page="true">
            {move || action_error.get().map(|msg| view! {
                <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
            })}

            {move || {
                if nothing_loaded.get() {
                    return view! {
                        <crate::pane_head::LoadFailed message="Agents could not be loaded" />
                    }.into_any();
                }
                let current_path = path.get();
                if let Some((space_id, artifact_id)) = parse_artifact_path(&current_path) {
                    view! {
                        <ArtifactViewer
                            space_id=space_id
                            artifact_id=artifact_id
                            link=link
                            overview=overview
                            busy_accept=busy_accept
                            on_accept=on_accept
                            on_refresh=on_refresh
                        />
                    }.into_any()
                } else if let Some(space_id) = parse_space_id(&current_path) {
                    view! {
                        <SpaceDetailView
                            space_id=space_id
                            link=link
                            overview=overview
                            busy_accept=busy_accept
                            on_accept=on_accept
                            on_open_proof=on_open_proof
                            on_refresh=on_refresh
                        />
                    }.into_any()
                } else {
                    view! {
                        <SpacesListView
                            is_admin=is_admin
                            link=link
                            overview=overview
                            busy_toggle=busy_toggle
                            on_toggle_facts=on_toggle_facts
                            on_refresh=on_refresh
                        />
                    }.into_any()
                }
            }}
        </div>
    }
}

#[component]
fn SpacesListView(
    is_admin: bool,
    link: RwSignal<Option<AgentLinkInfo>>,
    overview: RwSignal<Option<AgentOverviewInfo>>,
    busy_toggle: RwSignal<HashSet<String>>,
    on_toggle_facts: Callback<(String, bool)>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let nav = use_context::<Navigate>();

    view! {
        <div>
            {move || {
                let Some(link_view) = link.get() else {
                    return view! { <p class="jds-load" role="status">"Loading spaces"</p> }.into_any();
                };
                if !link_view.linked {
                    if is_admin || link_view.is_admin || link_view.can_link {
                        return ().into_any();
                    }
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"No spaces yet"</div>
                            <div class="jds-empty__sub">"An administrator can link herdr here."</div>
                        </div>
                    }.into_any();
                }
                if !link_view.is_linked_account {
                    let who = link_view
                        .linked_account_name
                        .unwrap_or_else(|| "another account".into());
                    return view! {
                        <div class="jds-empty jds-empty--page" data-other-account-notice="true">
                            <div class="jds-empty__title">"Agents belongs to another account"</div>
                            <div class="jds-empty__sub">{format!("{who} linked herdr on this server.")}</div>
                        </div>
                    }.into_any();
                }
                let Some(ov) = overview.get() else {
                    return view! { <p class="jds-load" role="status">"Loading spaces"</p> }.into_any();
                };
                if ov.spaces.is_empty() {
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"No spaces yet"</div>
                            <div class="jds-empty__sub">"Spaces from herdr show here."</div>
                        </div>
                    }.into_any();
                }

                let reachable = ov.reachable;
                let can_write = is_talk(&ov.level);
                let machines = ov.machines.clone();
                let tasks = ov.tasks.clone();

                view! {
                    <section class="jds-setting-section" data-spaces-list="true">
                        <div class="jds-setting-section__head">
                            <h2 class="jds-setting-section__title">"Spaces"</h2>
                            {(!can_write).then(|| view! {
                                <div class="agents-actions">
                                    <span class="jds-badge jds-badge--neutral" data-agent-look-only="true">"Look only"</span>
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
                            })}
                        </div>
                        {(!reachable).then(|| view! {
                            <p class="jds-note jds-note--practical agents-note" role="status">
                                "herdr is not reachable. Showing saved spaces."
                            </p>
                        })}
                        <ul class="jds-rows agents-spaces">
                            {ov.spaces.into_iter().map(|space| {
                                let sid = space.id.clone();
                                let sname = space.name.clone();
                                let href = format!("/agents/space/{}", encode_segment(&sid));
                                let nav_to = href.clone();
                                let open_count = tasks
                                    .iter()
                                    .filter(|t| t.space == sid && t.status != "done")
                                    .count();
                                let machine_label = space.machine.as_deref().map(|mid| {
                                    machines
                                        .iter()
                                        .find(|m| m.id == mid)
                                        .map(|m| m.label.clone())
                                        .unwrap_or_else(|| mid.to_string())
                                });
                                let (coord_cls, coord_label) = if !reachable {
                                    ("jds-indicator--task-waiting", "herdr unreachable")
                                } else if space.coordinator_running {
                                    ("jds-indicator--task-working", "Coordinator running")
                                } else if space.coordinator.is_some() {
                                    ("jds-indicator--task-waiting", "Coordinator idle")
                                } else {
                                    ("jds-indicator--task-waiting", "No coordinator")
                                };
                                let learn = space.learn_facts;
                                let toggle_sid = sid.clone();
                                let toggle_sid_busy = sid.clone();
                                let switch_label = format!("Learn facts from {}", sname);
                                view! {
                                    <li data-space-id=sid.clone()>
                                        <div class="jds-rows__main">
                                            <a
                                                href=href
                                                class="jds-rows__title agents-space-row__title"
                                                on:click=move |ev: ev::MouseEvent| {
                                                    if ev.ctrl_key() || ev.meta_key() || ev.shift_key() {
                                                        return;
                                                    }
                                                    ev.prevent_default();
                                                    if let Some(n) = nav {
                                                        n.0.run(nav_to.clone());
                                                    }
                                                }
                                            >
                                                {sname.clone()}
                                            </a>
                                            <span class="jds-rows__detail">
                                                {[space.folder, machine_label]
                                                    .into_iter()
                                                    .flatten()
                                                    .collect::<Vec<_>>()
                                                    .join(" · ")}
                                            </span>
                                        </div>
                                        <span class=format!("jds-indicator {coord_cls}")>
                                            <span class="jds-indicator__dot" aria-hidden="true"></span>
                                            {coord_label}
                                        </span>
                                        <span class="agents-spaces__count">
                                            {if !reachable {
                                                String::new()
                                            } else if open_count == 0 {
                                                "No open tasks".to_string()
                                            } else if open_count == 1 {
                                                "1 open task".to_string()
                                            } else {
                                                format!("{open_count} open tasks")
                                            }}
                                        </span>
                                        {can_write.then(|| view! {
                                            <label class="jds-switch">
                                                <span class="jds-switch__label">"Learn facts"</span>
                                                <input
                                                    type="checkbox"
                                                    role="switch"
                                                    aria-label=switch_label
                                                    data-learn-facts=sid.clone()
                                                    prop:checked=learn
                                                    disabled=move || busy_toggle.with(|s| s.contains(&toggle_sid_busy))
                                                    on:change=move |ev: ev::Event| {
                                                        let checked = event_target_checked(&ev);
                                                        on_toggle_facts.run((toggle_sid.clone(), checked));
                                                    }
                                                />
                                                <span class="jds-switch__track">
                                                    <span class="jds-switch__thumb"></span>
                                                </span>
                                            </label>
                                        })}
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    </section>
                }.into_any()
            }}

            {move || {
                let admin_effective =
                    is_admin || link.get().is_some_and(|l| l.is_admin || l.can_link);
                let other_owner = link.get().is_some_and(|l| l.linked && !l.is_linked_account);
                (admin_effective && !other_owner).then(|| view! {
                    <MoveFromHerdrCard
                        is_admin=true
                        link=link
                        overview=overview
                        on_refresh=on_refresh
                    />
                })
            }}
        </div>
    }
}

#[component]
fn SpaceDetailView(
    space_id: String,
    link: RwSignal<Option<AgentLinkInfo>>,
    overview: RwSignal<Option<AgentOverviewInfo>>,
    busy_accept: RwSignal<HashSet<String>>,
    on_accept: Callback<String>,
    on_open_proof: Callback<String>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let nav = use_context::<Navigate>();
    let open_chat = use_context::<OpenAgentChat>();
    let tab = RwSignal::new(SpaceTab::Tasks);
    let new_task_modal = RwSignal::new(None::<OpenNewTaskState>);
    let detail_modal = RwSignal::new(None::<OpenTaskDetailState>);
    let send_back_target = RwSignal::new(None::<AgentTaskInfo>);
    let delete_art_confirm = RwSignal::new(None::<AgentArtifactInfo>);
    let delete_art_busy = RwSignal::new(false);
    let delete_art_uncertain = RwSignal::new(HashSet::<String>::new());
    let delete_art_error = RwSignal::new(None::<String>);

    let run_delete_artifact = move |art: AgentArtifactInfo, confirmed: bool| {
        if delete_art_busy.get_untracked()
            || delete_art_uncertain.with_untracked(|s| s.contains(&art.id))
        {
            return;
        }
        delete_art_error.set(None);
        delete_art_busy.set(true);
        let id = art.id.clone();
        spawn_local(async move {
            match delete_artifact(&id, confirmed).await {
                DeleteOutcome::Deleted => {
                    let _ = delete_art_confirm.try_set(None);
                    let _ = on_refresh.try_run(());
                }
                DeleteOutcome::ConfirmFirst => {
                    let _ = delete_art_confirm.try_set(Some(art));
                }
                DeleteOutcome::Error(err) => {
                    if err.uncertain {
                        let _ = delete_art_uncertain.try_update(|s| {
                            s.insert(id.clone());
                        });
                        let _ = on_refresh.try_run(());
                    }
                    let _ = delete_art_error.try_set(Some(err.message));
                }
            }
            let _ = delete_art_busy.try_set(false);
        });
    };
    let autopilot_error = RwSignal::new(None::<String>);
    let autopilot_pending = RwSignal::new(None::<bool>);
    let can_view_dialogs =
        Memo::new(move |_| link.get().is_some_and(|l| l.linked && l.is_linked_account));
    let sid_signal = StoredValue::new(space_id);

    // Made here so a board refresh does not drop it while a change is pending.
    let on_autopilot_done = Callback::new(move |saved: Option<bool>| {
        if let Some(on) = saved {
            overview.update(|maybe_ov| {
                let id = sid_signal.get_value();
                if let Some(space) = maybe_ov
                    .as_mut()
                    .and_then(|ov| ov.spaces.iter_mut().find(|s| s.id == id))
                {
                    space.autopilot = on;
                }
            });
        }
        on_refresh.run(());
    });

    view! {
        <div data-space-detail=sid_signal.get_value()>
            <div class="agents-breadcrumb">
                <a
                    href="/agents"
                    class="agents-back"
                    on:click=move |ev: ev::MouseEvent| {
                        if ev.ctrl_key() || ev.meta_key() || ev.shift_key() {
                            return;
                        }
                        ev.prevent_default();
                        if let Some(n) = nav {
                            n.0.run("/agents".to_string());
                        }
                    }
                >
                    <Icon svg=icons::ARROW_LEFT name="arrow-left" size=15 />
                    "All spaces"
                </a>
            </div>

            {move || {
                let Some(link_view) = link.get() else {
                    return view! { <p class="jds-load" role="status">"Loading space"</p> }.into_any();
                };
                if !link_view.linked || !link_view.is_linked_account {
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"Space unavailable"</div>
                            <div class="jds-empty__sub">
                                "Only the linked account can view this space."
                            </div>
                        </div>
                    }.into_any();
                }
                let Some(ov) = overview.get() else {
                    return view! { <p class="jds-load" role="status">"Loading space"</p> }.into_any();
                };
                let target_id = sid_signal.get_value();
                let Some(space) = ov.spaces.iter().find(|s| s.id == target_id).cloned() else {
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"Space not found"</div>
                            <div class="jds-empty__sub">"It may have been removed from herdr."</div>
                        </div>
                    }.into_any();
                };

                let is_linked_owner = link_view.is_linked_account;
                let device_talk = is_talk(&ov.level);
                let can_write = is_linked_owner && device_talk;
                let space_tasks: Vec<AgentTaskInfo> = ov
                    .tasks
                    .iter()
                    .filter(|t| t.space == space.id)
                    .cloned()
                    .collect();
                let open_tasks_count = space_tasks.iter().filter(|t| t.status != "done").count();
                let space_artifacts: Vec<AgentArtifactInfo> = ov
                    .artifacts
                    .iter()
                    .filter(|a| a.space == space.id)
                    .cloned()
                    .collect();
                let chat_count = usize::from(space.coordinator.is_some())
                    + space_tasks.iter().filter(|t| t.chat.is_some()).count();

                let machine_label = space.machine.as_deref().map(|mid| {
                    ov.machines
                        .iter()
                        .find(|m| m.id == mid)
                        .map(|m| m.label.clone())
                        .unwrap_or_else(|| mid.to_string())
                });
                let (coord_cls, coord_label) = if !ov.reachable {
                    ("jds-indicator--task-waiting", "herdr unreachable")
                } else if space.coordinator_running {
                    ("jds-indicator--task-working", "Coordinator running")
                } else if space.coordinator.is_some() {
                    ("jds-indicator--task-waiting", "Coordinator idle")
                } else {
                    ("jds-indicator--task-waiting", "No coordinator")
                };

                let coord_btn_key = space.coordinator.clone();
                let coord_btn_space = space.name.clone();
                let space_id_for_new_task = space.id.clone();
                let space_name_for_tabs = space.name.clone();
                let space_name_for_new_task = space.name.clone();
                let space_name_for_detail = space.name.clone();
                let space_coord_for_chats = space.coordinator.clone();
                let space_coord_for_new_task = space.coordinator.clone();
                let space_coord_for_detail = space.coordinator.clone();
                let reachable = ov.reachable;

                let on_open_detail = Callback::new(move |tref: String| {
                    send_back_target.set(None);
                    detail_modal.set(Some(OpenTaskDetailState {
                        task_ref: tref,
                        space_name: space_name_for_detail.clone(),
                        coordinator_key: space_coord_for_detail.clone(),
                    }));
                });
                let on_open_send_back = Callback::new(move |task: AgentTaskInfo| {
                    detail_modal.set(None);
                    send_back_target.set(Some(task));
                });

                view! {
                    <div>
                        <header class="agents-page__head">
                            <div>
                                <h1 class="agents-page__title">{space.name.clone()}</h1>
                                <div class="agents-page__meta">
                                    {space.folder.clone().map(|f| view! {
                                        <span>{f}</span>
                                    })}
                                    {machine_label.map(|m| view! {
                                        <span>{m}</span>
                                    })}
                                    <span class=format!("jds-indicator {coord_cls}")>
                                        <span class="jds-indicator__dot" aria-hidden="true"></span>
                                        {coord_label}
                                    </span>
                                    {(!device_talk).then(|| view! {
                                        <span class="jds-badge jds-badge--neutral" data-agent-look-only="true">"Look only"</span>
                                    })}
                                </div>
                            </div>
                            <div class="agents-actions">
                                {(!device_talk).then(|| view! {
                                    <button
                                        type="button"
                                        class="jds-btn jds-btn--secondary"
                                        data-action="ask-to-approve"
                                        on:click=move |_| {
                                            if let Some(n) = nav {
                                                n.0.run("/settings/devices".to_string());
                                            }
                                        }
                                    >
                                        "Ask to approve"
                                    </button>
                                })}
                                {(can_write && reachable).then(|| view! {
                                    <AutopilotSwitch
                                        space_id=space.id.clone()
                                        checked=space.autopilot
                                        pending=autopilot_pending
                                        error=autopilot_error
                                        on_done=on_autopilot_done
                                    />
                                })}
                                {coord_btn_key.map(|ckey| view! {
                                    <button
                                        type="button"
                                        class="jds-btn jds-btn--secondary"
                                        data-action="open-coordinator-chat"
                                        on:click=move |_| {
                                            if let Some(opener) = open_chat {
                                                opener.0.run(ActiveAgentChat {
                                                    key: ckey.clone(),
                                                    title: "Coordinator".to_string(),
                                                    space_name: coord_btn_space.clone(),
                                                    is_coordinator: true,
                                                });
                                            }
                                        }
                                    >
                                        <Icon svg=icons::MESSAGE_SQUARE name="message-square" size=15 />
                                        "Chat with coordinator"
                                    </button>
                                })}
                                {(can_write && reachable).then(|| {
                                    let sid = space_id_for_new_task.clone();
                                    let sname = space_name_for_new_task.clone();
                                    let coord = space_coord_for_new_task.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class="jds-btn jds-btn--primary"
                                            data-action="open-new-task"
                                            on:click=move |_| {
                                                new_task_modal.set(Some(OpenNewTaskState {
                                                    space_id: sid.clone(),
                                                    space_name: sname.clone(),
                                                    coordinator_key: coord.clone(),
                                                }));
                                            }
                                        >
                                            <Icon svg=icons::PLUS name="plus" size=15 />
                                            "New task"
                                        </button>
                                    }
                                })}
                            </div>
                        </header>
                        {move || autopilot_error.get().map(|msg| view! {
                            <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
                        })}

                        <div class="jds-tabs__root">
                            <nav class="jds-tabs__list" role="tablist" aria-label=space_name_for_tabs.clone()>
                                <button
                                    type="button"
                                    id="agents-tab-tasks"
                                    role="tab"
                                    class="jds-tabs__tab"
                                    data-tab="tasks"
                                    aria-controls="agents-panel-tasks"
                                    aria-selected=move || if tab.get() == SpaceTab::Tasks { "true" } else { "false" }
                                    on:click=move |_| tab.set(SpaceTab::Tasks)
                                >
                                    "Tasks"
                                    <span class="jds-tabs__count">{open_tasks_count}</span>
                                </button>
                                <button
                                    type="button"
                                    id="agents-tab-chats"
                                    role="tab"
                                    class="jds-tabs__tab"
                                    data-tab="chats"
                                    aria-controls="agents-panel-chats"
                                    aria-selected=move || if tab.get() == SpaceTab::Chats { "true" } else { "false" }
                                    on:click=move |_| tab.set(SpaceTab::Chats)
                                >
                                    "Chats"
                                    <span class="jds-tabs__count">{chat_count}</span>
                                </button>
                                <button
                                    type="button"
                                    id="agents-tab-artifacts"
                                    role="tab"
                                    class="jds-tabs__tab"
                                    data-tab="artifacts"
                                    aria-controls="agents-panel-artifacts"
                                    aria-selected=move || if tab.get() == SpaceTab::Artifacts { "true" } else { "false" }
                                    on:click=move |_| tab.set(SpaceTab::Artifacts)
                                >
                                    "Artifacts"
                                    <span class="jds-tabs__count">{space_artifacts.len()}</span>
                                </button>
                            </nav>

                            {move || match tab.get() {
                                SpaceTab::Tasks => {
                                    if !reachable {
                                        return view! {
                                            <div id="agents-panel-tasks" role="tabpanel" aria-labelledby="agents-tab-tasks" class="jds-tabs__panel">
                                                <p class="jds-note jds-note--practical agents-note" role="status">
                                                    "herdr is not reachable."
                                                </p>
                                            </div>
                                        }.into_any();
                                    }
                                    let cols = [
                                        ("needs", "Needs you"),
                                        ("ready", "Ready"),
                                        ("working", "Working"),
                                        ("up_next", "Up next"),
                                        ("done", "Done"),
                                    ];
                                    let sname_board = space_name_for_tabs.clone();
                                    view! {
                                        <div id="agents-panel-tasks" role="tabpanel" aria-labelledby="agents-tab-tasks" class="jds-tabs__panel">
                                            <div class="agents-board" data-task-board="true">
                                                {cols.into_iter().map(|(col_key, col_title)| {
                                                    let col_tasks: Vec<AgentTaskInfo> = space_tasks
                                                        .iter()
                                                        .filter(|t| board_column_for_status(&t.status) == col_key)
                                                        .cloned()
                                                        .collect();
                                                    let count = col_tasks.len();
                                                    let sname_col = sname_board.clone();
                                                    view! {
                                                        <section class="agents-board__col" class:agents-board__col--empty=count==0 data-board-col=col_key>
                                                            <h2 class="agents-board__col-title">
                                                                {col_title}
                                                                <span class="agents-board__count">{count}</span>
                                                            </h2>
                                                            {if col_tasks.is_empty() {
                                                                view! { <p class="agents-board__empty">"None"</p> }.into_any()
                                                            } else {
                                                                view! {
                                                                    <div class="agents-board__cards">
                                                                        {col_tasks.into_iter().map(|task| view! {
                                                                            <AgentBoardCard
                                                                                task=task
                                                                                space_name=sname_col.clone()
                                                                                is_linked_owner=is_linked_owner
                                                                                can_write=can_write
                                                                                busy_accept=busy_accept
                                                                                on_accept=on_accept
                                                                                on_open_detail=on_open_detail
                                                                                on_open_send_back=on_open_send_back
                                                                                on_open_proof=on_open_proof
                                                                            />
                                                                        }).collect_view()}
                                                                    </div>
                                                                }.into_any()
                                                            }}
                                                        </section>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        </div>
                                    }.into_any()
                                }
                                SpaceTab::Chats => {
                                    let coord_key = space_coord_for_chats.clone();
                                    let sname_chats = space_name_for_tabs.clone();
                                    let chat_tasks: Vec<AgentTaskInfo> = space_tasks
                                        .iter()
                                        .filter(|t| t.chat.is_some())
                                        .cloned()
                                        .collect();
                                    if coord_key.is_none() && chat_tasks.is_empty() {
                                        return view! {
                                            <div id="agents-panel-chats" role="tabpanel" aria-labelledby="agents-tab-chats" class="jds-tabs__panel">
                                                <div class="jds-empty">
                                                    <div class="jds-empty__title">"No chats"</div>
                                                </div>
                                            </div>
                                        }.into_any();
                                    }
                                    view! {
                                        <div id="agents-panel-chats" role="tabpanel" aria-labelledby="agents-tab-chats" class="jds-tabs__panel">
                                            <ul class="jds-rows jds-rows--inline" data-space-chats="true">
                                                {coord_key.map(|ckey| {
                                                    let sname = sname_chats.clone();
                                                    view! {
                                                        <li>
                                                            <div class="jds-rows__main">
                                                                <span class="jds-rows__title">"Coordinator"</span>
                                                                <span class="jds-rows__detail">{coord_label}</span>
                                                            </div>
                                                            <button
                                                                type="button"
                                                                class="jds-btn jds-btn--secondary jds-btn--sm"
                                                                on:click=move |_| {
                                                                    if let Some(opener) = open_chat {
                                                                        opener.0.run(ActiveAgentChat {
                                                                            key: ckey.clone(),
                                                                            title: "Coordinator".to_string(),
                                                                            space_name: sname.clone(),
                                                                            is_coordinator: true,
                                                                        });
                                                                    }
                                                                }
                                                            >
                                                                "Open chat"
                                                            </button>
                                                        </li>
                                                    }
                                                })}
                                                {chat_tasks.into_iter().map(|t| {
                                                    let ckey = t.chat.clone().unwrap_or_default();
                                                    let (dot_cls, status_label) = task_status_meta(&t.status);
                                                    let tref = t.reference.clone();
                                                    let sname = sname_chats.clone();
                                                    view! {
                                                        <li>
                                                            <div class="jds-rows__main">
                                                                <span class="jds-rows__title">{format!("{} · {}", t.reference, t.title)}</span>
                                                                <span class=format!("jds-indicator {dot_cls}")>
                                                                    <span class="jds-indicator__dot" aria-hidden="true"></span>
                                                                    {status_label}
                                                                </span>
                                                            </div>
                                                            <button
                                                                type="button"
                                                                class="jds-btn jds-btn--secondary jds-btn--sm"
                                                                on:click=move |_| {
                                                                    if let Some(opener) = open_chat {
                                                                        opener.0.run(ActiveAgentChat {
                                                                            key: ckey.clone(),
                                                                            title: tref.clone(),
                                                                            space_name: sname.clone(),
                                                                            is_coordinator: false,
                                                                        });
                                                                    }
                                                                }
                                                            >
                                                                "Open chat"
                                                            </button>
                                                        </li>
                                                    }
                                                }).collect_view()}
                                            </ul>
                                        </div>
                                    }.into_any()
                                }
                                SpaceTab::Artifacts => {
                                    if space_artifacts.is_empty() {
                                        return view! {
                                            <div id="agents-panel-artifacts" role="tabpanel" aria-labelledby="agents-tab-artifacts" class="jds-tabs__panel">
                                                <div class="jds-empty">
                                                    <div class="jds-empty__title">"No artifacts"</div>
                                                </div>
                                            </div>
                                        }.into_any();
                                    }
                                    view! {
                                        <div id="agents-panel-artifacts" role="tabpanel" aria-labelledby="agents-tab-artifacts" class="jds-tabs__panel">
                                            {move || (delete_art_confirm.get().is_none()).then(|| delete_art_error.get().map(|msg| view! {
                                                <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
                                            }))}
                                            <ul class="jds-rows jds-rows--inline" data-space-artifacts="true">
                                                {space_artifacts.iter().map(|art| {
                                                    let when = format_timestamp(art.at);
                                                    let href = artifact_page_path(&art.space, &art.id, None);
                                                    let to = href.clone();
                                                    let art_for_del = art.clone();
                                                    view! {
                                                        <li data-artifact-id=art.id.clone()>
                                                            <div class="jds-rows__main">
                                                                <a
                                                                    class="jds-rows__title agents-space-row__title"
                                                                    href=href
                                                                    on:click=move |ev: ev::MouseEvent| {
                                                                        if ev.ctrl_key() || ev.meta_key() || ev.shift_key() {
                                                                            return;
                                                                        }
                                                                        ev.prevent_default();
                                                                        if let Some(n) = nav {
                                                                            n.0.run(to.clone());
                                                                        }
                                                                    }
                                                                >
                                                                    {art.title.clone()}
                                                                </a>
                                                                <span class="jds-rows__detail">
                                                                    {match (art.by.is_empty(), when) {
                                                                        (false, Some(ts)) => format!("{} · {}", art.by, ts),
                                                                        (false, None) => art.by.clone(),
                                                                        (true, Some(ts)) => ts,
                                                                        (true, None) => String::new(),
                                                                    }}
                                                                </span>
                                                            </div>
                                                            {can_write.then(|| {
                                                                let id_for_dis = art.id.clone();
                                                                view! {
                                                                    <div class="jds-rows__actions">
                                                                        <button
                                                                            type="button"
                                                                            class="jds-btn jds-btn--quiet jds-btn--sm"
                                                                            data-action="delete-artifact"
                                                                            disabled=move || {
                                                                                delete_art_busy.get()
                                                                                    || delete_art_uncertain
                                                                                        .with(|s| s.contains(&id_for_dis))
                                                                            }
                                                                            on:click=move |_| run_delete_artifact(art_for_del.clone(), false)
                                                                        >
                                                                            "Delete"
                                                                        </button>
                                                                    </div>
                                                                }
                                                            })}
                                                        </li>
                                                    }
                                                }).collect_view()}
                                            </ul>
                                        </div>
                                    }.into_any()
                                }
                            }}
                        </div>
                    </div>
                }.into_any()
            }}

            {move || {
                if !can_view_dialogs.get() {
                    return None;
                }
                new_task_modal.get().map(|st| view! {
                    <NewTaskDialog
                        space_id=st.space_id
                        space_name=st.space_name
                        coordinator_key=st.coordinator_key
                        on_close=Callback::new(move |_| new_task_modal.set(None))
                        on_created=Callback::new(move |_| {
                            new_task_modal.set(None);
                            on_refresh.run(());
                        })
                        on_refresh=on_refresh
                    />
                })
            }}

            {move || {
                let is_owner = can_view_dialogs.get();
                if !is_owner {
                    return None;
                }
                let can_write = overview
                    .with(|ov| ov.as_ref().is_some_and(|o| is_talk(&o.level)));
                detail_modal.get().map(|st| {
                    let lookup_ref = st.task_ref.clone();
                    let live_task = Signal::derive(move || {
                        overview.get().and_then(|ov| {
                            ov.tasks.into_iter().find(|t| t.reference == lookup_ref)
                        })
                    });
                    view! {
                        <TaskDetailDialog
                            task_ref=st.task_ref
                            space_name=st.space_name
                            coordinator_key=st.coordinator_key
                            can_write=can_write
                            overview_task=live_task
                            busy_accept=busy_accept
                            on_accept=on_accept
                            on_close=Callback::new(move |_| detail_modal.set(None))
                            on_refresh=on_refresh
                        />
                    }
                })
            }}

            {move || {
                if !can_view_dialogs.get() {
                    return None;
                }
                send_back_target.get().map(|task| view! {
                    <SendBackDialog
                        task=task
                        on_close=Callback::new(move |_| send_back_target.set(None))
                        on_sent_back=Callback::new(move |_| {
                            send_back_target.set(None);
                            on_refresh.run(());
                        })
                        on_refresh=on_refresh
                    />
                })
            }}
            {move || {
                if !can_view_dialogs.get() {
                    return None;
                }
                delete_art_confirm.get().map(|art| {
                    let confirmed_art = art.clone();
                    let unc_id = art.id.clone();
                    let close_id = art.id.clone();
                    view! {
                        <DeleteArtifactDialog
                            artifact=art
                            busy=delete_art_busy
                            uncertain=Signal::derive(move || {
                                delete_art_uncertain.with(|s| s.contains(&unc_id))
                            })
                            error=delete_art_error
                            on_confirm=Callback::new(move |_| run_delete_artifact(confirmed_art.clone(), true))
                            on_close=Callback::new(move |_| {
                                delete_art_confirm.set(None);
                                if !delete_art_uncertain.with_untracked(|s| s.contains(&close_id)) {
                                    delete_art_error.set(None);
                                }
                            })
                        />
                    }
                })
            }}
        </div>
    }
}

fn schedule_page_poll(
    link: RwSignal<Option<AgentLinkInfo>>,
    overview: RwSignal<Option<AgentOverviewInfo>>,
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
                if let Ok(link_view) = api::get_json::<AgentLinkInfo>("/api/agents/link").await {
                    let is_owner = link_view.linked && link_view.is_linked_account;
                    link.set(Some(link_view));
                    if is_owner {
                        if let Ok(ov) =
                            api::get_json::<AgentOverviewInfo>("/api/agents/overview").await
                        {
                            overview.set(Some(ov));
                        }
                    } else {
                        overview.set(None);
                    }
                }
                if poll_gen.try_get_value() == Some(generation) {
                    schedule_page_poll(link, overview, poll_gen, generation);
                }
            });
        },
        PAGE_REFRESH,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_space_id_from_agents_path() {
        assert_eq!(parse_space_id("/agents"), None);
        assert_eq!(parse_space_id("/agents/"), None);
        assert_eq!(parse_space_id("/agents/space/"), None);
        assert_eq!(
            parse_space_id("/agents/space/jarv1s"),
            Some("jarv1s".to_string())
        );
        assert_eq!(
            parse_space_id("/agents/space/my-space/tasks"),
            Some("my-space".to_string())
        );
        assert_eq!(
            parse_space_id("/agents/space/my-space?chat=p%3Amy-space"),
            Some("my-space".to_string())
        );
    }

    #[test]
    fn parses_chat_query_param_and_resolves_coordinator_or_task_chat() {
        assert_eq!(parse_chat_query_param("/agents"), None);
        assert_eq!(
            parse_chat_query_param("?chat=p%3Amy%20space%2F1"),
            Some("p:my space/1".to_string())
        );
        assert_eq!(
            parse_chat_query_param("/agents/space/alpha?foo=1&chat=t%3AJS-758"),
            Some("t:JS-758".to_string())
        );

        let ov = AgentOverviewInfo {
            reachable: true,
            level: "talk".into(),
            machines: vec![],
            spaces: vec![AgentSpaceInfo {
                id: "alpha".into(),
                name: "Alpha".into(),
                machine: None,
                coordinator: Some("p:alpha".into()),
                folder: None,
                coordinator_running: true,
                learn_facts: false,
                autopilot: false,
            }],
            tasks: vec![AgentTaskInfo {
                reference: "AL-1".into(),
                title: "Ship search".into(),
                space: "alpha".into(),
                status: "ready".into(),
                status_line: None,
                progress: None,
                needs: None,
                chat: Some("t:AL-1".into()),
                updated_at: None,
                done_at: None,
                agent_running: true,
                summary: None,
            }],
            artifacts: vec![],
        };
        let coord = resolve_active_agent_chat(&ov, "p:alpha");
        assert!(coord.is_coordinator);
        assert_eq!(coord.title, "Alpha coordinator");
        assert_eq!(coord.space_name, "Alpha");

        let task = resolve_active_agent_chat(&ov, "t:AL-1");
        assert!(!task.is_coordinator);
        assert_eq!(task.title, "AL-1 Ship search");
        assert_eq!(task.space_name, "Alpha");
    }

    #[test]
    fn accept_and_send_back_are_only_offered_for_ready_tasks_to_linked_owner() {
        assert!(can_accept_task("ready", true));
        assert!(can_send_back_task("ready", true));
        assert!(!can_accept_task("ready", false));
        assert!(!can_send_back_task("ready", false));
        for status in [
            "working", "needs", "merging", "todo", "queued", "hold", "done",
        ] {
            assert!(
                !can_accept_task(status, true),
                "unexpected accept for {status}"
            );
            assert!(
                !can_send_back_task(status, true),
                "unexpected send_back for {status}"
            );
        }
    }

    #[test]
    fn ask_to_start_requires_todo_linked_owner_and_coordinator() {
        assert!(can_ask_to_start_task("todo", true, true));
        assert!(!can_ask_to_start_task("todo", false, true));
        assert!(!can_ask_to_start_task("todo", true, false));
        assert!(!can_ask_to_start_task("working", true, true));
        assert_eq!(ask_to_start_sentence("GP-18"), "Start task GP-18.");
    }

    #[test]
    fn maps_statuses_to_board_columns() {
        assert_eq!(board_column_for_status("needs"), "needs");
        assert_eq!(board_column_for_status("ready"), "ready");
        assert_eq!(board_column_for_status("merging"), "ready");
        assert_eq!(board_column_for_status("working"), "working");
        assert_eq!(board_column_for_status("todo"), "up_next");
        assert_eq!(board_column_for_status("queued"), "up_next");
        assert_eq!(board_column_for_status("hold"), "up_next");
        assert_eq!(board_column_for_status("done"), "done");
    }
}
