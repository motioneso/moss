//! Task detail modal dialog on `/agents/space/<id>` (Daily work Phase 3).
//! Reads `GET /api/agents/tasks/{task_ref}` (`brief`, `held`, `notes`) and offers
//! deterministic actions (`Accept`, `Send back`, `Open chat`, or `Ask to start`).

use std::collections::HashSet;

use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{Button, ButtonVariant, Dialog, IconButton};

use crate::agents_drawer::{task_status_meta, ActiveAgentChat};
use crate::agents_pages::{
    ask_to_start_sentence, can_accept_task, can_ask_to_start_task, can_send_back_task,
    fetch_task_detail, format_timestamp, send_coordinator_message, AgentTaskDetailInfo,
    AgentTaskInfo,
};
use crate::agents_send_back::SendBackBox;
use crate::agents_task_controls::TaskControls;
use crate::frame::{Icon, OpenAgentChat};
use crate::icons;

pub fn punctuate_retry_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Task could not be loaded.".to_string()
    } else if trimmed.ends_with(['.', '!', '?']) {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.")
    }
}

#[component]
pub fn TaskDetailDialog(
    task_ref: String,
    space_name: String,
    coordinator_key: Option<String>,
    can_write: bool,
    overview_task: Signal<Option<AgentTaskInfo>>,
    busy_accept: RwSignal<HashSet<String>>,
    on_accept: Callback<String>,
    on_close: Callback<()>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let open_chat = use_context::<OpenAgentChat>();
    let detail = RwSignal::new(None::<Result<AgentTaskDetailInfo, String>>);
    let reload_tick = RwSignal::new(0u64);
    let show_send_back = RwSignal::new(false);
    let asking_start = RwSignal::new(false);
    let uncertain_start_locked = RwSignal::new(false);
    let start_feedback = RwSignal::new(None::<Result<String, String>>);

    let tref = StoredValue::new(task_ref.clone());
    let sname = StoredValue::new(space_name);
    let coord = StoredValue::new(coordinator_key);

    Effect::new(move |_| {
        let _ = reload_tick.get();
        let target = tref.get_value();
        detail.set(None);
        spawn_local(async move {
            let loaded = fetch_task_detail(&target).await;
            let _ = detail.try_set(Some(loaded));
        });
    });

    let active_task = Memo::new(move |_| {
        overview_task
            .get()
            .or_else(|| detail.get().and_then(|res| res.ok().map(|d| d.task)))
    });

    let held_and_brief =
        Memo::new(move |_| detail.get().and_then(|r| r.ok().map(|d| (d.held, d.brief))));

    view! {
        <Dialog
            title=format!("Task {}", task_ref)
            on_close=Callback::new(move |_| on_close.run(()))
        >
            <div class="jds-dialog__head" data-task-detail=tref.get_value()>
                <div class="jds-dialog__heading">
                    <h2 class="jds-dialog__title">
                        {move || {
                            active_task
                                .get()
                                .map(|t| t.title)
                                .unwrap_or_else(|| tref.get_value())
                        }}
                    </h2>
                    <IconButton
                        aria_label="Close task details"
                        on_click=Callback::new(move |_| on_close.run(()))
                    >
                        <Icon svg=icons::X name="x" size=18 />
                    </IconButton>
                </div>

                {move || {
                    let maybe_t = active_task.get();
                    let status = maybe_t
                        .as_ref()
                        .map(|t| t.status.as_str())
                        .unwrap_or("todo");
                    let (dot_cls, status_label) = task_status_meta(status);
                    let held = detail
                        .get()
                        .and_then(|r| r.ok().map(|d| d.held))
                        .unwrap_or(false);
                    let stamp = maybe_t.as_ref().and_then(|t| {
                        t.done_at
                            .and_then(|ts| format_timestamp(Some(ts)).map(|s| format!("Done {s}")))
                            .or_else(|| {
                                t.updated_at.and_then(|ts| {
                                    format_timestamp(Some(ts)).map(|s| format!("Updated {s}"))
                                })
                            })
                    });
                    view! {
                        <div class="agents-detail__meta">
                            <span class="agents-tcard__ref">{tref.get_value()}</span>
                            <span class=format!("jds-indicator {dot_cls}")>
                                <span class="jds-indicator__dot" aria-hidden="true"></span>
                                {status_label}
                            </span>
                            {(held && status != "hold").then(|| view! {
                                <span class="jds-badge jds-badge--neutral">"On hold"</span>
                            })}
                            {stamp.map(|s| view! { <span>{s}</span> })}
                        </div>
                    }
                }}
            </div>

            <div class="jds-dialog__body">
                <div class="agents-detail__body">
                    {move || {
                        let Some(t) = active_task.get() else {
                            return ().into_any();
                        };
                        let line = if t.status == "needs" {
                            t.needs.clone().or(t.status_line.clone())
                        } else {
                            t.status_line.clone()
                        };
                        let has_overview_block =
                            line.is_some() || t.progress.is_some() || t.summary.is_some();
                        if !has_overview_block {
                            return ().into_any();
                        }
                        view! {
                            <section class="agents-detail__section" data-task-status-summary="true">
                                {line.map(|l| view! { <p class="agents-tcard__line">{l}</p> })}
                                {t.progress.map(|pct| {
                                    let clamped = pct.min(100);
                                    let width = format!("{clamped}%");
                                    let aria = format!("{clamped}% done");
                                    view! {
                                        <div class="jds-progress" role="img" aria-label=aria>
                                            <div class="jds-progress__fill" style:width=width></div>
                                        </div>
                                    }
                                })}
                                {t.summary.map(|s| view! {
                                    <p class="agents-detail__brief">{s}</p>
                                })}
                            </section>
                        }.into_any()
                    }}

                    {move || match detail.get() {
                        None => view! {
                            <p class="jds-load" role="status">"Loading task"</p>
                        }.into_any(),
                        Some(Err(msg)) => view! {
                            <crate::pane_head::RetryLine
                                message=punctuate_retry_message(&msg)
                                on_retry=Callback::new(move |_| {
                                    reload_tick.update(|n| *n = n.wrapping_add(1));
                                })
                            />
                        }.into_any(),
                        Some(Ok(d)) => {
                            let brief_text = d.brief.trim().to_owned();
                            let notes = d.notes;
                            view! {
                                <>
                                    <section class="agents-detail__section" data-task-brief="true">
                                        <h3 class="agents-detail__heading">"Brief"</h3>
                                        {if brief_text.is_empty() {
                                            view! { <p class="jds-hint">"No brief recorded"</p> }.into_any()
                                        } else {
                                            view! { <p class="agents-detail__brief">{brief_text}</p> }.into_any()
                                        }}
                                    </section>
                                    <section class="agents-detail__section" data-task-notes="true">
                                        <h3 class="agents-detail__heading">"Notes"</h3>
                                        {if notes.is_empty() {
                                            view! { <p class="jds-hint">"No notes yet"</p> }.into_any()
                                        } else {
                                            view! {
                                                <ul class="agents-detail__notes">
                                                    {notes.into_iter().map(|note| {
                                                        let when = format_timestamp(note.at);
                                                        let who = note
                                                            .author
                                                            .filter(|a| !a.trim().is_empty())
                                                            .unwrap_or_else(|| "Note".to_string());
                                                        view! {
                                                            <li>
                                                                <div class="agents-detail__note-head">
                                                                    <span>{who}</span>
                                                                    {when.map(|ts| view! { <span>{ts}</span> })}
                                                                </div>
                                                                <p class="agents-detail__note-text">{note.text}</p>
                                                            </li>
                                                        }
                                                    }).collect_view()}
                                                </ul>
                                            }.into_any()
                                        }}
                                    </section>
                                </>
                            }.into_any()
                        }
                    }}

                    {can_write.then(|| view! {
                        <TaskControls
                            task_ref=tref.get_value()
                            task=active_task
                            detail=held_and_brief
                            on_changed=Callback::new(move |_| {
                                on_refresh.run(());
                                reload_tick.update(|n| *n = n.wrapping_add(1));
                            })
                            on_deleted=Callback::new(move |_| {
                                on_close.run(());
                                on_refresh.run(());
                            })
                        />
                    })}

                    {move || show_send_back.get().then(|| view! {
                        <SendBackBox
                            task_ref=tref.get_value()
                            on_cancel=Callback::new(move |_| show_send_back.set(false))
                            on_sent_back=Callback::new(move |_| {
                                show_send_back.set(false);
                                on_refresh.run(());
                                reload_tick.update(|n| *n = n.wrapping_add(1));
                            })
                            on_refresh=on_refresh
                        />
                    })}

                    {move || start_feedback.get().map(|res| match res {
                        Ok(msg) => view! {
                            <p class="jds-hint" role="status">{msg}</p>
                        }.into_any(),
                        Err(err) => view! {
                            <p class="jds-hint jds-hint--error" role="alert">{err}</p>
                        }.into_any(),
                    })}
                </div>
            </div>

            <div class="jds-dialog__foot">
                {move || {
                    let maybe_t = active_task.get();
                    let chat_key = maybe_t.as_ref().and_then(|t| t.chat.clone());
                    let status = maybe_t
                        .as_ref()
                        .map(|t| t.status.clone())
                        .unwrap_or_default();
                    let coord_key = coord.get_value();
                    if let Some(ckey) = chat_key {
                        let open_ref = tref.get_value();
                        let open_space = sname.get_value();
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--quiet jds-dialog__foot-start"
                                data-action="detail-open-chat"
                                on:click=move |_| {
                                    if let Some(opener) = open_chat {
                                        opener.0.run(ActiveAgentChat {
                                            key: ckey.clone(),
                                            title: open_ref.clone(),
                                            space_name: open_space.clone(),
                                            is_coordinator: false,
                                        });
                                    }
                                    on_close.run(());
                                }
                            >
                                "Open chat"
                            </button>
                        }.into_any()
                    } else if can_ask_to_start_task(&status, can_write, coord_key.is_some()) {
                        let ckey = coord_key.unwrap_or_default();
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--secondary jds-dialog__foot-start"
                                data-action="detail-ask-to-start"
                                disabled=move || asking_start.get() || uncertain_start_locked.get()
                                on:click=move |_| {
                                    if asking_start.get_untracked() || uncertain_start_locked.get_untracked() {
                                        return;
                                    }
                                    start_feedback.set(None);
                                    asking_start.set(true);
                                    let sentence = ask_to_start_sentence(&tref.get_value());
                                    let target_coord = ckey.clone();
                                    spawn_local(async move {
                                        match send_coordinator_message(&target_coord, &sentence).await {
                                            Ok(()) => {
                                                let _ = start_feedback.try_set(Some(Ok(
                                                    "Asked the coordinator to start this task.".to_string(),
                                                )));
                                                on_refresh.run(());
                                            }
                                            Err(err) => {
                                                if err.uncertain {
                                                    let _ = uncertain_start_locked.try_set(true);
                                                    on_refresh.run(());
                                                }
                                                let _ = start_feedback.try_set(Some(Err(err.message)));
                                            }
                                        }
                                        let _ = asking_start.try_set(false);
                                    });
                                }
                            >
                                "Ask to start"
                            </button>
                        }.into_any()
                    } else {
                        ().into_any()
                    }
                }}

                <Button
                    variant=ButtonVariant::Quiet
                    on_click=Callback::new(move |_| on_close.run(()))
                >
                    "Close"
                </Button>

                {move || {
                    if show_send_back.get() {
                        return ().into_any();
                    }
                    let status = active_task
                        .get()
                        .map(|t| t.status)
                        .unwrap_or_default();
                    let offer_sb = can_send_back_task(&status, can_write);
                    let offer_accept = can_accept_task(&status, can_write);
                    let accept_ref = tref.get_value();
                    let busy_ref = accept_ref.clone();
                    view! {
                        <>
                            {offer_sb.then(|| view! {
                                <button
                                    type="button"
                                    class="jds-btn jds-btn--secondary"
                                    data-action="detail-open-send-back"
                                    on:click=move |_| show_send_back.set(true)
                                >
                                    "Send back"
                                </button>
                            })}
                            {offer_accept.then(|| {
                                let run_ref = accept_ref.clone();
                                let check_ref = busy_ref.clone();
                                view! {
                                    <button
                                        type="button"
                                        class="jds-btn jds-btn--primary"
                                        data-action="detail-accept-task"
                                        disabled=move || busy_accept.with(|s| s.contains(&check_ref))
                                        on:click=move |_| {
                                            on_accept.run(run_ref.clone());
                                            on_close.run(());
                                        }
                                    >
                                        "Accept"
                                    </button>
                                }
                            })}
                        </>
                    }.into_any()
                }}
            </div>
        </Dialog>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuates_retry_error_messages_cleanly() {
        assert_eq!(
            punctuate_retry_message("herdr is not reachable"),
            "herdr is not reachable."
        );
        assert_eq!(
            punctuate_retry_message("Could not reach Moss. Try again."),
            "Could not reach Moss. Try again."
        );
        assert_eq!(punctuate_retry_message("   "), "Task could not be loaded.");
    }
}
