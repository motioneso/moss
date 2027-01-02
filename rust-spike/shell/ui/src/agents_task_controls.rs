//! Task controls, stop and autopilot (Daily work Phase 6):
//! - `TaskControls` inside `TaskDetailDialog`
//! - `AutopilotSwitch` on the space page
//! - `stop_agent` for the dialog and the agent chat
//!
//! The server owns every rule. These helpers only decide what to offer, and a refusal is shown
//! as the server wrote it, with the typed text kept.

use gloo_net::http::{Request, RequestBuilder};
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use moss_module_ui::{Field, FormLabel, Switch};
use serde_json::{json, Value};

use crate::agents_pages::{encode_segment, AgentTaskInfo, AgentWriteError};

async fn write(builder: RequestBuilder, body: Value) -> Result<(), AgentWriteError> {
    let response = builder
        .json(&body)
        .map_err(|e| AgentWriteError {
            message: crate::api::unreachable(e),
            uncertain: false,
            approval_required: false,
        })?
        .send()
        .await
        .map_err(|_| AgentWriteError {
            message: "Could not reach Moss. Check before you try again.".to_string(),
            uncertain: true,
            approval_required: false,
        })?;
    let status = response.status();
    if (200..=299).contains(&status) {
        return Ok(());
    }
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    let approval_required =
        status == 403 && body["code"].as_str() == Some("device_approval_required");
    let message = body["error"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("That didn't work ({status})"));
    Err(AgentWriteError {
        message,
        uncertain: status == 504,
        approval_required,
    })
}

async fn change_task(task_ref: &str, body: Value) -> Result<(), AgentWriteError> {
    let url = format!("/api/agents/tasks/{}/change", encode_segment(task_ref));
    write(Request::post(&url), body).await
}

pub async fn stop_agent(chat_key: &str) -> Result<(), AgentWriteError> {
    let url = format!("/api/agents/chats/{}/stop", encode_segment(chat_key));
    write(Request::post(&url), json!({})).await
}

async fn set_autopilot(space_id: &str, on: bool) -> Result<(), AgentWriteError> {
    let url = format!("/api/agents/spaces/{}/autopilot", encode_segment(space_id));
    write(Request::put(&url), json!({ "on": on })).await
}

pub enum DeleteOutcome {
    Deleted,
    ConfirmFirst,
    Error(AgentWriteError),
}

async fn delete_request(url: &str, confirmed: bool) -> DeleteOutcome {
    let body = if confirmed {
        json!({ "confirmed": true })
    } else {
        json!({})
    };
    let req = match Request::delete(url).json(&body) {
        Ok(r) => r,
        Err(e) => {
            return DeleteOutcome::Error(AgentWriteError {
                message: crate::api::unreachable(e),
                uncertain: false,
                approval_required: false,
            });
        }
    };
    let response = match req.send().await {
        Ok(r) => r,
        Err(_) => {
            return DeleteOutcome::Error(AgentWriteError {
                message: "Moss doesn't know if this worked".to_string(),
                uncertain: true,
                approval_required: false,
            });
        }
    };
    let status = response.status();
    if (200..=299).contains(&status) {
        return DeleteOutcome::Deleted;
    }
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    if status == 409 && body["code"].as_str() == Some("confirm_first") {
        return DeleteOutcome::ConfirmFirst;
    }
    let approval_required =
        status == 403 && body["code"].as_str() == Some("device_approval_required");
    let message = body["error"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("That didn't work ({status})"));
    DeleteOutcome::Error(AgentWriteError {
        message,
        uncertain: status == 504,
        approval_required,
    })
}

pub async fn delete_task(task_ref: &str, confirmed: bool) -> DeleteOutcome {
    let url = format!("/api/agents/tasks/{}", encode_segment(task_ref));
    delete_request(&url, confirmed).await
}

pub async fn delete_artifact(id: &str, confirmed: bool) -> DeleteOutcome {
    let url = format!("/api/agents/artifacts/{}", encode_segment(id));
    delete_request(&url, confirmed).await
}

pub fn task_delete_prompt(title: &str, task_ref: &str) -> String {
    format!("Delete \"{title}\" ({task_ref})? This removes it from Herdr and cannot be undone.")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Stop,
    Resume,
    MoveFirst,
    MoveLast,
    Hold,
    Release,
    Edit,
    Note,
    Comment,
    Close,
    Delete,
}

impl Control {
    fn label(self) -> &'static str {
        match self {
            Control::Stop => "Stop",
            Control::Resume => "Resume",
            Control::MoveFirst => "Move to top",
            Control::MoveLast => "Move to bottom",
            Control::Hold => "Hold",
            Control::Release => "Release",
            Control::Edit => "Edit brief",
            Control::Note => "Add note",
            Control::Comment => "Comment",
            Control::Close => "Close task",
            Control::Delete => "Delete task",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Control::Stop => "stop",
            Control::Resume => "resume",
            Control::MoveFirst => "move-first",
            Control::MoveLast => "move-last",
            Control::Hold => "hold",
            Control::Release => "release",
            Control::Edit => "edit",
            Control::Note => "note",
            Control::Comment => "comment",
            Control::Close => "close",
            Control::Delete => "delete",
        }
    }
}

/// The controls a task offers in its current state.
pub fn task_controls(status: &str, held: bool, agent_running: bool) -> Vec<Control> {
    let held = held || status == "hold";
    let done = status == "done";
    let mut out = Vec::new();
    if status == "working" && agent_running {
        out.push(Control::Stop);
    }
    if !held
        && !agent_running
        && matches!(status, "working" | "needs" | "ready" | "merging" | "done")
    {
        out.push(Control::Resume);
    }
    if status == "todo" {
        out.extend([Control::MoveFirst, Control::MoveLast]);
    }
    if !done {
        out.push(if held {
            Control::Release
        } else {
            Control::Hold
        });
    }
    out.extend([Control::Edit, Control::Note]);
    if status == "ready" {
        out.push(Control::Comment);
    }
    if !done {
        out.push(Control::Close);
    }
    if status != "working" && !agent_running {
        out.push(Control::Delete);
    }
    out
}

/// The buttons that may sit beside More, most wanted first. Everything else goes under it.
const COMMON: [Control; 7] = [
    Control::Stop,
    Control::Release,
    Control::Comment,
    Control::Resume,
    Control::Hold,
    Control::Note,
    Control::Edit,
];
const SHOWN: usize = 3;

/// Splits a task's controls into the buttons on show and the ones under More.
/// `Control::Delete` always stays under More, even when few controls are offered.
pub fn split_controls(all: Vec<Control>) -> (Vec<Control>, Vec<Control>) {
    if all.len() <= SHOWN && !all.contains(&Control::Delete) {
        return (all, Vec::new());
    }
    let shown: Vec<Control> = COMMON
        .into_iter()
        .filter(|c| all.contains(c))
        .take(SHOWN)
        .collect();
    let more = all.into_iter().filter(|c| !shown.contains(c)).collect();
    (shown, more)
}

fn focus(element: Option<web_sys::Element>) {
    if let Some(element) = element.and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = element.focus();
    }
}

/// Moves through the open More list on the arrow, Home and End keys.
fn focus_menu_item(list: &web_sys::Element, key: &str) {
    let current = document()
        .active_element()
        .filter(|e| list.contains(Some(e)));
    focus(match key {
        "ArrowDown" => current
            .and_then(|e| e.next_element_sibling())
            .or_else(|| list.first_element_child()),
        "ArrowUp" => current
            .and_then(|e| e.previous_element_sibling())
            .or_else(|| list.last_element_child()),
        "Home" => list.first_element_child(),
        _ => list.last_element_child(),
    });
}

#[component]
pub fn TaskControls(
    task_ref: String,
    task: Memo<Option<AgentTaskInfo>>,
    /// `held` and `brief` come from the task detail, so nothing is offered until it loads.
    detail: Memo<Option<(bool, String)>>,
    on_changed: Callback<()>,
    on_deleted: Callback<()>,
) -> impl IntoView {
    let tref = StoredValue::new(task_ref);
    let open = RwSignal::new(None::<Control>);
    let text = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let uncertain = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let locked = move || busy.get() || uncertain.get();
    let more_open = RwSignal::new(false);
    let more_button = NodeRef::<leptos::html::Button>::new();
    let more_menu = NodeRef::<leptos::html::Div>::new();
    let more_list = NodeRef::<leptos::html::Div>::new();
    let open_at_end = StoredValue::new(false);
    // An opened list takes focus, as the shared menu does.
    Effect::new(move |_| {
        if let Some(list) = more_list.get() {
            focus(if open_at_end.get_value() {
                list.last_element_child()
            } else {
                list.first_element_child()
            });
        }
    });
    #[cfg(target_arch = "wasm32")]
    {
        let outside = window_event_listener(ev::pointerdown, move |ev| {
            let Some(menu) = more_menu.get_untracked() else {
                return;
            };
            let target = ev.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
            if !menu.contains(target.as_ref()) {
                more_open.set(false);
            }
        });
        on_cleanup(move || outside.remove());
    }
    let close_more = move || {
        more_open.set(false);
        if let Some(button) = more_button.get_untracked() {
            let _ = button.focus();
        }
    };

    let run_delete = move |confirmed: bool| {
        if busy.get_untracked() || uncertain.get_untracked() {
            return;
        }
        error.set(None);
        busy.set(true);
        let target = tref.get_value();
        spawn_local(async move {
            match delete_task(&target, confirmed).await {
                DeleteOutcome::Deleted => {
                    let _ = open.try_set(None);
                    let _ = on_deleted.try_run(());
                }
                DeleteOutcome::ConfirmFirst => {
                    let _ = open.try_set(Some(Control::Delete));
                }
                DeleteOutcome::Error(err) => {
                    if err.uncertain {
                        let _ = uncertain.try_set(true);
                        let _ = on_changed.try_run(());
                    }
                    let _ = error.try_set(Some(err.message));
                }
            }
            let _ = busy.try_set(false);
        });
    };

    let run = move |control: Control| {
        if control == Control::Delete {
            run_delete(true);
            return;
        }
        if busy.get_untracked() || uncertain.get_untracked() {
            return;
        }
        error.set(None);
        busy.set(true);
        let target = tref.get_value();
        let chat = task.get_untracked().and_then(|t| t.chat);
        let typed = text.get_untracked();
        spawn_local(async move {
            let result = match control {
                Control::Stop => stop_agent(chat.as_deref().unwrap_or_default()).await,
                Control::Resume => change_task(&target, json!({ "kind": "resume" })).await,
                Control::MoveFirst => {
                    change_task(&target, json!({ "kind": "move", "to": "first" })).await
                }
                Control::MoveLast => {
                    change_task(&target, json!({ "kind": "move", "to": "last" })).await
                }
                Control::Hold => change_task(&target, json!({ "kind": "hold" })).await,
                Control::Release => change_task(&target, json!({ "kind": "release" })).await,
                Control::Close => change_task(&target, json!({ "kind": "close" })).await,
                Control::Edit | Control::Note | Control::Comment => {
                    let body = json!({ "kind": control.action(), "text": typed });
                    change_task(&target, body).await
                }
                Control::Delete => unreachable!(),
            };
            match result {
                Ok(()) => {
                    let _ = open.try_set(None);
                    let _ = on_changed.try_run(());
                }
                Err(err) => {
                    if err.uncertain {
                        let _ = uncertain.try_set(true);
                        let _ = on_changed.try_run(());
                    }
                    let _ = error.try_set(Some(err.message));
                }
            }
            let _ = busy.try_set(false);
        });
    };

    let choose = move |control: Control| {
        error.set(None);
        match control {
            Control::Edit => {
                text.set(detail.get_untracked().map(|d| d.1).unwrap_or_default());
                open.set(Some(control));
            }
            Control::Note | Control::Comment => {
                text.set(String::new());
                open.set(Some(control));
            }
            Control::Close => open.set(Some(control)),
            Control::Delete => run_delete(false),
            _ => run(control),
        }
    };

    // A memo, so a board refresh that changes nothing leaves the buttons in place.
    let offered = Memo::new(move |_| {
        let held = detail.get()?.0;
        let t = task.get()?;
        Some(task_controls(&t.status, held, t.agent_running))
    });

    view! {
        {move || offered.get().map(|controls| {
            let (shown, more) = split_controls(controls);
            let item = move |control: Control, class: &'static str, role: Option<&'static str>| view! {
                <button
                    type="button"
                    class=class
                    role=role
                    tabindex=role.map(|_| "-1")
                    data-action=format!("task-{}", control.action())
                    disabled=locked
                    on:click=move |_| {
                        if role.is_some() {
                            close_more();
                        }
                        choose(control)
                    }
                >
                    {control.label()}
                </button>
            };
            let menu = (!more.is_empty()).then(|| view! {
                <div
                    node_ref=more_menu
                    class="jds-menu"
                    on:keydown=move |ev: ev::KeyboardEvent| {
                        let key = ev.key();
                        if !more_open.get_untracked() {
                            if matches!(key.as_str(), "ArrowDown" | "ArrowUp") {
                                ev.prevent_default();
                                open_at_end.set_value(key == "ArrowUp");
                                more_open.set(true);
                            }
                            return;
                        }
                        match key.as_str() {
                            // Escape closes the menu and leaves the task dialog open.
                            "Escape" => {
                                ev.prevent_default();
                                ev.stop_propagation();
                                close_more();
                            }
                            // Focus returns to More before Tab picks the next control.
                            "Tab" => close_more(),
                            "ArrowDown" | "ArrowUp" | "Home" | "End" => {
                                ev.prevent_default();
                                if let Some(list) = more_list.get_untracked() {
                                    focus_menu_item(&list, &key);
                                }
                            }
                            _ => {}
                        }
                    }
                >
                    <button
                        node_ref=more_button
                        type="button"
                        class="jds-btn jds-btn--secondary jds-btn--sm"
                        data-action="task-more"
                        aria-haspopup="menu"
                        aria-expanded=move || if more_open.get() { "true" } else { "false" }
                        disabled=locked
                        on:click=move |_| {
                            open_at_end.set_value(false);
                            more_open.update(|open| *open = !*open)
                        }
                    >
                        "More"
                    </button>
                    <Show when=move || more_open.get()>
                        <div node_ref=more_list class="jds-menu__list jds-menu__list--top" role="menu" aria-label="More controls">
                            {more.clone().into_iter().map(|c| item(c, "", Some("menuitem"))).collect_view()}
                        </div>
                    </Show>
                </div>
            });
            view! {
                <section class="agents-detail__section" data-task-controls="true">
                    <h3 class="agents-detail__heading">"Controls"</h3>
                    <div class="agents-detail__controls">
                        {shown.into_iter().map(|c| item(c, "jds-btn jds-btn--secondary jds-btn--sm", None)).collect_view()}
                        {menu}
                    </div>
                </section>
            }
        })}

        {move || open.get().map(|control| {
            if control == Control::Delete {
                let target_ref = tref.get_value();
                let title = task
                    .get()
                    .map(|t| t.title)
                    .unwrap_or_else(|| target_ref.clone());
                let prompt = task_delete_prompt(&title, &target_ref);
                return view! {
                    <div class="jds-inset" data-task-delete-confirm="true">
                        <p>{prompt}</p>
                        <div class="agents-sendback__actions">
                            <button
                                type="button"
                                class="jds-btn jds-btn--danger jds-btn--sm"
                                data-action="confirm-delete"
                                disabled=locked
                                on:click=move |_| run_delete(true)
                            >
                                "Delete task"
                            </button>
                            <button
                                type="button"
                                class="jds-btn jds-btn--quiet jds-btn--sm"
                                data-action="cancel-control"
                                disabled=move || busy.get()
                                on:click=move |_| open.set(None)
                            >
                                "Cancel"
                            </button>
                        </div>
                    </div>
                }.into_any();
            }
            if control == Control::Close {
                return view! {
                    <div class="jds-inset" data-task-close-confirm="true">
                        <p>"Close this task? It moves to Done."</p>
                        <div class="agents-sendback__actions">
                            <button
                                type="button"
                                class="jds-btn jds-btn--primary jds-btn--sm"
                                data-action="confirm-close"
                                disabled=locked
                                on:click=move |_| run(Control::Close)
                            >
                                "Close task"
                            </button>
                            <button
                                type="button"
                                class="jds-btn jds-btn--quiet jds-btn--sm"
                                data-action="cancel-control"
                                disabled=move || busy.get()
                                on:click=move |_| open.set(None)
                            >
                                "Cancel"
                            </button>
                        </div>
                    </div>
                }.into_any();
            }
            let (field, submit) = match control {
                Control::Edit => ("Brief", "Save brief"),
                Control::Note => ("Note", "Add note"),
                _ => ("Comment", "Send comment"),
            };
            // No `maxlength`: the browser would cut a long paste without saying so.
            view! {
                <div class="jds-inset" data-task-text-box=control.action()>
                    <form
                        class="jds-form"
                        on:submit=move |ev: ev::SubmitEvent| {
                            ev.prevent_default();
                            run(control);
                        }
                    >
                        <Field>
                            <FormLabel control_id="agents-detail-control-text">{field}</FormLabel>
                            <textarea
                                id="agents-detail-control-text"
                                class="jds-textarea"
                                rows="4"
                                data-input="task-control-text"
                                disabled=move || busy.get()
                                prop:value=move || text.get()
                                on:input=move |ev| {
                                    uncertain.set(false);
                                    text.set(event_target_value(&ev));
                                }
                            ></textarea>
                        </Field>
                        <div class="agents-sendback__actions">
                            <button
                                type="submit"
                                class="jds-btn jds-btn--primary jds-btn--sm"
                                data-action="confirm-control"
                                disabled=locked
                            >
                                {submit}
                            </button>
                            <button
                                type="button"
                                class="jds-btn jds-btn--quiet jds-btn--sm"
                                data-action="cancel-control"
                                disabled=move || busy.get()
                                on:click=move |_| open.set(None)
                            >
                                "Cancel"
                            </button>
                        </div>
                    </form>
                </div>
            }.into_any()
        })}

        {move || error.get().map(|msg| view! {
            <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
        })}
    }
}

/// `pending` and `error` live on the page, because a board refresh rebuilds this switch.
/// `on_done` gets the saved value, or `None` when the change failed.
#[component]
pub fn AutopilotSwitch(
    space_id: String,
    checked: bool,
    pending: RwSignal<Option<bool>>,
    error: RwSignal<Option<String>>,
    on_done: Callback<Option<bool>>,
) -> impl IntoView {
    let sid = StoredValue::new(space_id);

    view! {
        <span class="agents-autopilot" data-autopilot="true">
            <span>"Autopilot"</span>
            <Switch
                aria_label="Autopilot"
                checked=Signal::derive(move || pending.get().unwrap_or(checked))
                disabled=Signal::derive(move || pending.get().is_some())
                on_change=Callback::new(move |next: bool| {
                    error.set(None);
                    pending.set(Some(next));
                    let space = sid.get_value();
                    spawn_local(async move {
                        let saved = match set_autopilot(&space, next).await {
                            Ok(()) => Some(next),
                            Err(err) => {
                                let _ = error.try_set(Some(err.message));
                                None
                            }
                        };
                        let _ = on_done.try_run(saved);
                        let _ = pending.try_set(None);
                    });
                })
            />
        </span>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offers(status: &str, held: bool, control: Control) -> bool {
        task_controls(status, held, true).contains(&control)
    }

    const ALL: [&str; 8] = [
        "todo", "queued", "hold", "working", "needs", "ready", "merging", "done",
    ];

    #[test]
    fn comment_is_offered_on_ready_tasks_only() {
        for status in ALL {
            assert_eq!(
                offers(status, false, Control::Comment),
                status == "ready",
                "{status}"
            );
        }
    }

    #[test]
    fn reorder_is_offered_on_to_do_tasks_only() {
        for status in ALL {
            for control in [Control::MoveFirst, Control::MoveLast] {
                assert_eq!(offers(status, false, control), status == "todo", "{status}");
            }
        }
    }

    #[test]
    fn a_held_task_offers_release_and_no_resume() {
        let held = task_controls("working", true, false);
        assert!(held.contains(&Control::Release));
        assert!(!held.contains(&Control::Hold));
        assert!(!held.contains(&Control::Resume));
    }

    #[test]
    fn a_done_task_cannot_be_held_or_closed() {
        for control in [
            Control::Hold,
            Control::Release,
            Control::Close,
            Control::Stop,
        ] {
            assert!(!offers("done", false, control), "{control:?}");
        }
    }

    #[test]
    fn resume_needs_the_agent_to_have_ended() {
        for status in ["working", "needs", "ready", "merging", "done"] {
            assert!(!offers(status, false, Control::Resume), "{status}");
            assert!(
                task_controls(status, false, false).contains(&Control::Resume),
                "{status}"
            );
        }
    }

    #[test]
    fn more_holds_exactly_what_is_not_on_show() {
        for status in ALL {
            for (held, running) in [(false, false), (false, true), (true, false), (true, true)] {
                let all = task_controls(status, held, running);
                let (shown, more) = split_controls(all.clone());
                let case = format!("{status} held={held} running={running}");
                assert_eq!(shown.len() + more.len(), all.len(), "{case}");
                for control in &all {
                    assert!(shown.contains(control) != more.contains(control), "{case}");
                }
                assert!(shown.len() <= SHOWN, "{case}");
                assert!(!shown.contains(&Control::Delete), "{case}");
                assert_eq!(
                    more.is_empty(),
                    all.len() <= SHOWN && !all.contains(&Control::Delete),
                    "{case}"
                );
                if all.contains(&Control::Stop) {
                    assert!(shown.contains(&Control::Stop), "{case}");
                }
            }
        }
    }

    #[test]
    fn close_and_reorder_sit_under_more() {
        let (shown, more) = split_controls(task_controls("todo", false, false));
        assert_eq!(shown, [Control::Hold, Control::Note, Control::Edit]);
        assert_eq!(
            more,
            [
                Control::MoveFirst,
                Control::MoveLast,
                Control::Close,
                Control::Delete,
            ]
        );
    }

    #[test]
    fn delete_is_offered_only_when_not_working() {
        assert!(!task_controls("working", false, false).contains(&Control::Delete));
        assert!(!task_controls("working", false, true).contains(&Control::Delete));
        assert!(!task_controls("ready", false, true).contains(&Control::Delete));
        assert!(task_controls("todo", false, false).contains(&Control::Delete));
        assert!(task_controls("done", false, false).contains(&Control::Delete));
    }

    #[test]
    fn each_state_shows_its_common_buttons() {
        let shown = |status, running| split_controls(task_controls(status, false, running)).0;
        assert_eq!(
            shown("working", true),
            [Control::Stop, Control::Hold, Control::Note]
        );
        assert_eq!(
            shown("working", false),
            [Control::Resume, Control::Hold, Control::Note]
        );
        assert_eq!(
            shown("ready", false),
            [Control::Comment, Control::Resume, Control::Hold]
        );
    }

    #[test]
    fn stop_needs_a_working_agent() {
        assert!(offers("working", false, Control::Stop));
        assert!(!task_controls("working", false, false).contains(&Control::Stop));
        assert!(!offers("ready", false, Control::Stop));
    }
}
