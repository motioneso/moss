//! Board task card on `/agents/space/<id>` (`Tasks` tab).
//! Split from `agents_pages.rs` in Phase 3 so Phase 4 (`Proof`) and Phase 5 (`Answer`)
//! can extend card actions cleanly. Phase 4 adds **Proof** on finished work.

use std::collections::HashSet;

use leptos::prelude::*;

use crate::agent_asks::AsksFeed;
use crate::agents_drawer::{task_status_meta, ActiveAgentChat};
use crate::agents_pages::{can_accept_task, can_send_back_task, AgentTaskInfo};
use crate::frame::OpenAgentChat;

#[component]
pub fn AgentBoardCard(
    task: AgentTaskInfo,
    space_name: String,
    is_linked_owner: bool,
    can_write: bool,
    busy_accept: RwSignal<HashSet<String>>,
    on_accept: Callback<String>,
    on_open_detail: Callback<String>,
    on_open_send_back: Callback<AgentTaskInfo>,
    on_open_proof: Callback<String>,
) -> impl IntoView {
    let open_chat = use_context::<OpenAgentChat>();
    let (dot_cls, status_label) = task_status_meta(&task.status);
    let show_accept = can_accept_task(&task.status, can_write);
    let show_send_back = can_send_back_task(&task.status, can_write);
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
    // A request card lives in the coordinator's chat; an agent with none waits in its terminal.
    let feed = use_context::<AsksFeed>();
    let tref_ask = tref.clone();
    let coordinator = Memo::new(move |_| {
        feed.and_then(|f| {
            f.data.with(|d| {
                d.asks
                    .iter()
                    .find(|a| a.task.as_ref() == Some(&tref_ask))
                    .and_then(|a| a.coordinator.clone())
            })
        })
    });
    let tref_waiting = tref.clone();
    let in_terminal = Memo::new(move |_| {
        feed.is_some_and(|f| {
            f.data.with(|d| {
                d.waiting
                    .iter()
                    .any(|w| w.task.as_ref() == Some(&tref_waiting))
            })
        })
    });
    let answer_space = space_name.clone();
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
            <Show when=move || in_terminal.get()>
                <p class="agents-tcard__line">"Waiting in its terminal. Answer it in the Herdr window."</p>
            </Show>
            <Show when=move || can_write && coordinator.with(Option::is_some)>
                <div class="agents-tcard__actions">
                    <button
                        type="button"
                        class="jds-btn jds-btn--primary jds-btn--sm"
                        data-action="answer-ask"
                        on:click={
                            let space = answer_space.clone();
                            move |_| {
                                if let (Some(opener), Some(key)) = (open_chat, coordinator.get_untracked()) {
                                    opener.0.run(ActiveAgentChat {
                                        key,
                                        title: "Coordinator".to_string(),
                                        space_name: space.clone(),
                                        is_coordinator: true,
                                    });
                                }
                            }
                        }
                    >
                        "Answer"
                    </button>
                </div>
            </Show>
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
