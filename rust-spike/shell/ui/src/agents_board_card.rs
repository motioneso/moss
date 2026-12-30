//! Board task card on `/agents/space/<id>` (`Tasks` tab).
//! Split from `agents_pages.rs` in Phase 3 so Phase 4 (`Proof`) and Phase 5 (`Answer`)
//! can extend card actions cleanly. Phase 4 adds **Proof** on finished work.

use std::collections::HashSet;

use leptos::prelude::*;

use crate::agents_drawer::{task_status_meta, ActiveAgentChat};
use crate::agents_pages::{can_accept_task, can_send_back_task, AgentTaskInfo};
use crate::frame::OpenAgentChat;

#[component]
pub fn AgentBoardCard(
    task: AgentTaskInfo,
    space_name: String,
    is_linked_owner: bool,
    busy_accept: RwSignal<HashSet<String>>,
    on_accept: Callback<String>,
    on_open_detail: Callback<String>,
    on_open_send_back: Callback<AgentTaskInfo>,
    on_open_proof: Callback<String>,
) -> impl IntoView {
    let open_chat = use_context::<OpenAgentChat>();
    let (dot_cls, status_label) = task_status_meta(&task.status);
    let show_accept = can_accept_task(&task.status, is_linked_owner);
    let show_send_back = can_send_back_task(&task.status, is_linked_owner);
    let tref = task.reference.clone();
    let tref_detail = tref.clone();
    let tref_accept = tref.clone();
    let tref_busy = tref.clone();
    let tref_send_back = tref.clone();
    let tref_proof = tref.clone();
    let show_proof =
        is_linked_owner && matches!(task.status.as_str(), "ready" | "merging" | "done");
    let task_for_send_back = task.clone();
    let tchat = task.chat.clone();
    let tref_chat = tref.clone();
    let line = if task.status == "needs" {
        task.needs.clone().or(task.status_line.clone())
    } else {
        task.status_line.clone()
    };

    view! {
        <article
            class="agents-tcard"
            data-task-ref=tref.clone()
            data-task-status=task.status.clone()
        >
            <div class="agents-tcard__top">
                <span class="agents-tcard__ref">{tref.clone()}</span>
                <span class=format!("jds-indicator {dot_cls}")>
                    <span class="jds-indicator__dot" aria-hidden="true"></span>
                    {status_label}
                </span>
            </div>
            <button
                type="button"
                class="jds-rowbtn agents-tcard__title-btn"
                data-action="open-task-detail"
                data-task-ref=tref_detail.clone()
                on:click=move |_| on_open_detail.run(tref_detail.clone())
            >
                {task.title.clone()}
            </button>
            {line.map(|l| view! {
                <p class="agents-tcard__line">{l}</p>
            })}
            {task.progress.map(|pct| {
                let clamped = pct.min(100);
                let width = format!("{clamped}%");
                let aria = format!("{clamped}% done");
                view! {
                    <div class="jds-progress" role="img" aria-label=aria>
                        <div class="jds-progress__fill" style:width=width></div>
                    </div>
                }
            })}
            {task.summary.clone().map(|s| view! {
                <p class="agents-tcard__summary">{s}</p>
            })}
            {(show_accept || show_send_back || show_proof || tchat.is_some()).then(|| view! {
                <div class="agents-tcard__actions">
                    {show_accept.then(|| {
                        let accept_ref = tref_accept.clone();
                        let busy_ref = tref_busy.clone();
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--primary jds-btn--sm"
                                data-action="accept-task"
                                data-task-ref=accept_ref.clone()
                                disabled=move || busy_accept.with(|s| s.contains(&busy_ref))
                                on:click=move |_| on_accept.run(accept_ref.clone())
                            >
                                "Accept"
                            </button>
                        }
                    })}
                    {show_send_back.then(|| {
                        let sb_ref = tref_send_back.clone();
                        let sb_task = task_for_send_back.clone();
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--secondary jds-btn--sm"
                                data-action="open-send-back"
                                data-task-ref=sb_ref
                                on:click=move |_| on_open_send_back.run(sb_task.clone())
                            >
                                "Send back"
                            </button>
                        }
                    })}
                    {show_proof.then(|| {
                        let proof_ref = tref_proof.clone();
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--quiet jds-btn--sm"
                                data-action="open-proof"
                                data-task-ref=proof_ref.clone()
                                on:click=move |_| on_open_proof.run(proof_ref.clone())
                            >
                                "Proof"
                            </button>
                        }
                    })}
                    {tchat.map(|ckey| {
                        let open_ref = tref_chat.clone();
                        let open_space = space_name.clone();
                        view! {
                            <button
                                type="button"
                                class="jds-btn jds-btn--quiet jds-btn--sm"
                                data-action="open-task-chat"
                                on:click=move |_| {
                                    if let Some(opener) = open_chat {
                                        opener.0.run(ActiveAgentChat {
                                            key: ckey.clone(),
                                            title: open_ref.clone(),
                                            space_name: open_space.clone(),
                                            is_coordinator: false,
                                        });
                                    }
                                }
                            >
                                "Open chat"
                            </button>
                        }
                    })}
                </div>
            })}
        </article>
    }
}
